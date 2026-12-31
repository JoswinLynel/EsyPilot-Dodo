// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
mod logs;
mod agent;
mod automation;
mod gateway;
#[allow(dead_code)] // writing and sending are tested, but tasks reach them only from step 4 of Milestone 5
mod gmail;
mod keyhook;
mod overlay;
mod panel;
mod provider;
mod selftest;
mod speech;
mod storage;

use serde::Serialize;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use storage::Settings;
use tauri::menu::{CheckMenuItem, MenuItem};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Wry};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Held this long, the shortcut means "talk"; released sooner, it was a tap and opens the panel to type (D-013).
const HOLD_MS: u64 = 300;

pub struct Shared {
    pub settings: Mutex<Settings>,
    problem: Mutex<Problem>,
    pub db: Arc<Mutex<rusqlite::Connection>>,
    pub provider: Mutex<provider::Live>, // lock `db` first where both are needed
    pub gmail: Mutex<gmail::settings::Live>, // the same
    pub cursor: Option<overlay::Cursor>,
    dodo_menu: Mutex<Option<CheckMenuItem<Wry>>>,
    pub stop_menu: Mutex<Option<MenuItem<Wry>>>,
    shortcut_ok: Mutex<bool>,
    held: Mutex<Option<Instant>>,
    pub state: Mutex<&'static str>,
    pub esc_twice: AtomicU32,
    /// The window that had the focus before Dodo's panel opened, to give it back.
    focus_before_panel: Mutex<isize>,
}

/// Shown in the main window when something could not be read at start.
#[derive(Serialize, Clone, Default)]
struct Problem {
    reset: Vec<String>,
    kept: Option<String>,
}

#[derive(Serialize, Clone)]
pub struct AppState {
    settings: Settings,
    problem: Problem,
    shortcut_ok: bool,
    version: &'static str,
    data_dir: String,
    /// Whether tasks can be sent: "ready", or what is missing (`panel::tasks`).
    tasks: &'static str,
    /// This PC can turn speech into text. The panel offers to talk only then.
    voice: bool,
}

pub fn data_dir() -> std::path::PathBuf {
    // ESYPILOT_DATA_DIR keeps tests away from the person's own data.
    if let Some(d) = std::env::var_os("ESYPILOT_DATA_DIR") {
        return d.into();
    }
    normal_data_dir()
}

/// The person's own EsyPilot folder.
fn normal_data_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA is set on Windows")).join("EsyAI").join("EsyPilot")
}

/// Where the windows' browser (WebView2) keeps its files; a test run has its own (see `context` in `main`).
fn browser_dir() -> std::path::PathBuf {
    let name = if std::env::var_os("ESYPILOT_DATA_DIR").is_some() { "uk.co.esyai.esypilot.selftest" } else { "uk.co.esyai.esypilot" };
    std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA is set on Windows")).join(name)
}

/// The command-line modes that run tests. They must name their own data folder (owner, Milestone 2 review): a test
/// never writes a database, a permission or a log into the person's own folder.
const TEST_MODES: [&str; 10] = ["--voice-test", "--show-tasks", "--task-test", "--task-hold", "--self-test", "--automation-test", "--interrupt-test", "--mouse-check", "--front-test", "--gemini-tasks"];

/// Why `test` cannot be a test's data folder, if it cannot: unset, not a full path, or the person's own folder, inside
/// it or holding it.
fn test_data_problem(test: Option<&std::path::Path>, normal: &std::path::Path) -> Option<String> {
    let Some(test) = test else { return Some("ESYPILOT_DATA_DIR is not set; a test must name its own data folder".into()) };
    if !test.is_absolute() {
        return Some(format!("ESYPILOT_DATA_DIR must be a full path, not {}", test.display()));
    }
    // Windows paths ignore case; resolve what exists, so a link or a different spelling of the same folder is caught.
    // A folder not made yet is resolved through its nearest existing parent.
    let key = |p: &std::path::Path| {
        let (mut base, mut rest) = (p.to_path_buf(), Vec::new());
        let mut full = loop {
            if let Ok(c) = std::fs::canonicalize(&base) {
                break c;
            }
            match (base.file_name().map(|f| f.to_os_string()), base.parent().map(|x| x.to_path_buf())) {
                (Some(f), Some(parent)) => {
                    rest.push(f);
                    base = parent;
                }
                _ => break p.to_path_buf(),
            }
        };
        rest.iter().rev().for_each(|f| full.push(f));
        let s = full.to_string_lossy().to_string();
        s.strip_prefix("\\\\?\\").unwrap_or(&s).trim_end_matches(['\\', '/']).to_lowercase()
    };
    let (t, n) = (key(test), key(normal));
    let inside = |a: &str, b: &str| a == b || a.starts_with(&format!("{b}\\"));
    (inside(&t, &n) || inside(&n, &t)).then(|| format!("ESYPILOT_DATA_DIR ({}) is the person's own EsyPilot folder or overlaps it", test.display()))
}

