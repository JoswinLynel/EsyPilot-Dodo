//! Keyboard and mouse fallbacks (Milestone 2 plan, section 5), for controls UI Automation cannot operate. Every key and
//! click EsyPilot sends is tagged and checked by the gate in `keyhook` at the moment Windows delivers it: it reaches
//! the app only while the target window is still in front (and, for typing, the same control has the focus), and
//! everything stops the moment that changes or the person presses a key or clicks. Text is never put on the clipboard.
//! A click moves the real pointer, because Windows has no reliable alternative, and puts it back afterwards. The pointer
//! is the person's, so a click is refused unless they have allowed it (D-035).
use super::error::ToolError;
use super::permits::Permits;
use super::snapshot::{self, Selector};
use super::tools::{self, Approval, Done, Kind};
use super::{apps, uia, windows as wins};
use crate::keyhook::{gate, PERSON};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow, SetCursorPos};

/// UTF-16 units per SendInput call. The gate checks every key on its own, so this no longer decides what can leak;
/// small chunks only make a stop take effect sooner.
pub const CHUNK: usize = 4;
/// How long the hook may take to decide on the keys sent before EsyPilot stops (Windows drops a hook that hangs).
const SETTLE: Duration = Duration::from_secs(1);

fn key(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, dwExtraInfo: gate::TAG, ..Default::default() } } }
}

fn thread_of(h: windows::Win32::Foundation::HWND) -> u32 {
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(h, None) }
}

fn open_gate(window: windows::Win32::Foundation::HWND, focus: bool, observe: bool) -> Result<gate::Session, ToolError> {
    gate::begin(window, thread_of(window), focus, observe).map_err(|e| ToolError::CannotWatch(format!("{e}, so it does not type or click")))
}

/// The error for a session the gate stopped, or None.
fn stopped(why: u8, c: gate::Counts, total: usize) -> Option<ToolError> {
    let tail = format!("{} of {total} key presses reached the app, {} held back", c.passed, c.held);
    match why {
        gate::TARGET_LEFT => Some(ToolError::ForegroundChanged(format!("another window came to the front, so EsyPilot stopped: {tail}"))),
        gate::NO_FOREGROUND => Some(ToolError::ForegroundChanged(format!("Windows was switching windows, so EsyPilot stopped: {tail}"))),
        gate::FOCUS_MOVED => Some(ToolError::ForegroundChanged(format!("the focus moved to another control, so EsyPilot stopped: {tail}"))),
        gate::WATCH_LOST => Some(ToolError::CannotWatch(format!("EsyPilot could no longer confirm that it sees keyboard and mouse input, so it stopped: {tail}"))),
        w => gate::person_words(w).map(|p| ToolError::PersonActed(format!("{p}, so EsyPilot stopped: {tail}"))),
    }
}

fn send(inputs: &[INPUT]) -> Result<(), ToolError> {
    let n = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    if n as usize != inputs.len() {
        return Err(ToolError::Failed(format!("Windows took {n} of {} input events ({})", inputs.len(), windows::core::Error::from_thread())));
    }
    Ok(())
}

