//! Keyboard and mouse fallbacks (Milestone 2 plan, section 5), for controls UI Automation cannot operate. Input goes
//! only to a verified foreground window: before every chunk of keys or a click, the window in front must still be the
//! target, and the person must not have pressed a key or clicked meanwhile. Text is never put on the clipboard.
//! A click moves the real pointer, because Windows has no reliable alternative, and puts it back afterwards.
use super::error::ToolError;
use super::permits::Permits;
use super::snapshot::{self, Selector};
use super::tools::{self, ActionEvent, Done, Kind};
use super::{apps, uia, windows as wins};
use crate::keyhook::PERSON;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow, SetCursorPos};

/// UTF-16 units per SendInput call. The guard runs between chunks, but keys already queued go to whichever window is
/// in front when Windows delivers them, so if another window comes forward mid-chunk up to one chunk can land there.
/// Kept small for that reason (measured in the automation test).
pub const CHUNK: usize = 4;

fn key(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, ..Default::default() } } }
}

fn send(inputs: &[INPUT]) -> Result<(), ToolError> {
    let n = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    if n as usize != inputs.len() {
        return Err(ToolError::Failed(format!("Windows took {n} of {} input events ({})", inputs.len(), windows::core::Error::from_thread())));
    }
    Ok(())
}