pub fn app_state_of(app: &AppHandle) -> AppState {
    let s = app.state::<Shared>();
    let st = AppState {
        settings: s.settings.lock().unwrap().clone(),
        problem: s.problem.lock().unwrap().clone(),
        shortcut_ok: *s.shortcut_ok.lock().unwrap(),
        version: env!("CARGO_PKG_VERSION"),
        data_dir: data_dir().display().to_string(),
        tasks: panel::tasks(app),
        voice: panel::scripted() || speech::missing().is_none(),
    };
    st
}

/// The assistant's state, the only thing Dodo is told about the agent (D-022).
pub fn set_state(app: &AppHandle, state: &'static str) {
    *app.state::<Shared>().state.lock().unwrap() = state;
    let _ = app.emit("assistant://state", state);
}

#[tauri::command]
fn app_state(app: AppHandle) -> AppState {
    app_state_of(&app)
}

/// Main window only (capabilities/main.json).
#[tauri::command]
fn save_settings(app: AppHandle, settings: Settings) -> Result<AppState, String> {
    apply_settings(&app, settings)?;
    Ok(app_state_of(&app))
}

/// Dodo's colours; the front end draws them (decision D-026).
const TONES: [&str; 4] = ["mint", "sky", "peach", "stone"];

pub fn apply_settings(app: &AppHandle, new: Settings) -> Result<(), String> {
    if !TONES.contains(&new.tone.as_str()) {
        return Err(format!("\"{}\" is not one of Dodo's colours.", new.tone));
    }
    let key = valid_shortcut(&new.shortcut).ok_or_else(|| format!("\"{}\" is not a shortcut EsyPilot can use. Use a key with Ctrl, Alt or Win.", new.shortcut))?;
    let s = app.state::<Shared>();
    let old = s.settings.lock().unwrap().clone();
    let gs = app.global_shortcut();
    let was_ok = *s.shortcut_ok.lock().unwrap();
    if old.shortcut != new.shortcut {
        // A shortcut that cannot be registered is never saved: the old one stays and keeps working.
        gs.register(key).map_err(|e| {
            warn!("shortcut {} refused: {e}", new.shortcut);
            format!("Another app already uses {}, so EsyPilot can't. Choose another shortcut.", new.shortcut)
        })?;
        if was_ok {
            if let Some(k) = valid_shortcut(&old.shortcut) {
                let _ = gs.unregister(k);
            }
        }
        *s.shortcut_ok.lock().unwrap() = true;
    } else if !was_ok {
        // Same shortcut that failed before: try again, in case the other app has since closed.
        *s.shortcut_ok.lock().unwrap() = gs.register(key).is_ok();
    }
    storage::save_settings(&s.db.lock().unwrap(), &new).map_err(|e| format!("Settings could not be saved: {e}"))?;
    s.problem.lock().unwrap().reset.clear();
    if !new.cursor {
        if let Some(c) = &s.cursor {
            c.hide();
        }
    }
    if let Some(m) = s.dodo_menu.lock().unwrap().as_ref() {
        let _ = m.set_checked(new.dodo);
    }
    info!("settings saved: dodo {}, cursor {}, shortcut {}, colour {}", new.dodo, new.cursor, new.shortcut, new.tone);
    *s.settings.lock().unwrap() = new;
    show_shortcut_status(app);
    let _ = app.emit("settings", app_state_of(app));
    Ok(())
}

