//! Esc pressed twice stops everything, wherever the focus is. A low-level keyboard hook (EsyType's keyhook.rs pattern)
//! notes only whether a key was Esc, pressed or released, and when; it passes every key on and does no work itself,
//! so typing is never slowed. A second thread decides whether two presses make a stop. No key codes other than Esc
//! leave the hook, so nothing typed is ever recorded.
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, SetWindowsHookExW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN,
    WM_KEYUP, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN,
};

/// Two Esc presses within this many milliseconds.
pub const WINDOW_MS: u32 = 500;

/// (is Esc, pressed, time in ms from the hook)
static EVENTS: OnceLock<Mutex<Sender<(bool, bool, u32)>>> = OnceLock::new();
/// Key events the hook has seen (a count only), so the self-test can tell a missing hook from a missed pair.
pub static SEEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Key presses, clicks and wheel turns that came from the person, not from a program (counts only, nothing else is
/// kept). Automation stops typing or clicking when this changes under it (Milestone 2 plan, section 5).
pub static PERSON: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[derive(Default)]
pub struct EscTwice {
    last: Option<u32>,
    held: bool,
}

impl EscTwice {
    /// True on the press that completes "Esc twice". Holding Esc (key repeat) counts once; any other key in between
    /// starts again.
    pub fn key(&mut self, esc: bool, down: bool, time: u32) -> bool {
        if !esc {
            if down {
                self.last = None;
            }
            return false;
        }
        if !down {
            self.held = false;
            return false;
        }
        if std::mem::replace(&mut self.held, true) {
            return false;
        }
        match self.last {
            Some(l) if time.wrapping_sub(l) <= WINDOW_MS => {
                self.last = None;
                true
            }
            _ => {
                self.last = Some(time);
                false
            }
        }
    }
}

/// Installs the hook; `on_stop` runs on the hook's helper thread each time Esc is pressed twice.
pub fn start(on_stop: impl Fn() + Send + 'static) {
    let (tx, rx) = channel();
    if EVENTS.set(Mutex::new(tx)).is_err() {
        return;
    }
    std::thread::spawn(move || {
        let mut esc = EscTwice::default();
        for (is_esc, down, time) in rx {
            if esc.key(is_esc, down, time) {
                on_stop();
            }
        }
    });
    std::thread::Builder::new()
        .name("keyhook".into())
        .spawn(|| unsafe {
            let module = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).ok();
            if SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), module.map(|m| m.into()), 0).is_err() {
                warn!("keyhook: the keyboard hook could not be installed; Esc twice will not stop tasks");
                return;
            }
            if SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), module.map(|m| m.into()), 0).is_err() {
                warn!("keyhook: the mouse hook could not be installed; the person's clicks will not pause automation");
            }
            info!("keyboard hook installed");
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {} // the hook runs on this thread's message loop
        })
        .ok();
}

unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let msg = wparam.0 as u32;
        let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        if down && kb.flags.0 & LLKHF_INJECTED.0 == 0 {
            PERSON.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        if down || msg == WM_KEYUP || msg == WM_SYSKEYUP {
            SEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if let Some(tx) = EVENTS.get() {
                let _ = tx.lock().map(|t| t.send((kb.vkCode == VK_ESCAPE.0 as u32, down, kb.time)));
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

/// Counts the person's clicks and wheel turns (not moves); passes everything on.
unsafe extern "system" fn mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let m = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        let msg = wparam.0 as u32;
        let press = matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN | WM_MOUSEWHEEL | WM_MOUSEHWHEEL);
        if press && m.flags & LLMHF_INJECTED == 0 {
            PERSON.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_quick_presses_stop() {
        let mut e = EscTwice::default();
        assert!(!e.key(true, true, 1000));
        assert!(!e.key(true, false, 1050));
        assert!(e.key(true, true, 1300), "second press within the window");
        assert!(!e.key(true, false, 1350));
        assert!(!e.key(true, true, 1400), "a third press starts a new pair");
    }

    #[test]
    fn slow_presses_held_key_and_other_keys_do_not_stop() {
        let mut e = EscTwice::default();
        e.key(true, true, 0);
        e.key(true, false, 50);
        assert!(!e.key(true, true, 50 + WINDOW_MS + 100), "too slow");
        assert!(!e.key(true, true, 700), "key repeat while held");
        assert!(!e.key(true, true, 750), "key repeat while held");
        e.key(true, false, 800);
        e.key(true, true, 2000);
        e.key(true, false, 2050);
        e.key(false, true, 2100); // another key between the presses
        assert!(!e.key(true, true, 2200));
    }

    #[test]
    fn hook_clock_wrapping_is_handled() {
        let mut e = EscTwice::default();
        e.key(true, true, u32::MAX - 100);
        e.key(true, false, u32::MAX - 50);
        assert!(e.key(true, true, 100));
    }
}
