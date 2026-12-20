//! `esypilot.exe --self-test <out.json>`: checks Milestone 1's exit criteria on the real windows of this running app,
//! then holds measured phases (idle, busy, main window closed) for an outside sampler, writes the results and quits.
//! Keys are sent only while one of EsyPilot's own windows is in front, so nothing reaches the person's apps; a check
//! that cannot get the foreground is reported as skipped, never as passed. The mouse pointer is never moved.
use crate::{overlay, set_state, Shared};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Listener, Manager};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Serialize)]
struct Check {
    name: &'static str,
    /// None: skipped, with the reason in `detail`.
    pass: Option<bool>,
    detail: String,
}

#[derive(Serialize)]
struct Phase {
    name: &'static str,
    start_ms: u128,
    end_ms: u128,
}

fn now_ms() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis()
}

fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn hwnd_of(app: &AppHandle, label: &str) -> Option<HWND> {
    app.get_webview_window(label)?.hwnd().ok().map(|h| HWND(h.0 as _))
}

fn foreground() -> HWND {
    unsafe { GetForegroundWindow() }
}

fn ours(h: HWND) -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid == std::process::id()
}

fn bring_main_forward(app: &AppHandle) -> bool {
    let Some(main) = hwnd_of(app, "main") else { return false };
    for _ in 0..5 {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.set_focus();
        }
        unsafe {
            let _ = SetForegroundWindow(main);
        }
        sleep(300);
        if foreground() == main {
            return true;
        }
    }
    false
}

/// Sends keys only if EsyPilot's own window is in front, checked before every key.
fn keys(steps: &[(VIRTUAL_KEY, bool)], gap_ms: u64) -> Result<(), String> {
    for (i, &(vk, down)) in steps.iter().enumerate() {
        let fg = foreground();
        if !ours(fg) {
            return Err(format!("key {} not sent: another app's window came in front", i + 1));
        }
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: if down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP }, ..Default::default() } },
        };
        if unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32) } != 1 {
            return Err(format!("key {} not sent: Windows refused it ({})", i + 1, windows::core::Error::from_thread()));
        }
        sleep(gap_ms);
    }
    Ok(())
}

/// The `--press-esc <gap ms>` helper, a separate process standing in for another app: it opens a small window of its
/// own, brings it to the front and presses Esc twice, `gap` ms apart, only while that window is in front. Exit code:
/// 0 pressed, 1 bad arguments, 2 its window was not in front, 3 Windows refused a key.
pub fn press_esc(args: &[String]) -> i32 {
    let Some(gap) = args.first().and_then(|a| a.parse::<u64>().ok()) else { return 1 };
    unsafe {
        let Ok(w) = CreateWindowExW(WS_EX_TOPMOST, windows::core::w!("STATIC"), windows::core::w!("EsyPilot self-test"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 120, 120, 320, 160, None, None, None, None) else { return 2 };
        let pump = |ms: u64| {
            let end = Instant::now() + Duration::from_millis(ms);
            while Instant::now() < end {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = DispatchMessageW(&m);
                }
                sleep(10);
            }
        };
        for _ in 0..20 {
            let _ = SetForegroundWindow(w);
            pump(50);
            if foreground() == w {
                break;
            }
        }
        let mut code = 0;
        'presses: for press in 0..2 {
            if press == 1 {
                pump(gap.saturating_sub(30));
            }
            for down in [true, false] {
                if foreground() != w {
                    code = 2;
                    break 'presses;
                }
                let input = INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_ESCAPE, dwFlags: if down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP }, ..Default::default() } },
                };
                if SendInput(&[input], std::mem::size_of::<INPUT>() as i32) != 1 {
                    code = 3;
                    break 'presses;
                }
                if down {
                    pump(30);
                }
            }
        }
        pump(100);
        let _ = DestroyWindow(w);
        code
    }
}

/// Pixels of the cursor's fill colour in a screen rectangle, read the way screen recorders read the screen.
fn count_fill_pixels(r: RECT) -> usize {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let mut n = 0;
        if let Ok(bmp) = CreateDIBSection(Some(screen), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            let old = SelectObject(mem, bmp.into());
            // CAPTUREBLT includes layered windows, so without the exclusion the cursor would be in the picture.
            if BitBlt(mem, 0, 0, w, h, Some(screen), r.left, r.top, SRCCOPY | CAPTUREBLT).is_ok() {
                let px = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
                let (fr, fg, fb) = overlay::FILL;
                n = px.chunks(4).filter(|p| p[2].abs_diff(fr) < 10 && p[1].abs_diff(fg) < 10 && p[0].abs_diff(fb) < 10).count();
            }
            SelectObject(mem, old);
            let _ = DeleteObject(bmp.into());
        }
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        n
    }
}