/// Shortcuts are written the Windows way, "Win+Alt+Space"; the parser calls the Windows key Super.
fn valid_shortcut(text: &str) -> Option<Shortcut> {
    use tauri_plugin_global_shortcut::Modifiers;
    let text = text.split('+').map(|p| if p.eq_ignore_ascii_case("win") { "Super" } else { p }).collect::<Vec<_>>().join("+");
    let k: Shortcut = text.parse().ok()?;
    k.mods.intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER).then_some(k)
}

/// Main window only: shows the agent cursor visiting points on every monitor, then hides it.
#[tauri::command]
fn cursor_demo(app: AppHandle) -> Result<(), String> {
    let s = app.state::<Shared>();
    if !s.settings.lock().unwrap().cursor {
        return Err("The agent cursor is off.".into());
    }
    let cursor = s.cursor.clone().ok_or("The agent cursor could not be created on this PC.")?;
    std::thread::spawn(move || {
        for m in overlay::monitors() {
            let (w, h) = (m.work_right - m.work_left, m.work_bottom - m.work_top);
            for (fx, fy) in [(0.5, 0.5), (0.2, 0.25), (0.8, 0.3), (0.7, 0.75), (0.3, 0.7)] {
                cursor.move_to(m.work_left + (w as f64 * fx) as i32, m.work_top + (h as f64 * fy) as i32);
                cursor.wait_settled(Duration::from_secs(2));
                std::thread::sleep(Duration::from_millis(450));
            }
        }
        std::thread::sleep(Duration::from_millis(600));
        cursor.hide();
    });
    Ok(())
}

/// Kept only while the automation test looks: each action, whether the cursor's tip was on its control before the action
/// began, and how long the action waited for that.
pub static ARRIVALS: std::sync::Mutex<Option<Vec<(String, bool, u128)>>> = std::sync::Mutex::new(None);

/// The agent cursor goes to each control before EsyPilot uses it, and shows whether that worked. It arrives first, in at
/// most half a second, so it never shows something that has already happened; a stop on the way there still counts.
fn follow_actions(app: &AppHandle) {
    use automation::tools::{set_sink, ActionEvent};
    let app = app.clone();
    set_sink(move |e| {
        let s = app.state::<Shared>();
        if let Some(c) = s.cursor.as_ref().filter(|_| s.settings.lock().unwrap().cursor) {
            match e {
                ActionEvent::Started { .. } if agent::stopping() => {}
                ActionEvent::Started { rect: [left, top, right, bottom], kind } => {
                    c.point_at(windows::Win32::Foundation::RECT { left: *left, top: *top, right: *right, bottom: *bottom });
                    if kind != "Read" {
                        let at = Instant::now();
                        c.wait_settled(Duration::from_millis(500));
                        if let Some(seen) = ARRIVALS.lock().unwrap().as_mut() {
                            let there = c.tip().is_some_and(|(x, y)| (*left..=*right).contains(&x) && (*top..=*bottom).contains(&y));
                            seen.push((kind.clone(), there, at.elapsed().as_millis()));
                        }
                    }
                }
                ActionEvent::Finished { ok, .. } => c.show_result(*ok),
            }
        }
        !agent::stopping()
    });
}

/// Dodo window only. The Dodo page asks for its size (its character pack decides it, D-022); the core places the window
/// at the bottom right. `panel` lets the window have the keyboard (D-025); `take` moves it there now, which the page asks
/// for only after the person opened the panel or clicked its text field, never because a card came up (D-058).
#[tauri::command]
fn dodo_layout(app: AppHandle, window: WebviewWindow, width: f64, height: f64, panel: bool, take: bool) {
    let (w, h) = (width.clamp(40.0, 480.0), height.clamp(40.0, 720.0));
    place_bottom_right(&window, w, h);
    // Also show it through Tauri, which otherwise still counts the window as hidden and drops WS_VISIBLE the next time it
    // restyles it (set_focusable below): Dodo then vanished after the panel closed. Built unfocused, so no activation.
    let _ = window.show();
    let Ok(hwnd) = window.hwnd() else { return };
    let hwnd = HWND(hwnd.0 as _);
    let s = app.state::<Shared>();
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let no_activate = WS_EX_NOACTIVATE.0 as isize;
        if panel {
            if ex & no_activate != 0 {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !no_activate);
                let _ = window.set_focusable(true);
            }
            if take {
                let front = GetForegroundWindow();
                if front != hwnd {
                    *s.focus_before_panel.lock().unwrap() = front.0 as isize;
                }
                let _ = window.set_focus(); // focuses the page inside
                let _ = SetForegroundWindow(hwnd); // allowed: the click or shortcut that opened the panel came to EsyPilot
            }
        } else if ex & no_activate == 0 {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | no_activate);
            let _ = window.set_focusable(false);
            let before = HWND(std::mem::take(&mut *s.focus_before_panel.lock().unwrap()) as _);
            if GetForegroundWindow() == hwnd && !before.is_invalid() && IsWindow(Some(before)).as_bool() {
                let _ = SetForegroundWindow(before);
            }
        }
    }
}