/// Waits until no key or mouse button is held down. A held modifier would change the keys sent (EsyType), and any key
/// or button released once EsyPilot has started counts as the person acting (D-033), so it starts with nothing held.
fn keys_released(max: Duration) -> bool {
    let deadline = Instant::now() + max;
    loop {
        let held = (1..=0xFEi32).any(|k| unsafe { GetAsyncKeyState(k) } as u16 & 0x8000 != 0);
        if !held {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// One unit of text as key events: a line break is Enter, everything else a Unicode character.
fn text_events(units: &[u16]) -> Vec<INPUT> {
    let mut v = Vec::new();
    for &u in units {
        match u {
            0x0D => {}
            0x0A => {
                v.push(key(VK_RETURN, 0, KEYBD_EVENT_FLAGS(0)));
                v.push(key(VK_RETURN, 0, KEYEVENTF_KEYUP));
            }
            _ => {
                v.push(key(VIRTUAL_KEY(0), u, KEYEVENTF_UNICODE));
                v.push(key(VIRTUAL_KEY(0), u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
            }
        }
    }
    v
}

/// Key name to virtual key, for chords like "Ctrl+Shift+Home".
pub fn vk(name: &str) -> Option<VIRTUAL_KEY> {
    let n = name.trim().to_lowercase();
    Some(match n.as_str() {
        "ctrl" | "control" => VK_CONTROL,
        "alt" => VK_MENU,
        "shift" => VK_SHIFT,
        "win" | "super" => VK_LWIN,
        "enter" | "return" => VK_RETURN,
        "tab" => VK_TAB,
        "esc" | "escape" => VK_ESCAPE,
        "space" => VK_SPACE,
        "backspace" => VK_BACK,
        "delete" | "del" => VK_DELETE,
        "home" => VK_HOME,
        "end" => VK_END,
        "pageup" => VK_PRIOR,
        "pagedown" => VK_NEXT,
        "up" => VK_UP,
        "down" => VK_DOWN,
        "left" => VK_LEFT,
        "right" => VK_RIGHT,
        _ if n.len() == 1 && n.chars().all(|c| c.is_ascii_alphanumeric()) => VIRTUAL_KEY(n.to_ascii_uppercase().as_bytes()[0] as u16),
        _ if n.starts_with('f') && n[1..].parse::<u16>().is_ok_and(|f| (1..=12).contains(&f)) => VIRTUAL_KEY(VK_F1.0 + n[1..].parse::<u16>().unwrap() - 1),
        _ => return None,
    })
}

/// The checks before input: element found again, app granted, risk allowed, window in front. Returns the element's
/// rectangle and its target description.
fn prepare(permits: &Permits, sel: &Selector, kind: Kind, focus: bool, approval: Option<&Approval>) -> Result<[i32; 4], ToolError> {
    let (permits, s, k, approval) = (permits.clone(), sel.clone(), kind, approval.copied());
    let rect = uia::call(Duration::from_secs(6), move |u| unsafe {
        let raw = snapshot::read_tree(u, s.hwnd, snapshot::MAX_DEPTH)?;
        let (el, _) = snapshot::find_in(&raw, &s)?;
        let t = tools::target_of(&el, s.pid);
        tools::gate(&permits, &s, &k, &t, approval.is_some())?;
        if let Some(a) = approval {
            a.holds(&t.name, &raw)?;
        }
        if !el.CurrentIsEnabled().is_ok_and(|b| b.as_bool()) {
            return Err(ToolError::Disabled(format!("\"{}\" is disabled", t.name)));
        }
        let r = el.CurrentBoundingRectangle()?;
        Ok([r.left, r.top, r.right, r.bottom])
    })?;
    let window = wins::hwnd(sel.hwnd);
    if unsafe { GetForegroundWindow() } != window && !apps::focus_window(window) {
        return Err(ToolError::ForegroundChanged("the window could not be brought to the front, so nothing was sent".into()));
    }
    if focus {
        let s = sel.clone();
        uia::call(Duration::from_secs(3), move |u| unsafe { snapshot::find_again(u, &s).and_then(|(e, _)| match tools::set_focus(&e, s.hwnd) {
            Err(e @ ToolError::ForegroundChanged(_)) => Err(e),
            _ => Ok(()), // an element that will not take the focus is noticed before typing
        }) })?;
    }
    if !keys_released(Duration::from_millis(1500)) {
        return Err(ToolError::PersonActed("a key or mouse button is held down, so nothing was sent".into()));
    }
    Ok(rect)
}

/// Lets the agent cursor arrive, then looks again: an approval covers only what the window holds now, and the control
/// may have moved. Returns its rectangle. If the person uses the mouse or keyboard meanwhile, as a hand still does just
/// after a yes, it waits until they have been still for as long as the cursor takes, and gives up after 3 s.
fn arrive(sel: &Selector, rect: [i32; 4], kind: String, approval: Option<&Approval>) -> Result<[i32; 4], ToolError> {
    let end = Instant::now() + Duration::from_secs(3);
    loop {
        let person = PERSON.load(Ordering::Relaxed);
        tools::begin(rect, kind.clone())?;
        if PERSON.load(Ordering::Relaxed) == person {
            break;
        }
        if Instant::now() > end {
            tools::finished(false, false);
            return Err(ToolError::PersonActed("you were using the mouse or keyboard, so nothing was sent".into()));
        }
    }
    let (s, approval) = (sel.clone(), approval.copied());
    uia::call(Duration::from_secs(6), move |u| unsafe {
        let raw = snapshot::read_tree(u, s.hwnd, snapshot::MAX_DEPTH)?;
        let (el, _) = snapshot::find_in(&raw, &s)?;
        if let Some(a) = approval {
            a.holds(&tools::target_of(&el, s.pid).name, &raw)?;
        }
        let r = el.CurrentBoundingRectangle()?;
        Ok([r.left, r.top, r.right, r.bottom])
    }).inspect_err(|_| tools::finished(false, false))
}

/// The top-level window in front. Windows sometimes reports a control inside it while the focus moves.
pub fn front() -> windows::Win32::Foundation::HWND {
    use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GA_ROOT};
    let fg = unsafe { GetForegroundWindow() };
    if fg.0.is_null() { fg } else { unsafe { GetAncestor(fg, GA_ROOT) } }
}

fn still_front(window: windows::Win32::Foundation::HWND) -> Result<(), ToolError> {
    if front() == window { Ok(()) } else { Err(ToolError::ForegroundChanged("another window came to the front, so nothing was sent".into())) }
}

fn read_back(sel: &Selector) -> String {
    let s = sel.clone();
    uia::call(Duration::from_secs(3), move |u| unsafe { snapshot::find_again(u, &s).map(|(e, _)| tools::text_of(&e)) }).unwrap_or_default()
}

/// Types text into the element. Each character is sent straight to the field that has the keyboard focus (WM_CHAR,
/// waiting until the app has handled it), never through Windows' shared keyboard queue, so no character can be
/// delivered to another window whatever happens on screen (Milestone 2 review: the queue hands keys to whichever
/// window is in front when it delivers them). Before every character the target window must still be in front, the
/// same field must still have the focus, and the person must not have pressed a key or clicked; otherwise typing stops.
/// A line break is Enter, so text with line breaks is classified as pressing Enter too.
pub fn type_text(permits: &Permits, sel: &Selector, text: &str, approval: Option<&Approval>) -> Result<Done, ToolError> {
    type_text_with(permits, sel, text, false, Duration::from_millis(1), approval).0
}

/// `type_text` with the counts. `pace` is the pause after every `CHUNK` characters. `observe` is for the root-cause
/// diagnostic in the automation test only: it types through the shared keyboard queue as EsyPilot did before the
/// review, with the hook gate counting keys that reach another window instead of holding them back.
pub fn type_text_with(permits: &Permits, sel: &Selector, text: &str, observe: bool, pace: Duration, approval: Option<&Approval>) -> (Result<Done, ToolError>, gate::Counts) {
    let none = gate::Counts { passed: 0, held: 0, elsewhere: 0 };
    macro_rules! tryq { ($e:expr) => { match $e { Ok(v) => v, Err(e) => return (Err(e), none) } } }
    if text.contains('\n') {
        tryq!(prepare(permits, sel, Kind::Keys("Enter".into()), false, approval));
    }
    let rect = tryq!(prepare(permits, sel, Kind::Type, true, approval));
    if observe {
        return through_queue_observed(sel, text, rect, pace);
    }
    let window = wins::hwnd(sel.hwnd);
    let thread = thread_of(window);
    // The field that has the focus must be the chosen element's own window, or the window hosting it. The app may take a
    // moment to move the focus there after it was asked to.
    let s = sel.clone();
    let own = uia::call(Duration::from_secs(3), move |u| unsafe { snapshot::find_again(u, &s).map(|(e, _)| e.CurrentNativeWindowHandle().map(|h| h.0 as isize).unwrap_or(0)) }).unwrap_or(0);
    let in_field = |f: windows::Win32::Foundation::HWND| !f.0.is_null()
        && unsafe { windows::Win32::UI::WindowsAndMessaging::GetAncestor(f, windows::Win32::UI::WindowsAndMessaging::GA_ROOT) } == window
        && (own == 0 || own == f.0 as isize);
    let settle_until = Instant::now() + Duration::from_millis(500);
    let mut field = wins::hwnd(gate::focus_of(thread));
    while !in_field(field) && Instant::now() < settle_until {
        std::thread::sleep(Duration::from_millis(10));
        field = wins::hwnd(gate::focus_of(thread));
    }
    if !in_field(field) {
        return (Err(ToolError::Failed("the focus is not in the chosen field, so nothing was typed".into())), none);
    }
    if is_password_edit(field) {
        return (Err(ToolError::PasswordField("EsyPilot never types into or reads password fields".into())), none);
    }
    LAST_OTHER_FG.store(0, Ordering::Relaxed);
    // Any input that is not EsyPilot's own stops typing at once, and the hooks' heartbeat is checked throughout.
    tryq!(arrive(sel, rect, "Type".into(), approval));
    let session = tryq!(open_gate(window, false, false).inspect_err(|_| tools::finished(false, false)));
    let seen_before = gate::seen();
    let units: Vec<u16> = text.encode_utf16().filter(|&u| u != 0x0D).map(|u| if u == 0x0A { 0x0D } else { u }).collect();
    let before = read_back(sel);
    let mut typed = 0usize;
    let mut stop = None;
    for (k, &u) in units.iter().enumerate() {
        // Checks only between whole characters, so an emoji is never cut in half.
        let mid_pair = k > 0 && (0xD800..0xDC00).contains(&units[k - 1]);
        if !mid_pair {
            let why = match session.stopped() {
                0 if front().0.is_null() => gate::NO_FOREGROUND,
                0 if front() != window => {
                    LAST_OTHER_FG.store(unsafe { GetForegroundWindow() }.0 as isize, Ordering::Relaxed);
                    gate::TARGET_LEFT
                }
                0 if gate::focus_of(thread) != field.0 as isize => gate::FOCUS_MOVED,
                w => w,
            };
            if why != 0 {
                stop = Some(why);
                break;
            }
        }
        if let Err(e) = send_char(field, u) {
            let c = gate::Counts { passed: typed as u64, held: 0, elsewhere: 0 };
            drop(session);
            tools::finished(false, false);
            return (Err(e), c);
        }
        typed += 1;
        session.typed(typed as u64);
        if typed == 8 && units.len() > 8 && read_back(sel) == before {
            drop(session);
            tools::finished(false, false);
            return (Err(ToolError::Failed("this app does not take characters sent to its field directly, so EsyPilot stopped; it does not fall back to the shared keyboard queue".into())),
                gate::Counts { passed: typed as u64, held: 0, elsewhere: 0 });
        }
        if typed % CHUNK == 0 {
            session.pause(pace); // the gate is checked throughout the pause, not only before the next character
        }
    }
    // The program in front when typing stopped, or when it ended: its file name and whether it runs elevated.
    let front = match session.stop_front() { 0 => unsafe { GetForegroundWindow() }.0 as isize, h => h };
    let fi = wins::info(wins::hwnd(front));
    let front = format!("{}{}", std::path::Path::new(&fi.image).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| "unknown".into()), if fi.elevated { " (elevated)" } else { "" });
    let run = LastRun { stop: stop.unwrap_or(0), front, stop_at_us: session.stop_at_us(), reaction_us: session.reaction_us(), typed_after_stop: session.typed_after_stop(), seen: gate::seen().since(&seen_before), since_last_call_ms: gate::since_last_call_ms() };
    info!("typing: {} of {} characters; stop {}; in front {}; reaction {:?} us; {} after the stop; {}", typed, units.len(), run.stop, run.front, run.reaction_us, run.typed_after_stop, run.seen.describe());
    *LAST_RUN.lock().unwrap_or_else(|e| e.into_inner()) = Some(run);
    drop(session);
    let counts = gate::Counts { passed: typed as u64, held: (units.len() - typed) as u64, elsewhere: 0 };
    let r = match stop.and_then(|w| stopped(w, counts, units.len())) {
        Some(e) => Err(e),
        None => Ok(()),
    };
    let observed = read_back(sel);
    let want = text.replace("\r\n", "\n").replace('\n', "\r\n");
    let verified = r.is_ok() && (observed.contains(&want) || observed.contains(text));
    tools::finished(r.is_ok(), verified);
    (r.map(|_| Done { verified, observed, method: "characters to the field", found_by: snapshot::FoundBy::RuntimeId, risk: tools::Risk::Reversible }), counts)
}

/// What the gate saw during the last `type_text` (counts only), for the log and the tests.
#[derive(Debug, Clone, serde::Serialize)]
pub struct LastRun {
    /// Why typing stopped (`gate` reason), 0 if it finished.
    pub stop: u8,
    /// The program in front when it stopped or ended (file name, and "elevated" if it runs as administrator).
    pub front: String,
    /// When the gate stopped, on `gate::now_us`'s clock (0 if it did not).
    pub stop_at_us: u64,
    /// Microseconds from the gate stopping to typing noticing it.
    pub reaction_us: Option<u64>,
    /// Characters delivered after the gate stopped (the one already on its way, at most).
    pub typed_after_stop: u64,
    /// Input that was not EsyPilot's, and heartbeats answered, during the typing.
    pub seen: gate::Seen,
    /// Milliseconds since each hook was last called, when typing ended: [keyboard, mouse].
    pub since_last_call_ms: [u64; 2],
}
pub static LAST_RUN: std::sync::Mutex<Option<LastRun>> = std::sync::Mutex::new(None);

/// The window that was in front when the last `type_text` stopped because the target left the front (diagnostic).
pub static LAST_OTHER_FG: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// One UTF-16 unit to `field`, returning once the app has handled it (or failing if it does not within 2 s).
fn send_char(field: windows::Win32::Foundation::HWND, unit: u16) -> Result<(), ToolError> {
    use windows::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, SMTO_ABORTIFHUNG, SMTO_BLOCK, WM_CHAR};
    let mut out = 0usize;
    let ok = unsafe { SendMessageTimeoutW(field, WM_CHAR, windows::Win32::Foundation::WPARAM(unit as usize), windows::Win32::Foundation::LPARAM(1), SMTO_ABORTIFHUNG | SMTO_BLOCK, 2000, Some(&mut out)) };
    if ok.0 == 0 {
        return Err(ToolError::AppNotResponding("the app did not take the next character within 2 s, so EsyPilot stopped typing".into()));
    }
    Ok(())
}

/// A classic edit control with the password style (defence in depth: the chosen element was already checked).
fn is_password_edit(h: windows::Win32::Foundation::HWND) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetWindowLongW, GWL_STYLE};
    let mut class = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut class) } as usize;
    String::from_utf16_lossy(&class[..n]).to_lowercase().contains("edit") && unsafe { GetWindowLongW(h, GWL_STYLE) } & 0x20 != 0
}