fn window_rect(h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut r);
    }
    r
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    if v.is_empty() { 0.0 } else { v[v.len() / 2] }
}

/// Saves one of EsyPilot's own windows as a BMP, drawn by the window itself (PrintWindow), so nothing else on the
/// screen is ever captured. For the design check in the report.
/// A picture of one window, printed by the window itself. Dodo's transparent window prints black except the capsule;
/// copying it from the screen does not work either, since EsyPilot keeps its overlays out of screen captures.
fn snap(h: HWND, path: &std::path::Path) {
    let r = window_rect(h);
    let (w, hh) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || hh <= 0 {
        return;
    }
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -hh, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        if let Ok(bmp) = CreateDIBSection(Some(screen), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            let old = SelectObject(mem, bmp.into());
            let _ = windows::Win32::Storage::Xps::PrintWindow(h, mem, windows::Win32::Storage::Xps::PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT));
            let px = std::slice::from_raw_parts(bits as *const u8, (w * hh * 4) as usize);
            let mut file = Vec::with_capacity(54 + px.len());
            file.extend_from_slice(b"BM");
            file.extend_from_slice(&((54 + px.len()) as u32).to_le_bytes());
            file.extend_from_slice(&[0, 0, 0, 0, 54, 0, 0, 0, 40, 0, 0, 0]);
            file.extend_from_slice(&w.to_le_bytes());
            file.extend_from_slice(&(-hh).to_le_bytes());
            file.extend_from_slice(&[1, 0, 32, 0, 0, 0, 0, 0]);
            file.extend_from_slice(&(px.len() as u32).to_le_bytes());
            file.extend_from_slice(&[0u8; 16]);
            file.extend_from_slice(px);
            let _ = std::fs::write(path, file);
            SelectObject(mem, old);
            let _ = DeleteObject(bmp.into());
        }
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
    }
}