/// Sizes and places a window at the bottom right of the primary work area in one step, without activating it.
fn place_bottom_right(win: &WebviewWindow, w: f64, h: f64) {
    if let (Ok(Some(m)), Ok(hwnd)) = (win.primary_monitor(), win.hwnd()) {
        let sf = m.scale_factor();
        let area = m.work_area();
        let (pw, ph) = ((w * sf).round() as i32, (h * sf).round() as i32);
        let margin = (12.0 * sf) as i32;
        let x = area.position.x + area.size.width as i32 - pw - margin;
        let y = area.position.y + area.size.height as i32 - ph - margin;
        unsafe {
            let _ = SetWindowPos(HWND(hwnd.0 as _), Some(HWND_TOPMOST), x, y, pw, ph, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }
}

fn create_dodo(app: &AppHandle) -> tauri::Result<()> {
    let win = WebviewWindowBuilder::new(app, "dodo", WebviewUrl::App("dodo.html".into()))
        .general_autofill_enabled(false) // the browser would keep what is typed in its own file
        .title("Dodo")
        .inner_size(120.0, 120.0)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focusable(false)
        .focused(false)
        .visible(false) // shown by the page's first dodo_layout, once it knows its size
        .build()?;
    if let Ok(h) = win.hwnd() {
        use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND};
        let hwnd = HWND(h.0 as _);
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_NOACTIVATE.0 as isize);
            let round = DWMWCP_DONOTROUND; // a transparent window: Windows must not round or outline it
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as *const core::ffi::c_void, std::mem::size_of_val(&round) as u32);
        }
    }
    Ok(())
}

/// Opens the main window, making it again if it was closed: closing it frees its memory, the core keeps running.
pub fn open_main(app: &AppHandle) {
    open_main_at(app, "");
}

/// `place`: "settings" or "key", or nothing for where it was.
pub fn open_main_at(app: &AppHandle, place: &str) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = app.emit_to("main", "go", place);
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    match WebviewWindowBuilder::new(app, "main", WebviewUrl::App(format!("index.html#{place}").into()))
        .general_autofill_enabled(false) // as above; it ignores autocomplete="off", and a secret can land in the wrong field
        .title("EsyPilot")
        .inner_size(1120.0, 740.0)
        .min_inner_size(860.0, 600.0)
        .build()
    {
        Ok(w) => {
            let _ = w.set_focus();
        }
        Err(e) => warn!("main window could not be opened: {e}"),
    }
}

/// A shortcut that does nothing is never silent: the tray says so, and the main window shows it on every page.
fn show_shortcut_status(app: &AppHandle) {
    let s = app.state::<Shared>();
    let tip = if *s.shortcut_ok.lock().unwrap() {
        "EsyPilot".to_string()
    } else {
        format!("EsyPilot: {} does nothing, another app uses it", s.settings.lock().unwrap().shortcut)
    };
    if let Some(t) = app.tray_by_id("main") {
        let _ = t.set_tooltip(Some(tip));
    }
}