/// The old way, through the shared keyboard queue, with the gate only counting (diagnostic only, see `type_text_with`).
fn through_queue_observed(sel: &Selector, text: &str, rect: [i32; 4], pace: Duration) -> (Result<Done, ToolError>, gate::Counts) {
    let window = wins::hwnd(sel.hwnd);
    let none = gate::Counts { passed: 0, held: 0, elsewhere: 0 };
    if let Err(e) = tools::begin(rect, "Type (diagnostic)".into()) {
        return (Err(e), none);
    }
    let session = match open_gate(window, true, true) { Ok(s) => s, Err(e) => return (Err(e), none) };
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut presses = 0u64;
    let mut r = Ok(());
    for chunk in units.chunks(CHUNK) {
        if unsafe { GetForegroundWindow() } != window {
            r = Err(ToolError::ForegroundChanged("another window came to the front".into()));
            break;
        }
        let events = text_events(chunk);
        presses += (events.len() / 2) as u64;
        if let Err(e) = send(&events) {
            r = Err(e);
            break;
        }
        session.settle(presses, SETTLE);
        std::thread::sleep(pace);
    }
    let c = session.counts();
    drop(session);
    tools::finished(false, false);
    (r.map(|_| Done { verified: false, observed: read_back(sel), method: "shared keyboard queue (diagnostic)", found_by: snapshot::FoundBy::RuntimeId, risk: tools::Risk::Reversible }), c)
}

