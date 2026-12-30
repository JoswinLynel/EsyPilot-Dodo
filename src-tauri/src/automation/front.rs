//! `esypilot.exe --front-test <out.json>` (Milestone 4 plan, step 1): when does Windows let EsyPilot bring another
//! program's window to the front? The person presses the shortcut and a button when asked; EsyPilot then brings one of
//! its own two test windows forward in the ordinary way and records whether Windows allowed it. An experiment: the
//! cases pass or fail nothing. The one check is that nothing is typed when Windows refuses. Run by the person through
//! `scripts/front-test.ps1`, which gives it its own data folder.
//! `ESYPILOT_REHEARSE=<n>`: n tries per case with nobody pressing anything, to try out the experiment itself.
use super::error::ToolError;
use super::fixture::Fixture;
use super::{apps, input, permits, snapshot, tools, uia, windows as wins};
use crate::keyhook::gate;
use crate::selftest::{finish, Check};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::ShortcutState;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetLastInputInfo, LASTINPUTINFO, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ev {
    Press,
    Release,
    Button,
    Closed,
}

static EVENTS: Mutex<Option<Sender<Ev>>> = Mutex::new(None);

fn send(e: Ev) -> bool {
    EVENTS.lock().unwrap().as_ref().is_some_and(|tx| tx.send(e).is_ok())
}

/// The shortcut goes to the experiment while it runs, not to Dodo. True if it was taken.
pub fn shortcut(state: ShortcutState) -> bool {
    send(if state == ShortcutState::Pressed { Ev::Press } else { Ev::Release })
}

const NO_INPUT: &str = "no_input";

#[derive(serde::Serialize, Clone, Debug)]
struct Try {
    case: &'static str,
    n: usize,
    front_before: String,
    /// Windows' own record of how long ago the last key press, click or move was.
    ms_since_input: u32,
    menu_open: bool,
    allowed: bool,
    ms: u128,
    /// Only after a refusal, and not in `no_input`: whether UI Automation's own "set focus" brought the window forward.
    ui_automation: Option<bool>,
    front_after: String,
    note: String,
}