fn create_tray(app: &AppHandle, dodo_on: bool) -> tauri::Result<()> {
    use tauri::menu::Menu;
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let open = MenuItem::with_id(app, "open", "Open EsyPilot", true, None::<&str>)?;
    let dodo = CheckMenuItem::with_id(app, "dodo", "Show Dodo", true, dodo_on, None::<&str>)?;
    let stop = MenuItem::with_id(app, "stop", "Stop task", false, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit EsyPilot", true, None::<&str>)?;
    *app.state::<Shared>().dodo_menu.lock().unwrap() = Some(dodo.clone());
    *app.state::<Shared>().stop_menu.lock().unwrap() = Some(stop.clone());
    let menu = Menu::with_items(app, &[&open, &stop, &dodo, &quit])?;
    TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().cloned().expect("app icon"))
        .tooltip("EsyPilot")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id().as_ref() {
            "open" => open_main(app),
            "stop" => {
                agent::stop_current();
            }
            "dodo" => {
                let mut new = app.state::<Shared>().settings.lock().unwrap().clone();
                new.dodo = !new.dodo;
                if let Err(e) = apply_settings(app, new) {
                    warn!("{e}");
                }
            }
            "quit" => {
                info!("quit from the tray");
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                open_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

pub fn on_shortcut(app: &AppHandle, state: ShortcutState) {
    if automation::front::shortcut(state) {
        return; // the window experiment is running
    }
    let s = app.state::<Shared>();
    match state {
        ShortcutState::Pressed => {
            let mut held = s.held.lock().unwrap();
            if held.is_some() {
                return; // key repeat while held
            }
            *held = Some(Instant::now());
            speech::press(app);
        }
        ShortcutState::Released => {
            let Some(at) = s.held.lock().unwrap().take() else { return };
            let tap = at.elapsed() < Duration::from_millis(HOLD_MS);
            speech::release(!tap);
            if tap {
                let _ = app.emit_to("dodo", "dodo://open-panel", ());
            }
        }
    }
}

fn on_esc_twice(app: &AppHandle) {
    let s = app.state::<Shared>();
    let running = agent::stop_current();
    speech::cancel();
    s.esc_twice.fetch_add(1, Ordering::SeqCst);
    info!("Esc twice: stop requested (task running: {running})");
    *s.held.lock().unwrap() = None;
    if let Some(c) = &s.cursor {
        c.hide();
    }
    if !running {
        let _ = app.emit_to("dodo", "dodo://close-panel", ()); // after a stop the panel stays, to say what was done
    }
    set_state(app, "stopped");
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1200));
        if *app.state::<Shared>().state.lock().unwrap() == "stopped" {
            set_state(&app, "idle");
        }
    });
}