/// Presses a key chord such as "Ctrl+A" or "Shift+Home" with the element focused.
pub fn press_keys(permits: &Permits, sel: &Selector, chord: &str, approval: Option<&Approval>) -> Result<Done, ToolError> {
    let keys: Vec<VIRTUAL_KEY> = chord.split('+').map(|k| vk(k).ok_or_else(|| ToolError::Failed(format!("unknown key \"{k}\"")))).collect::<Result<_, _>>()?;
    let rect = prepare(permits, sel, Kind::Keys(chord.into()), true, approval)?;
    let window = wins::hwnd(sel.hwnd);
    arrive(sel, rect, format!("Keys {chord}"), approval)?;
    let session = still_front(window).and_then(|_| open_gate(window, true, false)).inspect_err(|_| tools::finished(false, false))?;
    let mut events: Vec<INPUT> = keys.iter().map(|&k| key(k, 0, KEYBD_EVENT_FLAGS(0))).collect();
    events.extend(keys.iter().rev().map(|&k| key(k, 0, KEYEVENTF_KEYUP)));
    let r = send(&events).and_then(|_| if session.settle(keys.len() as u64, SETTLE) { Ok(()) } else { Err(ToolError::Failed("the keyboard guard did not answer".into())) });
    let r = r.and_then(|_| stopped(session.stopped(), session.counts(), keys.len()).map_or(Ok(()), Err));
    drop(session);
    tools::finished(r.is_ok(), false);
    r?;
    Ok(Done { verified: false, observed: format!("{chord} sent"), method: "keyboard", found_by: snapshot::FoundBy::RuntimeId, risk: tools::Risk::Reversible })
}

