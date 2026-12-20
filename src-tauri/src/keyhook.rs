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
    WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_RBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN,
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
                warn!("keyhook: the mouse hook could not be installed; automation will not type or click");
            } else {
                gate::INSTALLED.store(true, std::sync::atomic::Ordering::SeqCst); // both hooks run: automation may send input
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
        let injected = kb.flags.0 & LLKHF_INJECTED.0 != 0;
        if down && !injected {
            PERSON.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            gate::person(gate::PERSON_KEY);
        }
        if injected && kb.dwExtraInfo == gate::TAG && !gate::key(down, kb.vkCode << 16 | kb.scanCode) {
            return LRESULT(1); // EsyPilot's own key, held back: the target is no longer in front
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
        let injected = m.flags & LLMHF_INJECTED != 0;
        if press && !injected {
            PERSON.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            gate::person(gate::PERSON_CLICK);
        }
        let button = matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP);
        let which = match msg { WM_LBUTTONDOWN | WM_LBUTTONUP => 1, WM_RBUTTONDOWN | WM_RBUTTONUP => 2, _ => 3 };
        if injected && button && m.dwExtraInfo == gate::TAG && !gate::key(matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN), 0xFFFF_0000 | which) {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// The gate for EsyPilot's own keys and clicks (Milestone 2 review, input leak). `SendInput` only queues events; Windows
/// decides which window gets each one later, when it processes it, and gives it to whichever window is in front then.
/// A check made before sending can therefore never be sure. This hook is called for every event at the moment it is
/// processed, before it is handed to a window, so it is where EsyPilot's events are checked: while a session is open,
/// each of EsyPilot's key or button presses passes only if the target window is still in front and, when known, the
/// same control still has the keyboard focus. Once one is held back, or the person presses a key or clicks, every later
/// press is held back too. A release passes only if its press did, so no key is left held down and none is released in
/// another window.
pub mod gate {
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, AtomicU8, Ordering::SeqCst};
    use std::sync::Mutex;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetGUIThreadInfo, GUITHREADINFO};

    /// Carried in `dwExtraInfo` by EsyPilot's own events ("ESYP").
    pub const TAG: usize = 0x4553_5950;
    pub const TARGET_LEFT: u8 = 1;
    pub const FOCUS_MOVED: u8 = 2;
    pub const PERSON_KEY: u8 = 3;
    pub const PERSON_CLICK: u8 = 4;
    /// Windows reported no window in front for a moment (it does while switching); stopping is the safe answer.
    pub const NO_FOREGROUND: u8 = 5;

    pub(super) static INSTALLED: AtomicBool = AtomicBool::new(false);
    static ACTIVE: AtomicBool = AtomicBool::new(false);
    /// Diagnostic only: count presses that reach another window instead of holding them back (root-cause evidence).
    static OBSERVE: AtomicBool = AtomicBool::new(false);
    static TARGET: AtomicIsize = AtomicIsize::new(0);
    static FOCUS: AtomicIsize = AtomicIsize::new(0);
    static THREAD: AtomicU32 = AtomicU32::new(0);
    static STOP: AtomicU8 = AtomicU8::new(0);
    static PASSED: AtomicU64 = AtomicU64::new(0);
    static HELD: AtomicU64 = AtomicU64::new(0);
    static ELSEWHERE: AtomicU64 = AtomicU64::new(0);
    static DOWN: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    /// When the gate first stopped, and when the sender first saw it (microseconds), for the manual interruption test.
    static STOP_AT: AtomicU64 = AtomicU64::new(0);
    static SEEN_AT: AtomicU64 = AtomicU64::new(0);
    static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

    fn now_us() -> u64 {
        EPOCH.get_or_init(std::time::Instant::now).elapsed().as_micros() as u64 + 1
    }

    fn stop(why: u8) {
        if STOP.compare_exchange(0, why, SeqCst, SeqCst).is_ok() {
            STOP_AT.store(now_us(), SeqCst);
        }
    }
    static ONE: Mutex<()> = Mutex::new(());

    /// The window with the keyboard focus in `thread`, 0 if none.
    pub fn focus_of(thread: u32) -> isize {
        let mut g = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        if unsafe { GetGUIThreadInfo(thread, &mut g) }.is_ok() { g.hwndFocus.0 as isize } else { 0 }
    }

    /// Why the target is not ready for a press right now, if it is not.
    fn not_ready() -> Option<u8> {
        let fg = unsafe { GetForegroundWindow() };
        let root = if fg.0.is_null() { fg } else { unsafe { windows::Win32::UI::WindowsAndMessaging::GetAncestor(fg, windows::Win32::UI::WindowsAndMessaging::GA_ROOT) } };
        if root.0 as isize != TARGET.load(SeqCst) {
            return Some(TARGET_LEFT);
        }
        let want = FOCUS.load(SeqCst);
        (want != 0 && focus_of(THREAD.load(SeqCst)) != want).then_some(FOCUS_MOVED)
    }

    /// Called by the hooks for each of EsyPilot's events; false holds it back.
    pub(super) fn key(down: bool, id: u32) -> bool {
        let mut pressed = DOWN.lock().unwrap_or_else(|e| e.into_inner());
        if !down {
            // A release goes through only if its press did.
            return match pressed.iter().position(|&k| k == id) {
                Some(i) => { pressed.swap_remove(i); true }
                None => OBSERVE.load(SeqCst),
            };
        }
        if !ACTIVE.load(SeqCst) {
            HELD.fetch_add(1, SeqCst);
            return false;
        }
        let why = if STOP.load(SeqCst) != 0 { Some(STOP.load(SeqCst)) } else { not_ready() };
        match why {
            Some(w) if !OBSERVE.load(SeqCst) => {
                stop(w);
                HELD.fetch_add(1, SeqCst);
                false
            }
            other => {
                if other.is_some() {
                    ELSEWHERE.fetch_add(1, SeqCst);
                }
                pressed.push(id);
                PASSED.fetch_add(1, SeqCst);
                true
            }
        }
    }

    /// The person pressed a key or clicked: if EsyPilot is typing or clicking, it stops at once.
    pub(super) fn person(what: u8) {
        if ACTIVE.load(SeqCst) && !OBSERVE.load(SeqCst) {
            stop(what);
        }
    }

    /// One typing or clicking operation. Only one at a time; closing it (drop) makes the gate hold back everything.
    pub struct Session {
        _one: std::sync::MutexGuard<'static, ()>,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
    pub struct Counts {
        /// EsyPilot's presses that reached the target.
        pub passed: u64,
        /// Its presses held back by the gate.
        pub held: u64,
        /// Diagnostic sessions only: presses that reached another window.
        pub elsewhere: u64,
    }

    /// Opens a session for `target` (a top-level window). With `focus`, the control with the keyboard focus in that
    /// window must also stay the same. Fails when the hooks are not running: then EsyPilot must not send keys at all.
    pub fn begin(target: HWND, thread: u32, focus: bool, observe: bool) -> Result<Session, &'static str> {
        if !super::gate::INSTALLED.load(SeqCst) {
            return Err("the keyboard and mouse guard is not running");
        }
        let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        TARGET.store(target.0 as isize, SeqCst);
        THREAD.store(thread, SeqCst);
        FOCUS.store(if focus { focus_of(thread) } else { 0 }, SeqCst);
        for c in [&PASSED, &HELD, &ELSEWHERE] {
            c.store(0, SeqCst);
        }
        STOP.store(0, SeqCst);
        STOP_AT.store(0, SeqCst);
        SEEN_AT.store(0, SeqCst);
        OBSERVE.store(observe, SeqCst);
        ACTIVE.store(true, SeqCst);
        Ok(Session { _one: one })
    }

    impl Session {
        /// Why the gate stopped this session, 0 if it has not.
        pub fn stopped(&self) -> u8 {
            let why = STOP.load(SeqCst);
            if why != 0 {
                let _ = SEEN_AT.compare_exchange(0, now_us(), SeqCst, SeqCst);
            }
            why
        }
        /// Microseconds from the gate stopping to the sender noticing, once it has.
        pub fn reaction_us(&self) -> Option<u64> {
            let (a, b) = (STOP_AT.load(SeqCst), SEEN_AT.load(SeqCst));
            (a != 0 && b != 0).then(|| b.saturating_sub(a))
        }
        pub fn counts(&self) -> Counts {
            Counts { passed: PASSED.load(SeqCst), held: HELD.load(SeqCst), elsewhere: ELSEWHERE.load(SeqCst) }
        }
        /// Waits until the hook has decided on `presses` presses of this session. False if it did not in time
        /// (Windows removes a hook that stops answering, so the caller must stop sending).
        pub fn settle(&self, presses: u64, within: std::time::Duration) -> bool {
            let end = std::time::Instant::now() + within;
            loop {
                let c = self.counts();
                if c.passed + c.held >= presses {
                    return true;
                }
                if std::time::Instant::now() >= end {
                    return false;
                }
                std::thread::sleep(std::time::Duration::from_micros(200));
            }
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            ACTIVE.store(false, SeqCst);
            OBSERVE.store(false, SeqCst);
        }
    }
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
    fn gate_holds_back_everything_outside_a_session() {
        // No session open: EsyPilot's own presses and their releases never pass, and a release whose press did not
        // pass is never let through.
        assert!(!gate::key(true, 65 << 16));
        assert!(!gate::key(false, 65 << 16));
        assert!(!gate::key(false, 66 << 16));
        gate::person(gate::PERSON_KEY); // the person typing with no session open changes nothing
        assert!(!gate::key(true, 66 << 16));
    }

    #[test]
    fn hook_clock_wrapping_is_handled() {
        let mut e = EscTwice::default();
        e.key(true, true, u32::MAX - 100);
        e.key(true, false, u32::MAX - 50);
        assert!(e.key(true, true, 100));
    }
}