/// Windows 11 slows a background program that has been idle a while; EsyType found that delayed its start by seconds.
fn no_power_throttling() {
    use windows::Win32::System::Threading::*;
    let off = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
        StateMask: 0,
    };
    let ok = unsafe { SetProcessInformation(GetCurrentProcess(), ProcessPowerThrottling, &off as *const _ as *const core::ffi::c_void, std::mem::size_of_val(&off) as u32) };
    info!("power throttling off: {}", ok.is_ok());
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--press-esc") {
        std::process::exit(selftest::press_esc(&args[i + 1..])); // the self-test's key helper; starts nothing else
    }
    if let Some(i) = args.iter().position(|a| a == "--send-input") {
        std::process::exit(automation::suite::send_input(&args[i + 1..])); // the automation test's input helper
    }
    if let Some(i) = args.iter().position(|a| a == "--swallow-marked") {
        std::process::exit(keyhook::swallow_marked(&args[i + 1..])); // the input diagnostic's hook-order helper
    }
    if TEST_MODES.iter().any(|m| args.iter().any(|a| a == m)) {
        if let Some(why) = test_data_problem(std::env::var_os("ESYPILOT_DATA_DIR").map(std::path::PathBuf::from).as_deref(), &normal_data_dir()) {
            eprintln!("EsyPilot test refused: {why}");
            std::process::exit(5); // before anything is written
        }
    }
    if let Some(i) = args.iter().position(|a| a == "--task-test") {
        std::process::exit(agent::standin::kill_test(&args[i + 1..]));
    }
    if let Some(i) = args.iter().position(|a| a == "--task-hold") {
        std::process::exit(agent::standin::hold(&args[i + 1..])); // the program the test above kills
    }
    if let Some(i) = args.iter().position(|a| a == "--hear") {
        std::process::exit(speech::trial::hear(&args[i + 1..])); // turns sound clips into text; starts nothing else
    }
    if let Some(i) = args.iter().position(|a| a == "--inspect") {
        std::process::exit(automation::inspect::run(&args[i + 1..])); // the developer inspector (D-030); starts nothing else
    }
    if let Some(i) = args.iter().position(|a| a == "--record-provider") {
        // Uses the person's key. It writes only to the folder it is given.
        std::process::exit(gateway::record::run(&args[i + 1..], &provider::address(), &[data_dir(), browser_dir()]));
    }
    if let Some(i) = args.iter().position(|a| a == "--check-models") {
        std::process::exit(gateway::record::run_models(&args[i + 1..], &provider::address())); // uses the key too; writes nothing
    }
    if args.iter().any(|a| a == "--find-key") {
        std::process::exit(gateway::record::run_find(&provider::address(), &[data_dir(), browser_dir()]));
    }
    if args.iter().any(|a| a == "--gmail-check") {
        std::process::exit(gmail::trial::run()); // uses the saved sign-in; asks before it sends the one email
    }
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    logs::init(dir.join("logs"));
    info!("EsyPilot {} starting", env!("CARGO_PKG_VERSION"));
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        logs::write("ERROR", &format!("stopped unexpectedly: {p}"));
        default_hook(p);
    }));
    no_power_throttling();
    let (db, kept) = storage::open(&dir.join("esypilot.db"));
    let (mut settings, reset) = storage::load_settings(&db);
    let mut reset = reset;
    if valid_shortcut(&settings.shortcut).is_none() {
        settings.shortcut = Settings::default().shortcut;
        reset.push("shortcut".into());
    }
    if !reset.is_empty() {
        warn!("settings reset to defaults: {}", reset.join(", "));
    }
    if let Some(file) = args.iter().position(|a| a == "--show-tasks").and_then(|i| args.get(i + 1)) {
        let _ = agent::show::FILE.set(file.into());
    }
    let self_test = args.iter().position(|a| a == "--self-test").and_then(|i| args.get(i + 1)).map(std::path::PathBuf::from);
    let automation_test = args.iter().position(|a| a == "--automation-test").and_then(|i| args.get(i + 1)).map(std::path::PathBuf::from);
    let interrupt_test = args.iter().position(|a| a == "--interrupt-test").and_then(|i| args.get(i + 1)).map(std::path::PathBuf::from);
    let mouse_check = args.iter().position(|a| a == "--mouse-check").and_then(|i| args.get(i + 1)).map(std::path::PathBuf::from);
    let front_test = args.iter().position(|a| a == "--front-test").and_then(|i| args.get(i + 1)).map(std::path::PathBuf::from);
    let voice_test = args.iter().position(|a| a == "--voice-test").map(|i| args[i + 1..].to_vec());
    let gemini_tasks = args.iter().position(|a| a == "--gemini-tasks").map(|i| args[i + 1..].to_vec());
    let start_hidden = args.iter().any(|a| a == "--minimized");
    let dodo_on = settings.dodo;
    let provider = provider::load(&db);
    let gmail = gmail::settings::load(&db);
    let shortcut = valid_shortcut(&settings.shortcut).expect("checked above");
    let cursor = overlay::Cursor::start();
    #[allow(unused_mut)]
    let mut context = tauri::generate_context!();
    if std::env::var_os("ESYPILOT_DATA_DIR").is_some() {
        context.config_mut().identifier.push_str(".selftest"); // a test run never hands off to a running EsyPilot
    }
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| open_main(app)))
        .plugin(tauri_plugin_global_shortcut::Builder::new().with_handler(|app, _key, e| on_shortcut(app, e.state)).build())
        .manage(Shared {
            settings: Mutex::new(settings),
            problem: Mutex::new(Problem { reset, kept: kept.map(|k| k.display().to_string()) }),
            db: Arc::new(Mutex::new(db)),
            provider: Mutex::new(provider),
            gmail: Mutex::new(gmail),
            cursor,
            dodo_menu: Mutex::new(None),
            stop_menu: Mutex::new(None),
            shortcut_ok: Mutex::new(false),
            held: Mutex::new(None),
            state: Mutex::new("idle"),
            esc_twice: AtomicU32::new(0),
            focus_before_panel: Mutex::new(0),
        })
        .setup(move |app| {
            let h = app.handle().clone();
            // Here and not earlier: a second EsyPilot has ended by now, so it never marks a running task.
            panel::watch(&h);
            follow_actions(&h);
            {
                let s = h.state::<Shared>();
                let db = s.db.lock().unwrap();
                match agent::recover(&db) {
                    Ok(0) => {}
                    Ok(n) => {
                        info!("{n} unfinished tasks marked interrupted");
                        if let Err(e) = agent::show_interrupted(&db) {
                            warn!("the interrupted task could not be shown: {e}");
                        }
                    }
                    Err(e) => warn!("unfinished tasks could not be marked: {e}"),
                }
            }
            create_tray(&h, dodo_on)?;
            create_dodo(&h)?;
            match app.global_shortcut().register(shortcut) {
                Ok(()) => *h.state::<Shared>().shortcut_ok.lock().unwrap() = true,
                Err(e) => warn!("shortcut {} could not be registered: {e}", shortcut),
            }
            show_shortcut_status(&h);
            let k = h.clone();
            keyhook::start(move || on_esc_twice(&k));
            // Started with Windows but the shortcut does nothing: open the window that says so instead of hiding.
            if !start_hidden || !*h.state::<Shared>().shortcut_ok.lock().unwrap() {
                open_main(&h);
            }
            if let Some(out) = self_test.clone() {
                selftest::run(h, out);
            } else if let Some(out) = automation_test.clone() {
                automation::suite::run(h, out);
            } else if let Some(out) = interrupt_test.clone() {
                automation::suite::interrupt(h, out);
            } else if let Some(out) = mouse_check.clone() {
                automation::suite::mouse_check(h, out);
            } else if let Some(out) = front_test.clone() {
                automation::front::run(h, out);
            } else if let Some(args) = voice_test.clone() {
                speech::trial::run(h, args);
            } else if let Some(args) = gemini_tasks.clone() {
                agent::trial::run(h, args); // uses the person's key and money, up to the amount in the arguments
            }
            info!("ready");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_state,
            save_settings,
            cursor_demo,
            dodo_layout,
            provider::provider_state,
            provider::provider_save_key,
            provider::provider_remove_key,
            provider::provider_set_model,
            provider::provider_test,
            provider::provider_stop,
            provider::provider_page,
            gmail::settings::gmail_state,
            gmail::settings::gmail_check,
            gmail::settings::gmail_connect,
            gmail::settings::gmail_stop,
            gmail::settings::gmail_name,
            gmail::settings::gmail_disconnect,
            gmail::settings::gmail_page,
            panel::task_view,
            panel::task_start,
            panel::task_answer,
            panel::task_pause,
            panel::task_stop,
            panel::task_dismiss,
            panel::panel_open,
            panel::permits_list,
            panel::permits_remove
        ])
        .build(context)
        .expect("EsyPilot failed to start");
    app.run(|_app, e| {
        // Closing the main window keeps EsyPilot running in the tray; only Quit ends it.
        if let tauri::RunEvent::ExitRequested { code: None, api, .. } = e {
            api.prevent_exit();
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn tests_never_use_the_persons_data_folder() {
        let normal = std::env::temp_dir().join("esypilot-normal-test");
        std::fs::create_dir_all(&normal).unwrap();
        let p = super::test_data_problem;
        assert!(p(None, &normal).is_some(), "unset");
        assert!(p(Some(std::path::Path::new("relative\\data")), &normal).is_some(), "relative");
        assert!(p(Some(&normal), &normal).is_some(), "the same folder");
        let upper = std::path::PathBuf::from(normal.to_string_lossy().to_uppercase());
        assert!(p(Some(&upper), &normal).is_some(), "the same folder, other case");
        assert!(p(Some(&normal.join("logs")), &normal).is_some(), "inside it");
        assert!(p(Some(normal.parent().unwrap()), &normal).is_some(), "holding it");
        assert!(p(Some(&std::env::temp_dir().join("esypilot-normal-test-run")), &normal).is_none(), "a sibling with a longer name is fine");
        assert!(p(Some(&std::env::temp_dir().join("esypilot-test-data")), &normal).is_none());
    }

    #[test]
    fn shortcuts_need_ctrl_alt_or_win() {
        assert!(super::valid_shortcut("Win+Alt+Space").is_some());
        assert!(super::valid_shortcut("Ctrl+Alt+Q").is_some());
        assert!(super::valid_shortcut("Shift+Q").is_none()); // would stop people typing capital Q
        assert!(super::valid_shortcut("Q").is_none());
        assert!(super::valid_shortcut("Ctrl+Alt+Nonsense").is_none());
    }
}