/// Clicks the middle of the element with the real pointer, then puts the pointer back where it was. Returns whether
/// the pointer is back exactly. Refused, before anything is touched, unless the person lets EsyPilot borrow the pointer.
pub fn click(permits: &Permits, sel: &Selector, approval: Option<&Approval>) -> Result<(Done, bool), ToolError> {
    if !permits.pointer {
        return Err(ToolError::Denied("this needs a real click, which would borrow your mouse pointer for a moment, so it needs your OK first".into()));
    }
    let r = prepare(permits, sel, Kind::Click, false, approval)?;
    let window = wins::hwnd(sel.hwnd);
    let r = arrive(sel, r, "Click".into(), approval)?;
    still_front(window).inspect_err(|_| tools::finished(false, false))?;
    let (x, y) = ((r[0] + r[2]) / 2, (r[1] + r[3]) / 2);
    let mut was = POINT::default();
    unsafe { GetCursorPos(&mut was) }.map_err(|e| ToolError::Failed(format!("pointer position unknown: {e}")))?;
    // The window at the point must be the target's (a window on top of it would get the click).
    let at = unsafe { windows::Win32::UI::WindowsAndMessaging::GetAncestor(windows::Win32::UI::WindowsAndMessaging::WindowFromPoint(POINT { x, y }), windows::Win32::UI::WindowsAndMessaging::GA_ROOT) };
    if at != window {
        tools::finished(false, false);
        return Err(ToolError::ForegroundChanged("another window covers that point, so EsyPilot did not click".into()));
    }
    let session = open_gate(window, false, false)?;
    let m = |flags: MOUSE_EVENT_FLAGS| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, dwExtraInfo: gate::TAG, ..Default::default() } } };
    let res = unsafe { SetCursorPos(x, y) }.map_err(|e| ToolError::Failed(e.to_string()))
        .and_then(|_| send(&[m(MOUSEEVENTF_LEFTDOWN), m(MOUSEEVENTF_LEFTUP)]))
        .and_then(|_| if session.settle(1, SETTLE) { Ok(()) } else { Err(ToolError::Failed("the mouse guard did not answer".into())) })
        .and_then(|_| stopped(session.stopped(), session.counts(), 1).map_or(Ok(()), Err));
    drop(session);
    std::thread::sleep(Duration::from_millis(30));
    let _ = unsafe { SetCursorPos(was.x, was.y) };
    let mut now = POINT::default();
    let _ = unsafe { GetCursorPos(&mut now) };
    tools::finished(res.is_ok(), false);
    res?;
    Ok((Done { verified: false, observed: format!("clicked at {x},{y}"), method: "mouse", found_by: snapshot::FoundBy::RuntimeId, risk: tools::Risk::Reversible }, now.x == was.x && now.y == was.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_names() {
        assert_eq!(vk("Ctrl"), Some(VK_CONTROL));
        assert_eq!(vk("a"), Some(VIRTUAL_KEY(b'A' as u16)));
        assert_eq!(vk("F12"), Some(VK_F12));
        assert_eq!(vk("f13"), None);
        assert_eq!(vk("Nonsense"), None);
    }

    #[test]
    fn text_becomes_unicode_keys_and_enter() {
        let units: Vec<u16> = "a\r\n🙂".encode_utf16().collect();
        let ev = text_events(&units);
        assert_eq!(ev.len(), 2 + 2 + 4, "a, Enter, and the emoji's two UTF-16 units; \\r dropped");
        unsafe {
            assert_eq!(ev[2].Anonymous.ki.wVk, VK_RETURN);
            assert_eq!(ev[4].Anonymous.ki.dwFlags, KEYEVENTF_UNICODE);
        }
    }
}