fn lock_timeout() -> u32 {
    let mut ms = 0u32;
    let _ = unsafe { SystemParametersInfoW(SPI_GETFOREGROUNDLOCKTIMEOUT, 0, Some(&mut ms as *mut u32 as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    ms
}

struct Lab {
    windows: [HWND; 2],
    rx: Receiver<Ev>,
    page: WebviewWindow,
    rehearse: Option<usize>,
    tries: Vec<Try>,
}

impl Lab {
    /// Which program is in front: never a window title.
    fn front(&self) -> String {
        let h = unsafe { GetForegroundWindow() };
        if h.0.is_null() {
            return "none".into();
        }
        if let Some(i) = self.windows.iter().position(|w| *w == h) {
            return format!("test window {}", i + 1);
        }
        let pid = wins::pid_of(h);
        if pid == std::process::id() {
            return "EsyPilot".into();
        }
        std::path::Path::new(&wins::process_info(pid).0).file_name().map_or("unknown".into(), |f| f.to_string_lossy().to_string())
    }

    /// The test window to bring forward next: the one that is not in front.
    fn other(&self) -> HWND {
        self.windows[(unsafe { GetForegroundWindow() } == self.windows[0]) as usize]
    }

    fn bring(&mut self, case: &'static str, n: usize, target: HWND, note: &str) -> bool {
        let front_before = self.front();
        let mut last = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        let mut gui = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let (ms_since_input, menu_open) = unsafe {
            let _ = GetLastInputInfo(&mut last);
            let _ = GetGUIThreadInfo(0, &mut gui);
            (GetTickCount().wrapping_sub(last.dwTime), gui.flags.0 & (GUI_INMENUMODE.0 | GUI_POPUPMENUMODE.0 | GUI_SYSTEMMENUMODE.0) != 0)
        };
        let t = Instant::now();
        let allowed = apps::focus_window(target);
        let ms = t.elapsed().as_millis();
        // Not without the person's input: on this PC it counts as input itself and gives EsyPilot the right back, which
        // would spoil every try after it.
        let ui_automation = (!allowed && case != NO_INPUT).then(|| {
            let h = target.0 as isize;
            let _ = uia::call(Duration::from_secs(3), move |u| unsafe { Ok(u.ElementFromHandle(wins::hwnd(h))?.SetFocus()?) });
            pause(500);
            unsafe { GetForegroundWindow() == target }
        });
        pause(200); // long enough to see something else, such as the Start menu, come forward afterwards
        self.tries.push(Try { case, n, front_before, ms_since_input, menu_open, allowed, ms, ui_automation, front_after: self.front(), note: note.into() });
        allowed
    }

    fn say(&self, title: &str, text: &str, button: &str) {
        let _ = self.page.eval(format!("say({}, {}, {})", serde_json::json!(title), serde_json::json!(text), serde_json::json!(button)));
    }

    /// Waits for the person. False: the window was closed, or nothing happened for two minutes.
    fn wait(&self, want: Ev) -> bool {
        if self.rehearse.is_some() {
            pause(300);
            if want != Ev::Button {
                return true;
            }
            let _ = self.page.eval("document.getElementById('b').click()"); // the page's own click, no input
        }
        let until = Instant::now() + Duration::from_secs(120);
        while let Ok(e) = self.rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            if e == want {
                return true;
            }
            if e == Ev::Closed {
                return false;
            }
        }
        false
    }

    fn drain(&self) {
        while self.rx.try_recv().is_ok() {}
    }

    /// The second change of window in the same task. `probes`: with the heartbeat that runs while EsyPilot types, which
    /// sends input to the window in front and so might cost EsyPilot its right.
    fn second(&mut self, case: &'static str, n: usize, probes: bool) {
        let until = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < until {
            if probes {
                gate::send_probe(true, true);
            }
            std::thread::sleep(gate::HEARTBEAT);
        }
        let target = self.other();
        self.bring(case, n, target, if probes { "after typing's heartbeat" } else { "" });
    }
}

fn pause(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

/// Set up from outside once the blank page exists; harmless to run again.
const PAGE: &str = r#"
if (document.body && !window.say) {
  document.documentElement.lang = "en";
  document.body.style.cssText = "font:16px 'Segoe UI Variable','Segoe UI',sans-serif;margin:0;padding:24px;color:#1d2a20;background:#fff";
  document.body.innerHTML = '<h1 id="t" style="font-size:22px;font-weight:600;margin:0 0 12px" aria-live="polite"></h1><p id="d" style="margin:0 0 20px;line-height:1.5;white-space:pre-line"></p><button id="b" style="font:inherit;font-weight:600;padding:12px 28px;border:0;border-radius:10px;background:#2f6b45;color:#fff"></button>';
  let n = 0;
  document.getElementById("b").onclick = () => { document.title = "pressed " + ++n; };
  window.say = (t, d, b) => { document.getElementById("t").textContent = t; document.getElementById("d").textContent = d;
    const x = document.getElementById("b"); x.textContent = b; x.style.visibility = b ? "visible" : "hidden"; };
  document.title = "ready";
}
"#;

/// Tries allowed and made, per case and note, in the order they were first seen.
fn tally(tries: &[Try]) -> Vec<(&'static str, String, usize, usize)> {
    let mut rows: Vec<(&'static str, String, usize, usize)> = Vec::new();
    for t in tries {
        let i = rows.iter().position(|r| r.0 == t.case && r.1 == t.note).unwrap_or_else(|| {
            rows.push((t.case, t.note.clone(), 0, 0));
            rows.len() - 1
        });
        rows[i].2 += t.allowed as usize;
        rows[i].3 += 1;
    }
    rows
}

pub fn run(app: AppHandle, out: PathBuf) {
    std::thread::spawn(move || {
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let mut checks = Vec::new();
        if let Err(e) = experiment(&app, &out, &mut checks) {
            checks.push(Check { name: "front_experiment", pass: Some(false), detail: e });
        }
        *EVENTS.lock().unwrap() = None;
        finish(&app, &out, checks, Vec::new());
    });
}

fn experiment(app: &AppHandle, out: &std::path::Path, checks: &mut Vec<Check>) -> Result<(), String> {
    let scratch = out.parent().map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let rehearse = std::env::var("ESYPILOT_REHEARSE").ok().and_then(|n| n.parse::<usize>().ok());
    let (key, key_ok) = {
        let s = app.state::<crate::Shared>();
        let k = (s.settings.lock().unwrap().shortcut.clone(), *s.shortcut_ok.lock().unwrap());
        k
    };
    let (tx, rx) = channel();
    *EVENTS.lock().unwrap() = Some(tx);
    let page = WebviewWindowBuilder::new(app, "front-test", WebviewUrl::External("about:blank".parse().unwrap()))
        .title("EsyPilot window check").inner_size(430.0, 330.0).position(24.0, 24.0).resizable(false).always_on_top(true)
        .on_document_title_changed(|_, title| {
            if title.starts_with("pressed") || title == "ready" {
                send(Ev::Button);
            }
        })
        .build().map_err(|e| format!("the experiment's window did not open: {e}"))?;
    page.on_window_event(|e| {
        if let tauri::WindowEvent::Destroyed = e {
            send(Ev::Closed);
        }
    });
    if !(0..40).any(|_| {
        let _ = page.eval(PAGE);
        rx.recv_timeout(Duration::from_millis(500)) == Ok(Ev::Button)
    }) {
        return Err("the experiment's window did not load".into());
    }
    let (a, b) = (Fixture::start(&scratch)?, Fixture::start(&scratch)?);
    let mut lab = Lab { windows: [a.hwnd, b.hwnd], rx, page, rehearse, tries: Vec::new() };
    if !key_ok && rehearse.is_none() {
        lab.say("The shortcut is taken", &format!("Another program uses {key}, most likely EsyPilot itself. Quit it from its tray icon, then run this check again."), "Close");
        lab.wait(Ev::Button);
        return Err(format!("{key} could not be registered, so nothing was tried"));
    }
    let stopped = cases(&mut lab, &key);
    checks.push(Check { name: "front_stopped_early", pass: None, detail: if stopped { "yes" } else { "no" }.into() });
    checks.push(Check { name: "foreground_lock_timeout_ms", pass: None, detail: lock_timeout().to_string() });
    if !stopped {
        let permits = {
            let s = app.state::<crate::Shared>();
            let db = s.db.lock().unwrap();
            let _ = permits::grant_app(&db, "powershell.exe", "", ""); // the test windows, in this test's own data folder
            permits::Permits::load(&db, "")
        };
        checks.push(refused_types_nothing(&permits, lab.windows));
    }
    let rows = tally(&lab.tries);
    for (case, note, ok, all) in &rows {
        let missed: Vec<&Try> = lab.tries.iter().filter(|t| t.case == *case && t.note == *note && !t.allowed).collect();
        let mut fronts: Vec<String> = missed.iter().map(|t| format!("{} then {}", t.front_before, t.front_after)).collect();
        fronts.sort();
        fronts.dedup();
        checks.push(Check { name: case, pass: None, detail: format!("{ok} of {all} allowed{}{}{}", if note.is_empty() { String::new() } else { format!(" ({note})") },
            if missed.iter().all(|t| t.ui_automation.is_none()) { String::new() } else { format!("; UI Automation brought {} of the {} others forward", missed.iter().filter(|t| t.ui_automation == Some(true)).count(), missed.len()) },
            if fronts.is_empty() { String::new() } else { format!("; in front before and after a refusal: {}", fronts.join(", ")) }) });
    }
    let _ = std::fs::write(out.with_file_name("tries.json"), serde_json::to_string_pretty(&lab.tries).unwrap_or_default());
    let total: usize = rows.iter().map(|r| r.3).sum();
    lab.say(if stopped { "Stopped early" } else { "Done. Thank you" }, &format!("{total} tries recorded. You can close this window and go back to the chat."), "Close");
    if rehearse.is_none() {
        lab.drain();
        lab.wait(Ev::Button);
    }
    a.close();
    b.close();
    Ok(())
}

/// Runs every case. True if the person stopped it.
fn cases(lab: &mut Lab, key: &str) -> bool {
    let many = lab.rehearse.unwrap_or(20);
    let few = lab.rehearse.unwrap_or(10);
    lab.say("Window check", "This takes about seven minutes. EsyPilot brings its two test windows forward in turn and notes when Windows refuses.\n\nDo only what this box asks. Close it to stop.", "Start");
    if !lab.wait(Ev::Button) {
        return true;
    }
    let ask = format!("Press {key} once, then let go. Do not click anything.");

    // Straight after the shortcut, then a second change in the same task.
    for n in 1..=many {
        lab.say(&format!("Part 1 of 5: press {n} of {many}"), &ask, "");
        lab.drain();
        if !lab.wait(Ev::Press) {
            return true;
        }
        let target = lab.other();
        lab.bring("shortcut_at_once", n, target, "");
        lab.say("Wait", "", "");
        if !lab.wait(Ev::Release) {
            return true;
        }
        lab.second("second_change_after_shortcut", n, n % 2 == 1);
    }
    // Five seconds after the shortcut: speech and Gemini take that long in real use.
    for n in 1..=few {
        lab.say(&format!("Part 2 of 5: press {n} of {few}"), &format!("{ask} Then wait about six seconds."), "");
        lab.drain();
        if !lab.wait(Ev::Press) || !lab.wait(Ev::Release) {
            return true;
        }
        lab.say("Wait", "", "");
        pause(5000);
        let target = lab.other();
        lab.bring("five_seconds_after_shortcut", n, target, "");
    }
    // The same wait, but EsyPilot's own window comes forward at the press and holds the front until then.
    for n in 1..=few {
        lab.say(&format!("Part 3 of 5: press {n} of {few}"), &format!("{ask} Then wait about six seconds."), "");
        lab.drain();
        if !lab.wait(Ev::Press) {
            return true;
        }
        let Ok(own) = lab.page.hwnd() else { return true };
        lab.bring("own_window_at_shortcut", n, HWND(own.0 as _), "");
        lab.say("Wait", "", "");
        if !lab.wait(Ev::Release) {
            return true;
        }
        pause(5000);
        let target = lab.other();
        lab.bring("five_seconds_with_own_window_in_front", n, target, "");
    }
    // A click on a button in EsyPilot, as Send and "Bring forward" will be; half of them wait as long as Gemini does.
    for n in 1..=many {
        lab.say(&format!("Part 4 of 5: click {n} of {many}"), "Click Send, then wait for the next number.", "Send");
        lab.drain();
        if !lab.wait(Ev::Button) {
            return true;
        }
        lab.say("Wait", "", "");
        let late = n % 2 == 0;
        if late {
            pause(3000);
        }
        let target = lab.other();
        lab.bring("send_button", n, target, if late { "3 s later" } else { "at once" });
        lab.second("second_change_after_send", n, n % 4 >= 2);
    }
    // No input to EsyPilot at all: the person's last click was in another program.
    lab.say("Part 5 of 5: hands off", "Click once on the grey part of the test window. Then take your hands off the keyboard and mouse until this box says Done (about a minute).", "");
    if lab.rehearse.is_none() {
        let until = Instant::now() + Duration::from_secs(120);
        let _ = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) }; // forgets earlier clicks
        while unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } == 0 || !lab.windows.contains(&unsafe { GetForegroundWindow() }) {
            if Instant::now() > until || lab.rx.try_recv() == Ok(Ev::Closed) {
                return true;
            }
            pause(20);
        }
        pause(1500);
    } else {
        // Stands in for the person's click: a helper program presses Shift in the test window in front.
        let front = unsafe { GetForegroundWindow() }.0 as isize;
        let sent = std::process::Command::new(std::env::current_exe().unwrap_or_default()).args(["--send-input", "key", &front.to_string()]).status();
        info!("window experiment rehearsal: Shift from the helper, exit {:?}", sent.map(|s| s.code()));
        pause(1500);
    }
    for n in 1..=many {
        let target = lab.other();
        lab.bring(NO_INPUT, n, target, "");
    }
    false
}

/// With Windows refusing, EsyPilot is asked to type, press keys and move the focus in the test window behind: each must
/// say it was refused, neither window may get a character, and the window in front must stay there.
pub fn refused_types_nothing(permits: &permits::Permits, windows: [HWND; 2]) -> Check {
    const NAME: &str = "front_refused_types_nothing";
    let check = |pass, detail| Check { name: NAME, pass, detail };
    let mut notes = Vec::new();
    for w in windows {
        let h = w.0 as isize;
        match uia::call(Duration::from_secs(5), move |u| snapshot::take(u, h)).map(|s| s.by_automation_id("notes").map(|(_, x)| x.clone())) {
            Ok(Some(x)) => notes.push(x),
            other => return check(Some(false), format!("a test window could not be read: {:?}", other.err())),
        }
    }
    let before = input::front();
    let Some(at) = windows.iter().position(|w| *w == before) else { return check(None, "no test window was in front, so nothing was tried".into()) };
    if apps::focus_window(windows[1 - at]) {
        return check(None, "Windows allowed the window forward, so there was no refusal to test".into());
    }
    let back = &notes[1 - at];
    let tried = [
        ("type", input::type_text(permits, back, "never", None)),
        ("keys", input::press_keys(permits, back, "Shift+Home", None)),
        ("focus", tools::act(permits, back, tools::Action::Focus, None)),
    ];
    let same = input::front() == before;
    let held: Vec<_> = notes.iter().map(|n| tools::act(permits, n, tools::Action::Read, None).map(|d| d.observed)).collect();
    let refused = tried.iter().all(|(_, r)| matches!(r, Err(ToolError::ForegroundChanged(_))));
    check(Some(refused && same && held.iter().all(|t| t.as_ref().is_ok_and(|t| t.is_empty()))), format!("{tried:?}; same window in front afterwards {same}; the two fields hold {held:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tally_counts_each_case_and_note_apart() {
        let t = |case, note: &str, allowed| Try { case, n: 1, front_before: String::new(), ms_since_input: 0, menu_open: false, allowed, ms: 0, ui_automation: None, front_after: String::new(), note: note.into() };
        let rows = tally(&[t("a", "", true), t("b", "late", false), t("a", "", false), t("b", "", true)]);
        assert_eq!(rows, vec![("a", String::new(), 1, 2), ("b", "late".into(), 0, 1), ("b", String::new(), 1, 1)]);
    }
}