pub fn run(app: AppHandle, out: PathBuf) {
    std::thread::spawn(move || {
        sleep(4000); // windows and pages load
        let mut checks = Vec::new();
        let mut phases = Vec::new();
        let s = app.state::<Shared>();
        let cursor = s.cursor.clone();
        macro_rules! add {
            ($name:expr, $pass:expr, $detail:expr) => {{
                let (name, pass, detail): (&'static str, Option<bool>, String) = ($name, $pass, $detail);
                info!("self-test {name}: {pass:?} {detail}");
                checks.push(Check { name, pass, detail });
            }};
        }

        // 1. Windows
        let (main, dodo) = (hwnd_of(&app, "main"), hwnd_of(&app, "dodo"));
        add!("windows_exist", Some(main.is_some() && dodo.is_some() && cursor.is_some()),
            format!("main {}, dodo {}, cursor {}", main.is_some(), dodo.is_some(), cursor.is_some()));
        let (Some(main), Some(dodo)) = (main, dodo) else { return finish(&app, &out, checks, phases) };

        // 2. Dodo never takes focus at rest
        let ex = unsafe { GetWindowLongPtrW(dodo, GWL_EXSTYLE) };
        let visible = unsafe { IsWindowVisible(dodo).as_bool() };
        add!("dodo_cannot_activate_at_rest", Some(ex & WS_EX_NOACTIVATE.0 as isize != 0 && visible),
            format!("WS_EX_NOACTIVATE {}, visible {visible}", ex & WS_EX_NOACTIVATE.0 as isize != 0));
        let have_front = bring_main_forward(&app);
        if have_front {
            let mut lost = 0;
            let original = s.settings.lock().unwrap().clone();
            for i in 0..24 {
                match i % 6 {
                    0 => set_state(&app, "listening"),
                    2 => set_state(&app, "idle"),
                    3 => { let mut x = original.clone(); x.dodo = !x.dodo; let _ = crate::apply_settings(&app, x); } // Dodo becomes the capsule
                    5 => { let _ = crate::apply_settings(&app, original.clone()); }
                    _ => {}
                }
                sleep(150);
                if foreground() != main { lost += 1; }
            }
            add!("dodo_never_takes_focus_when_it_changes", Some(lost == 0),
                format!("24 samples over state changes, resizes and Dodo/capsule switches; main lost the focus {lost} times"));
        } else {
            add!("dodo_never_takes_focus_when_it_changes", None, "EsyPilot could not get the foreground (another app is in use)".into());
        }

        // 3. The panel takes focus only while open, and gives it back
        if have_front && bring_main_forward(&app) {
            let _ = app.emit_to("dodo", "dodo://open-panel", ());
            sleep(900);
            let opened = foreground() == dodo;
            let ex_open = unsafe { GetWindowLongPtrW(dodo, GWL_EXSTYLE) } & WS_EX_NOACTIVATE.0 as isize == 0;
            let _ = app.emit_to("dodo", "dodo://close-panel", ());
            sleep(900);
            let back = foreground() == main;
            let ex_closed = unsafe { GetWindowLongPtrW(dodo, GWL_EXSTYLE) } & WS_EX_NOACTIVATE.0 as isize != 0;
            add!("panel_takes_focus_only_while_open", Some(opened && ex_open && back && ex_closed),
                format!("open: focused {opened}, activatable {ex_open}; closed: focus back to main {back}, unactivatable {ex_closed}"));
        } else {
            add!("panel_takes_focus_only_while_open", None, "EsyPilot could not get the foreground".into());
        }

        // 4. Capabilities: Dodo's window cannot change settings; the main window can read the state
        let results = Arc::new(Mutex::new(Vec::<String>::new()));
        let r2 = results.clone();
        let id = app.listen_any("selftest://acl", move |e| r2.lock().unwrap().push(e.payload().to_string()));
        let probe = |label: &str, call: &str| {
            let js = format!(
                "window.__TAURI_INTERNALS__.invoke({call}).then(() => 'allowed', e => 'refused: ' + e)
                 .then(r => window.__TAURI_INTERNALS__.invoke('plugin:event|emit', {{ event: 'selftest://acl', payload: '{label} ' + r }}))"
            );
            if let Some(w) = app.get_webview_window(label) { let _ = w.eval(&js); }
        };
        let current = serde_json::to_string(&*s.settings.lock().unwrap()).unwrap();
        probe("dodo", &format!("'save_settings', {{ settings: {current} }}"));
        sleep(800);
        probe("main", "'app_state'");
        sleep(800);
        app.unlisten(id);
        let got = results.lock().unwrap().join(" | ");
        let dodo_refused = got.contains("dodo") && got.split(" | ").any(|r| r.contains("dodo") && r.contains("refused"));
        let main_allowed = got.split(" | ").any(|r| r.contains("main") && r.contains("allowed"));
        add!("capabilities_per_window", Some(dodo_refused && main_allowed), got);

        // 5. The agent cursor
        if let Some(c) = &cursor {
            let cw = HWND(c.hwnd as _);
            let mons = overlay::monitors();
            let m = &mons[0];
            let (cx, cy) = ((m.work_left + m.work_right) / 2, (m.work_top + m.work_bottom) / 2);
            c.move_to(cx, cy);
            c.wait_settled(Duration::from_secs(2));
            sleep(200);
            let ex = unsafe { GetWindowLongPtrW(cw, GWL_EXSTYLE) } as u32;
            let want = (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE).0;
            let r = window_rect(cw);
            let body = POINT { x: r.left + (r.right - r.left) * 2 / 5, y: (r.top + r.bottom) / 2 };
            let under = unsafe { WindowFromPoint(body) };
            add!("cursor_click_through", Some(ex & want == want && under != cw),
                format!("styles present {}, window under the arrow's body is the cursor itself: {}", ex & want == want, under == cw));

            let excluded = count_fill_pixels(r);
            c.exclude_from_capture(false);
            sleep(400);
            let shown = count_fill_pixels(r);
            c.exclude_from_capture(true);
            sleep(400);
            let excluded_again = count_fill_pixels(r);
            add!("cursor_absent_from_screen_capture",
                if shown < 20 { None } else { Some(excluded == 0 && excluded_again == 0) },
                format!("arrow pixels in a screen capture: {excluded} excluded, {shown} with the exclusion off (the control), {excluded_again} excluded again"));

            let mut worst = Vec::new();
            let mut all = Vec::new();
            for (fx, fy) in [(0.15, 0.2), (0.85, 0.8), (0.2, 0.85), (0.8, 0.15)] {
                c.move_to(m.work_left + ((m.work_right - m.work_left) as f64 * fx) as i32, m.work_top + ((m.work_bottom - m.work_top) as f64 * fy) as i32);
                c.wait_settled(Duration::from_secs(2));
                let mut f = c.frames.lock().unwrap().clone();
                if !f.is_empty() { f.remove(0); } // the first interval includes the wait for the command
                worst.push(f.iter().cloned().fold(0.0, f64::max));
                all.extend(f);
                sleep(150);
            }
            let n = all.len();
            let med = median(&mut all);
            let p95 = if n > 0 { all[(n * 95 / 100).min(n - 1)] } else { 0.0 };
            let max = worst.iter().cloned().fold(0.0, f64::max);
            add!("cursor_moves_smoothly", Some(n >= 40 && med <= 20.0 && max <= 50.0),
                format!("{n} frames over 4 moves: median {med:.1} ms, 95th percentile {p95:.1} ms, longest {max:.1} ms"));

            let mut lines = Vec::new();
            let mut ok = true;
            for m in &mons {
                let (x, y) = ((m.work_left + m.work_right) / 2, (m.work_top + m.work_bottom) / 2);
                c.move_to(x, y);
                c.wait_settled(Duration::from_secs(2));
                sleep(100);
                let r = window_rect(cw);
                let (want_w, ..) = overlay::layout(m.dpi as f64 / 96.0);
                let inside = r.left >= m.left - want_w && r.right <= m.right + want_w && r.top >= m.top && r.bottom <= m.bottom;
                ok &= inside && (r.right - r.left) == want_w;
                lines.push(format!("monitor at {},{} {} dpi: arrow window {} px wide (expected {want_w}), on it {inside}", m.left, m.top, m.dpi, r.right - r.left));
            }
            add!("cursor_on_every_monitor", Some(ok), format!("{} monitor(s); {}", mons.len(), lines.join("; ")));
            c.hide();
        }

        // 6. Esc twice, pressed while another app is in front, as when EsyPilot works in Outlook. A helper process opens a
        //    window of its own and presses Esc there. On the test PC no keyboard hook, EsyPilot's or any other program's,
        //    was called for sent keys while an EsyPilot window was in front: an open question, in the M1 report.
        let press = |gap: u64| {
            std::process::Command::new(std::env::current_exe().unwrap_or_default())
                .args(["--press-esc", &gap.to_string()])
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
        };
        let before = s.esc_twice.load(Ordering::SeqCst);
        let seen = crate::keyhook::SEEN.load(Ordering::SeqCst);
        let quick_sent = press(120);
        sleep(400);
        let quick = s.esc_twice.load(Ordering::SeqCst) - before;
        let slow_sent = press(960);
        sleep(400);
        let slow = s.esc_twice.load(Ordering::SeqCst) - before - quick;
        let saw = crate::keyhook::SEEN.load(Ordering::SeqCst) - seen;
        add!("esc_twice_stops", if quick_sent && slow_sent { Some(quick == 1 && slow == 0) } else { None },
            format!("two presses 120 ms apart: {quick} stop (want 1); 960 ms apart: {slow} stops (want 0); key events the hook saw: {saw} (want 8); all pressed: {}",
                quick_sent && slow_sent));

        // 7. The shortcut: hold to talk, tap to type. If another app owns the default, the same code path is tested
        //    with Ctrl+Alt+F10, which this check chooses through the same settings call the window uses.
        let mut registered = *s.shortcut_ok.lock().unwrap();
        let mut key = VK_SPACE;
        let mut note = String::from("Ctrl+Alt+Space");
        if !registered {
            let mut x = s.settings.lock().unwrap().clone();
            x.shortcut = "Ctrl+Alt+F10".into();
            registered = crate::apply_settings(&app, x).is_ok();
            key = VK_F10;
            note = format!("Ctrl+Alt+Space is owned by another app on this PC, so tested with Ctrl+Alt+F10 (registered {registered})");
        }
        if registered && bring_main_forward(&app) {
            let down = [(VK_CONTROL, true), (VK_MENU, true), (key, true)];
            let up = [(key, false), (VK_MENU, false), (VK_CONTROL, false)];
            let sent = keys(&down, 20).is_ok();
            sleep(600);
            let during = *s.state.lock().unwrap();
            let sent = sent && keys(&up, 20).is_ok();
            sleep(300);
            let after = *s.state.lock().unwrap();
            let tapped = bring_main_forward(&app) && keys(&down, 20).is_ok() && keys(&up, 20).is_ok();
            sleep(900);
            let panel = foreground() == dodo;
            let _ = app.emit_to("dodo", "dodo://close-panel", ());
            sleep(500);
            add!("shortcut_hold_and_tap", if sent && tapped { Some(during == "listening" && after == "idle" && panel) } else { None },
                format!("{note}. Held 600 ms: state {during}, released: {after}; tapped: panel focused {panel}"));
        } else {
            add!("shortcut_hold_and_tap", None, format!("{note}; could not register a shortcut or get the foreground"));
        }

        // 8. The log file
        let log = crate::data_dir().join("logs").join(format!("esypilot-{}.log", crate::logs::today()));
        let size = std::fs::metadata(&log).map(|m| m.len()).unwrap_or(0);
        add!("log_file_written", Some(size > 0), format!("{} bytes in today's log", size));

        // Pictures of EsyPilot's own windows for the design check
        let dir = out.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let click = |i: usize| if let Some(w) = app.get_webview_window("main") {
            let _ = w.eval(&format!("document.querySelectorAll('.side .nav')[{i}].click()"));
        };
        for (i, name) in [(0, "main-home"), (3, "main-dodo"), (5, "main-settings")] {
            click(i);
            sleep(700);
            snap(main, &dir.join(format!("{name}.bmp")));
        }
        click(0);
        set_state(&app, "idle");
        sleep(600);
        snap(dodo, &dir.join("dodo-rest.bmp"));
        set_state(&app, "listening");
        sleep(700);
        snap(dodo, &dir.join("dodo-listening.bmp"));
        set_state(&app, "idle");
        let _ = app.emit_to("dodo", "dodo://open-panel", ());
        sleep(900);
        snap(dodo, &dir.join("dodo-panel.bmp"));
        let _ = app.emit_to("dodo", "dodo://close-panel", ());
        let original = s.settings.lock().unwrap().clone();
        let mut x = original.clone();
        x.dodo = false;
        let _ = crate::apply_settings(&app, x);
        sleep(800);
        snap(dodo, &dir.join("capsule.bmp"));
        let _ = crate::apply_settings(&app, original);
        sleep(500);

        // Measured phases, sampled from outside (scripts/measure.ps1)
        set_state(&app, "idle");
        let t = now_ms();
        sleep(30_000);
        phases.push(Phase { name: "idle_main_open", start_ms: t, end_ms: now_ms() });

        let t = now_ms();
        set_state(&app, "listening"); // Dodo animates
        let mut seed = 7u32;
        let started = Instant::now();
        if let Some(c) = &cursor {
            let m = &overlay::monitors()[0];
            while started.elapsed() < Duration::from_secs(20) {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                let fx = (seed >> 8) % 1000;
                let fy = (seed >> 18) % 1000;
                c.move_to(m.work_left + (m.work_right - m.work_left) * fx as i32 / 1000, m.work_top + (m.work_bottom - m.work_top) * fy as i32 / 1000);
                c.wait_settled(Duration::from_secs(2));
                sleep(60);
            }
            c.hide();
        }
        set_state(&app, "idle");
        phases.push(Phase { name: "busy_cursor_moving_dodo_listening", start_ms: t, end_ms: now_ms() });

        sleep(3000);
        let t = now_ms();
        sleep(20_000);
        phases.push(Phase { name: "idle_main_open_after_busy", start_ms: t, end_ms: now_ms() });

        if let Some(w) = app.get_webview_window("main") {
            let _ = w.destroy();
        }
        sleep(5000);
        let t = now_ms();
        sleep(30_000);
        phases.push(Phase { name: "idle_main_closed", start_ms: t, end_ms: now_ms() });
        let gone = app.get_webview_window("main").is_none();
        let core = app.get_webview_window("dodo").is_some() && *s.shortcut_ok.lock().unwrap();
        checks.push(Check { name: "main_closed_core_keeps_running", pass: Some(gone && core),
            detail: format!("main window gone {gone}; Dodo window and shortcut still there {core} (memory: see the sampler)") });
        finish(&app, &out, checks, phases);
    });
}

fn finish(app: &AppHandle, out: &PathBuf, checks: Vec<Check>, phases: Vec<Phase>) {
    let failed = checks.iter().filter(|c| c.pass == Some(false)).count();
    let json = serde_json::json!({ "checks": checks, "phases": phases, "failed": failed });
    let _ = std::fs::write(out, serde_json::to_string_pretty(&json).unwrap());
    info!("self-test finished: {failed} failed");
    app.exit(if failed == 0 { 0 } else { 1 });
}