/// Waits until the person has let go of Ctrl, Alt, Shift and Win, so they cannot change the keys sent (EsyType).
fn modifiers_released(max: Duration) -> bool {
    let deadline = Instant::now() + max;
    loop {
        let held = [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } as u16 & 0x8000 != 0);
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
fn prepare(permits: &Permits, sel: &Selector, kind: Kind, focus: bool) -> Result<[i32; 4], ToolError> {
    let (permits, s, k) = (permits.clone(), sel.clone(), kind);
    let rect = uia::call(Duration::from_secs(6), move |u| unsafe {
        let (el, _) = snapshot::find_again(u, &s)?;
        let t = tools::target_of(&el, s.pid);
        tools::gate(&permits, s.pid, &k, &t, false)?;
        if !el.CurrentIsEnabled().is_ok_and(|b| b.as_bool()) {
            return Err(ToolError::Disabled(format!("\"{}\" is disabled", t.name)));
        }
        if focus {
            let _ = el.SetFocus();
        }
        let r = el.CurrentBoundingRectangle()?;
        Ok([r.left, r.top, r.right, r.bottom])
    })?;
    let window = wins::hwnd(sel.hwnd);
    if unsafe { GetForegroundWindow() } != window && !apps::focus_window(window) {
        return Err(ToolError::ForegroundChanged("the window could not be brought to the front, so nothing was sent".into()));
    }
    if focus {
        // SetFocus above may have been asked before the window was in front.
        let s = sel.clone();
        let _ = uia::call(Duration::from_secs(3), move |u| unsafe { snapshot::find_again(u, &s).map(|(e, _)| { let _ = e.SetFocus(); }) });
    }
    if !modifiers_released(Duration::from_millis(1500)) {
        return Err(ToolError::ForegroundChanged("a modifier key is held down; nothing was sent".into()));
    }
    Ok(rect)
}

fn guard(window: windows::Win32::Foundation::HWND, person_before: u64, sent: usize) -> Result<(), ToolError> {
    if unsafe { GetForegroundWindow() } != window {
        return Err(ToolError::ForegroundChanged(format!("another window came to the front; stopped after {sent} characters")));
    }
    if PERSON.load(Ordering::Relaxed) != person_before {
        return Err(ToolError::PersonActed(format!("you pressed a key or clicked; stopped after {sent} characters")));
    }
    Ok(())
}

fn read_back(sel: &Selector) -> String {
    let s = sel.clone();
    uia::call(Duration::from_secs(3), move |u| unsafe { snapshot::find_again(u, &s).map(|(e, _)| tools::text_of(&e)) }).unwrap_or_default()
}

/// Types text into the element as Unicode key events. A line break is Enter, so text with line breaks is classified as
/// pressing Enter too (Enter sends messages in chat and email apps).
pub fn type_text(permits: &Permits, sel: &Selector, text: &str) -> Result<Done, ToolError> {
    if text.contains('\n') {
        prepare(permits, sel, Kind::Keys("Enter".into()), false)?;
    }
    let rect = prepare(permits, sel, Kind::Type, true)?;
    let window = wins::hwnd(sel.hwnd);
    let person = PERSON.load(Ordering::Relaxed);
    tools::emit(ActionEvent::Started { rect, kind: "Type".into() });
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut sent = 0;
    let r = (|| -> Result<(), ToolError> {
        for chunk in units.chunks(CHUNK) {
            guard(window, person, sent)?;
            send(&text_events(chunk))?;
            sent += String::from_utf16_lossy(chunk).chars().count();
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(())
    })();
    std::thread::sleep(Duration::from_millis(150));
    let observed = read_back(sel);
    let want = text.replace("\r\n", "\n").replace('\n', "\r\n");
    let verified = r.is_ok() && (observed.contains(&want) || observed.contains(text));
    tools::emit(ActionEvent::Finished { ok: r.is_ok(), verified });
    r?;
    Ok(Done { verified, observed, method: "keyboard", found_by: snapshot::FoundBy::RuntimeId, risk: tools::Risk::Reversible })
}

/// Presses a key chord such as "Ctrl+A" or "Shift+Home" with the element focused.
pub fn press_keys(permits: &Permits, sel: &Selector, chord: &str) -> Result<Done, ToolError> {
    let keys: Vec<VIRTUAL_KEY> = chord.split('+').map(|k| vk(k).ok_or_else(|| ToolError::Failed(format!("unknown key \"{k}\"")))).collect::<Result<_, _>>()?;
    let rect = prepare(permits, sel, Kind::Keys(chord.into()), true)?;
    let window = wins::hwnd(sel.hwnd);
    guard(window, PERSON.load(Ordering::Relaxed), 0)?;
    tools::emit(ActionEvent::Started { rect, kind: format!("Keys {chord}") });
    let mut events: Vec<INPUT> = keys.iter().map(|&k| key(k, 0, KEYBD_EVENT_FLAGS(0))).collect();
    events.extend(keys.iter().rev().map(|&k| key(k, 0, KEYEVENTF_KEYUP)));
    let r = send(&events);
    tools::emit(ActionEvent::Finished { ok: r.is_ok(), verified: false });
    r?;
    Ok(Done { verified: false, observed: format!("{chord} sent"), method: "keyboard", found_by: snapshot::FoundBy::RuntimeId, risk: tools::Risk::Reversible })
}

/// Clicks the middle of the element with the real pointer, then puts the pointer back where it was. Returns whether
/// the pointer is back exactly.
pub fn click(permits: &Permits, sel: &Selector) -> Result<(Done, bool), ToolError> {
    let r = prepare(permits, sel, Kind::Click, false)?;
    let window = wins::hwnd(sel.hwnd);
    guard(window, PERSON.load(Ordering::Relaxed), 0)?;
    let (x, y) = ((r[0] + r[2]) / 2, (r[1] + r[3]) / 2);
    let mut was = POINT::default();
    unsafe { GetCursorPos(&mut was) }.map_err(|e| ToolError::Failed(format!("pointer position unknown: {e}")))?;
    tools::emit(ActionEvent::Started { rect: r, kind: "Click".into() });
    let m = |flags: MOUSE_EVENT_FLAGS| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, ..Default::default() } } };
    let res = unsafe { SetCursorPos(x, y) }.map_err(|e| ToolError::Failed(e.to_string()))
        .and_then(|_| send(&[m(MOUSEEVENTF_LEFTDOWN), m(MOUSEEVENTF_LEFTUP)]));
    std::thread::sleep(Duration::from_millis(30));
    let _ = unsafe { SetCursorPos(was.x, was.y) };
    let mut now = POINT::default();
    let _ = unsafe { GetCursorPos(&mut now) };
    tools::emit(ActionEvent::Finished { ok: res.is_ok(), verified: false });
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
