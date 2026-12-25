//! The low-level keyboard and mouse hooks (EsyType's keyhook.rs pattern), on their own thread.
//! - Esc pressed twice stops everything, wherever the focus is. The hook notes only whether a key was Esc, pressed or
//!   released, and when; a second thread decides whether two presses make a stop. No other key codes leave the hook,
//!   so nothing typed is ever recorded.
//! - The input gate (`gate`): while EsyPilot types or clicks, any keyboard or mouse event that does not carry
//!   EsyPilot's own tag stops it at once (D-033), and the hooks' own health is checked by a heartbeat.
//! - Raw Input (D-034), beside the hooks: a hidden window on the same thread receives every keyboard and mouse event
//!   from a real device, even in the background. Another program's mouse hook cannot hide a pointer move from it, but
//!   on the development PC a keyboard hook that swallows a key hides it from Raw Input too (input diagnostic, 21 Dec).
//!   An event from a device stops automation. EsyPilot's own events come from no device, and so do the touchpad's, so
//!   an untagged pointer event without a device stops it too.
//!   Hardware Esc presses reach Esc twice this way.
use std::sync::atomic::Ordering::{Relaxed, SeqCst};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN, WM_XBUTTONUP,
};

/// Two Esc presses within this many milliseconds.
pub const WINDOW_MS: u32 = 500;

/// (is Esc, pressed, time in ms from the hook)
static EVENTS: OnceLock<Mutex<Sender<(bool, bool, u32)>>> = OnceLock::new();
/// Key events the hook has seen (a count only), so the self-test can tell a missing hook from a missed pair.
pub static SEEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Keyboard and mouse events that are not EsyPilot's own: the person's, or another program's acting for them (counts
/// only, nothing else is kept). Automation stops typing or clicking when this changes under it (D-033).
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

/// Installs the hooks on their own thread; `on_stop` runs on a helper thread each time Esc is pressed twice.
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
            use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};
            // Windows silently removes a low-level hook that answers too slowly, so this thread gets the CPU first.
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            gate::HOOK_THREAD.store(GetCurrentThreadId(), SeqCst);
            gate::create_raw_window();
            gate::install();
            info!("keyboard hook installed: {}; Raw Input watch: {}", gate::INSTALLED.load(SeqCst), gate::RAW_OK.load(SeqCst));
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.hwnd.0.is_null() {
                    gate::on_thread_message(msg.message); // the hooks run on this thread's message loop
                } else {
                    DispatchMessageW(&msg); // Raw Input arrives at the hidden window
                }
            }
        })
        .ok();
}

unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let msg = wparam.0 as u32;
        let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let injected = kb.flags.0 & LLKHF_INJECTED.0 != 0;
        gate::called(0);
        if injected && kb.dwExtraInfo == gate::PROBE {
            gate::beat(0);
            // EsyPilot's heartbeat: passed on, so Raw Input proves itself with the same event. Apps see only the release
            // of a key that does not exist, which does nothing.
            return CallNextHookEx(None, code, wparam, lparam);
        }
        if injected && kb.dwExtraInfo == gate::MARK {
            gate::marked(0);
        }
        if !(injected && kb.dwExtraInfo == gate::TAG) {
            gate::note("keyboard hook", gate::KEY, Some(down), injected, 0, Some(kb.vkCode), kb.dwExtraInfo, None);
        }
        if injected && kb.dwExtraInfo == gate::TAG {
            if !gate::key(down, kb.vkCode << 16 | kb.scanCode) {
                return LRESULT(1); // EsyPilot's own key, held back: the target is no longer ready
            }
        } else {
            gate::other(gate::KEY, injected);
        }
        if down || msg == WM_KEYUP || msg == WM_SYSKEYUP {
            SEEN.fetch_add(1, Relaxed);
            // Keys from a device reach Esc twice through Raw Input when it works (D-034), so none counts twice.
            if injected || !gate::RAW_OK.load(SeqCst) {
                esc_event(kb.vkCode == VK_ESCAPE.0 as u32, down, kb.time);
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

/// One key event for Esc twice: only whether it was Esc, pressed or released, and when.
fn esc_event(esc: bool, down: bool, time: u32) {
    if let Some(tx) = EVENTS.get() {
        let _ = tx.lock().map(|t| t.send((esc, down, time)));
    }
}

unsafe extern "system" fn mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let m = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        let msg = wparam.0 as u32;
        let injected = m.flags & LLMHF_INJECTED != 0;
        gate::called(1);
        let press = matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN);
        let button = press || matches!(msg, WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP);
        let kind = if button { gate::CLICK } else if matches!(msg, WM_MOUSEWHEEL | WM_MOUSEHWHEEL) { gate::WHEEL } else { gate::MOVE };
        if injected && m.dwExtraInfo == gate::PROBE {
            gate::note_own("mouse hook", kind, injected, m.dwExtraInfo);
            gate::beat(1);
            return LRESULT(1);
        }
        if injected && m.dwExtraInfo == gate::MARK {
            gate::marked(1);
        }
        if injected && m.dwExtraInfo == gate::TAG {
            gate::note_own("mouse hook", kind, injected, m.dwExtraInfo);
            let which = match msg { WM_LBUTTONDOWN | WM_LBUTTONUP => 1, WM_RBUTTONDOWN | WM_RBUTTONUP => 2, _ => 3 };
            if button && !gate::key(press, 0xFFFF_0000 | which) {
                return LRESULT(1);
            }
        } else {
            gate::note("mouse hook", kind, button.then_some(press), injected, 0, None, m.dwExtraInfo, None);
            gate::other(kind, injected);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// The gate for EsyPilot's own keys and clicks (Milestone 2 review). While a session is open:
/// - Any keyboard or mouse event without EsyPilot's tag stops it at once, whether Windows marks it as hardware input
///   or as sent by a program (D-033). EsyPilot's own events carry `TAG`.
/// - EsyPilot's own key and button presses pass only while the target is still ready (`key`). A release passes only if
///   its press did, so no key is left held down and none is released in another window.
/// - A heartbeat proves both hooks are still called: Windows removes a hook that answers too slowly without telling
///   the program, and a removed hook would see nothing the person does. The heartbeat is a few events (a key
///   release of an unassigned key, a pointer move of one pixel and back) sent through `SendInput`, the same queue hardware input
///   enters, and swallowed by the hooks so no app sees them. They are answered only if Windows still calls both hooks.
///   The hooks are installed again at the start of every session, which also puts them first in the chain of hooks,
///   so no other program's hook can swallow the person's input before EsyPilot sees it.
pub mod gate {
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, AtomicU8, Ordering::SeqCst};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetGUIThreadInfo, GUITHREADINFO};

    /// Carried in `dwExtraInfo` by EsyPilot's own events ("ESYP") and by its heartbeat ("ESPH").
    pub const TAG: usize = 0x4553_5950;
    pub const PROBE: usize = 0x4553_5048;
    /// How often a session's heartbeat is checked, and how long both hooks get to answer it.
    pub const HEARTBEAT: Duration = Duration::from_millis(100);

    // Why a session stopped.
    pub const TARGET_LEFT: u8 = 1;
    pub const FOCUS_MOVED: u8 = 2;
    pub const PERSON_KEY: u8 = 3;
    pub const PERSON_CLICK: u8 = 4;
    /// Windows reported no window in front for a moment (it does while switching); stopping is the safe answer.
    pub const NO_FOREGROUND: u8 = 5;
    /// A hook did not answer the heartbeat: EsyPilot cannot see the person's input, so it does not go on.
    pub const WATCH_LOST: u8 = 6;
    pub const PERSON_MOVE: u8 = 7;
    pub const PERSON_WHEEL: u8 = 8;
    /// Added to a PERSON_ reason when Windows marked the event as sent by a program, not by hardware.
    pub const FROM_PROGRAM: u8 = 0x10;
    /// Added to a PERSON_ reason when only Raw Input saw the event, without a device: a touchpad or another program.
    pub const UNNAMED: u8 = 0x20;
    /// How long a stopped session waits for the mouse hook to say who acted, when Raw Input saw the event first.
    const NAMING: Duration = Duration::from_millis(20);

    // Kinds of input that is not EsyPilot's own.
    pub const KEY: usize = 0;
    pub const CLICK: usize = 1;
    pub const MOVE: usize = 2;
    pub const WHEEL: usize = 3;

    pub(super) static INSTALLED: AtomicBool = AtomicBool::new(false);
    pub(super) static HOOK_THREAD: AtomicU32 = AtomicU32::new(0);
    static HOOKS: [AtomicIsize; 2] = [AtomicIsize::new(0), AtomicIsize::new(0)];
    static GENERATION: AtomicU64 = AtomicU64::new(0);
    /// Test only: the hooks stay removed (`hooks_off_for_test`).
    static BLOCKED: AtomicBool = AtomicBool::new(false);
    const REINSTALL: u32 = 0x8000 + 1; // WM_APP + 1
    const OFF: u32 = 0x8000 + 2;
    const ON: u32 = 0x8000 + 3;
    const RAW_OFF: u32 = 0x8000 + 4;
    const RAW_ON: u32 = 0x8000 + 5;
    const MOUSE_OFF: u32 = 0x8000 + 6;
    const MOUSE_ON: u32 = 0x8000 + 7;
    /// Test only: the mouse hook alone stays removed (`mouse_hook_off_for_test`).
    static MOUSE_BLOCKED: AtomicBool = AtomicBool::new(false);

    /// Raw Input (D-034): the hidden window that receives it, whether it is registered and receiving for both the
    /// keyboard and the mouse, and the test switch that keeps it off.
    static RAW_HWND: AtomicIsize = AtomicIsize::new(0);
    pub(super) static RAW_OK: AtomicBool = AtomicBool::new(false);
    static RAW_BLOCKED: AtomicBool = AtomicBool::new(false);
    /// Events from a real device seen by Raw Input, and events with no device (programs) that were not EsyPilot's.
    static RAW: [[AtomicU64; 4]; 2] = [
        [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)],
        [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)],
    ];
    static RAW_BEATS: AtomicU64 = AtomicU64::new(0);
    /// The window in front when the gate stopped.
    static STOP_FRONT: AtomicIsize = AtomicIsize::new(0);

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
    /// Characters the sender has delivered in this session, and how many it had when the gate stopped.
    static TYPED: AtomicU64 = AtomicU64::new(0);
    static TYPED_AT_STOP: AtomicU64 = AtomicU64::new(0);
    /// When the gate first stopped, and when the sender first saw it (microseconds).
    static STOP_AT: AtomicU64 = AtomicU64::new(0);
    static SEEN_AT: AtomicU64 = AtomicU64::new(0);
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    /// Events that were not EsyPilot's, by kind: [hardware, sent by a program]. Counts only.
    static OTHER: [[AtomicU64; 4]; 2] = [
        [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)],
        [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)],
    ];
    /// Heartbeats answered and the last time each hook was called at all: [keyboard, mouse].
    static BEATS: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
    static LAST_CALL: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
    static ONE: Mutex<()> = Mutex::new(());
    /// Heartbeat events Windows accepted (diagnostic).
    static SENT: AtomicU64 = AtomicU64::new(0);

    pub fn now_us() -> u64 {
        EPOCH.get_or_init(Instant::now).elapsed().as_micros() as u64 + 1
    }

    fn stop(why: u8) {
        if STOP.compare_exchange(0, why, SeqCst, SeqCst).is_ok() {
            STOP_AT.store(now_us(), SeqCst);
            STOP_FRONT.store(unsafe { GetForegroundWindow() }.0 as isize, SeqCst);
            TYPED_AT_STOP.store(TYPED.load(SeqCst), SeqCst);
        }
    }

    pub(super) fn called(hook: usize) {
        LAST_CALL[hook].store(now_us(), SeqCst);
    }

    pub(super) fn beat(hook: usize) {
        BEATS[hook].fetch_add(1, SeqCst);
    }

    /// An event that is not EsyPilot's own: the person, or another program acting for them. Stops a session at once.
    pub(super) fn other(kind: usize, injected: bool) {
        OTHER[injected as usize][kind].fetch_add(1, SeqCst);
        super::PERSON.fetch_add(1, SeqCst);
        if ACTIVE.load(SeqCst) && !OBSERVE.load(SeqCst) {
            let why = [PERSON_KEY, PERSON_CLICK, PERSON_MOVE, PERSON_WHEEL][kind];
            let named = if injected { why | FROM_PROGRAM } else { why };
            stop(named);
            // Raw Input can report the same event first; the hook knows more about it, so its words replace those.
            let _ = STOP.compare_exchange(why | UNNAMED, named, SeqCst, SeqCst);
        }
    }

    /// What a Raw Input event is. `device`: Windows named the device it came from (EsyPilot's own `SendInput` events and
    /// other programs' have none). `extra`: the event's extra information, EsyPilot's tag or heartbeat on its own.
    /// Touchpads have no device either, so an untagged pointer event may be the person's: `Unnamed` stops a session too.
    #[derive(Debug, PartialEq, Eq)]
    pub enum Raw {
        Beat,
        Own,
        Program,
        Unnamed,
        Person,
    }
    pub fn classify_raw(device: bool, extra: u32, kind: usize) -> Raw {
        match (device, extra as usize) {
            (true, _) => Raw::Person, // a real keyboard, mouse or touchpad, whatever its extra information says
            (false, PROBE) => Raw::Beat,
            (false, TAG) => Raw::Own,
            (false, _) if kind != KEY => Raw::Unnamed,
            (false, _) => Raw::Program,
        }
    }

    /// The kind of a Raw Input mouse event from its button flags: any button, then the wheel, else a move.
    pub fn raw_mouse_kind(button_flags: u16) -> usize {
        if button_flags & 0x03FF != 0 { CLICK } else if button_flags & 0x0C00 != 0 { WHEEL } else { MOVE }
    }

    /// On the hook thread: the hidden window Raw Input is delivered to. It is never shown.
    pub(super) fn create_raw_window() {
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, RegisterClassW, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP};
        let class = windows::core::w!("EsyPilotInputWatch");
        let module = unsafe { windows::Win32::System::LibraryLoader::GetModuleHandleW(None) }.unwrap_or_default();
        let wc = WNDCLASSW { lpfnWndProc: Some(raw_proc), hInstance: module.into(), lpszClassName: class, ..Default::default() };
        unsafe { RegisterClassW(&wc) };
        let h = unsafe { CreateWindowExW(WS_EX_TOOLWINDOW, class, class, WS_POPUP, 0, 0, 0, 0, None, None, Some(module.into()), None) };
        match h {
            Ok(h) => RAW_HWND.store(h.0 as isize, SeqCst),
            Err(e) => warn!("keyhook: the Raw Input window could not be created: {e}; automation will not type or click"),
        }
    }

    unsafe extern "system" fn raw_proc(h: HWND, msg: u32, wp: windows::Win32::Foundation::WPARAM, lp: windows::Win32::Foundation::LPARAM) -> windows::Win32::Foundation::LRESULT {
        use windows::Win32::UI::WindowsAndMessaging::{DefWindowProcW, WM_INPUT};
        if msg == WM_INPUT {
            raw_input(windows::Win32::UI::Input::HRAWINPUT(lp.0 as _));
        }
        unsafe { DefWindowProcW(h, msg, wp, lp) } // Windows frees the input's data here
    }

    fn raw_input(h: windows::Win32::UI::Input::HRAWINPUT) {
        use windows::Win32::UI::Input::*;
        let mut ri = RAWINPUT::default();
        let mut size = std::mem::size_of::<RAWINPUT>() as u32;
        let got = unsafe { GetRawInputData(h, RID_INPUT, Some(&mut ri as *mut _ as *mut _), &mut size, std::mem::size_of::<RAWINPUTHEADER>() as u32) };
        if got == u32::MAX || got == 0 {
            return;
        }
        let device = !ri.header.hDevice.0.is_null();
        let (kind, extra, key, button_down, delta) = match RID_DEVICE_INFO_TYPE(ri.header.dwType) {
            RIM_TYPEKEYBOARD => {
                let k = unsafe { ri.data.keyboard };
                (KEY, k.ExtraInformation, Some((k.VKey, k.Flags & 1 == 0)), None, None) // flag 1: RI_KEY_BREAK, a release
            }
            RIM_TYPEMOUSE => {
                let m = unsafe { ri.data.mouse };
                let flags = unsafe { m.Anonymous.Anonymous.usButtonFlags };
                // Even bits are presses (left, right, middle, 4th, 5th), odd bits releases.
                (raw_mouse_kind(flags), m.ulExtraInformation, None, (flags & 0x03FF != 0).then_some(flags & 0x0155 != 0), Some((m.lLastX, m.lLastY)))
            }
            _ => return,
        };
        if extra as usize == MARK {
            marked(2 + (kind != KEY) as usize);
        }
        let raw = classify_raw(device, extra, kind);
        if matches!(raw, Raw::Program | Raw::Unnamed | Raw::Person) || TRACE_ALL.load(SeqCst) {
            let by = if device { "Raw Input, with a device" } else { "Raw Input, no device" };
            note(by, kind, key.map(|k| k.1).or(button_down), false, ri.header.hDevice.0 as isize, key.map(|k| k.0 as u32), extra as usize, delta.filter(|_| kind == MOVE));
        }
        match raw {
            Raw::Beat => {
                RAW_BEATS.fetch_add(1, SeqCst);
            }
            Raw::Own => {}
            Raw::Program => {
                RAW[1][kind].fetch_add(1, SeqCst); // a key: the keyboard hook stops for it; counted here as evidence only
            }
            Raw::Unnamed => {
                RAW[1][kind].fetch_add(1, SeqCst);
                super::PERSON.fetch_add(1, SeqCst);
                if ACTIVE.load(SeqCst) && !OBSERVE.load(SeqCst) {
                    stop([PERSON_KEY, PERSON_CLICK, PERSON_MOVE, PERSON_WHEEL][kind] | UNNAMED);
                }
            }
            Raw::Person => {
                RAW[0][kind].fetch_add(1, SeqCst);
                super::PERSON.fetch_add(1, SeqCst);
                if ACTIVE.load(SeqCst) && !OBSERVE.load(SeqCst) {
                    stop([PERSON_KEY, PERSON_CLICK, PERSON_MOVE, PERSON_WHEEL][kind]);
                }
                if let Some((vk, down)) = key {
                    let time = unsafe { windows::Win32::UI::WindowsAndMessaging::GetMessageTime() } as u32;
                    super::esc_event(vk == windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE.0, down, time);
                }
            }
        }
    }

    /// On the hook thread: registers the hidden window for Raw Input from every keyboard and mouse, in the background
    /// too, and confirms Windows now delivers both to it. Only one window per process can receive each, so this also
    /// takes it back from any other part of EsyPilot that registered later.
    fn register_raw() -> bool {
        use windows::Win32::UI::Input::*;
        let hwnd = HWND(RAW_HWND.load(SeqCst) as _);
        if hwnd.0.is_null() {
            return false;
        }
        let blocked = RAW_BLOCKED.load(SeqCst);
        let dev = |usage: u16| RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage: usage,
            dwFlags: if blocked { RIDEV_REMOVE } else { RIDEV_INPUTSINK },
            hwndTarget: if blocked { HWND::default() } else { hwnd },
        };
        let size = std::mem::size_of::<RAWINPUTDEVICE>() as u32;
        let before = registered_to(hwnd);
        if let Err(e) = unsafe { RegisterRawInputDevices(&[dev(6), dev(2)], size) } {
            if !blocked {
                warn!("keyhook: Raw Input could not be registered: {e}");
            }
        }
        let after = registered_to(hwnd);
        if !blocked && before != (true, true) && after == (true, true) && GENERATION.load(SeqCst) > 0 {
            info!("keyhook: Raw Input was registered elsewhere (keyboard {}, mouse {}) and has been taken back", !before.0, !before.1);
        }
        !blocked && after == (true, true)
    }

    /// Whether Windows delivers keyboard and mouse Raw Input to `hwnd`, in the background too.
    fn registered_to(hwnd: HWND) -> (bool, bool) {
        use windows::Win32::UI::Input::*;
        let mut list = [RAWINPUTDEVICE::default(); 16];
        let mut n = list.len() as u32;
        let got = unsafe { GetRegisteredRawInputDevices(Some(list.as_mut_ptr()), &mut n, std::mem::size_of::<RAWINPUTDEVICE>() as u32) };
        if got == u32::MAX {
            return (false, false);
        }
        let has = |usage: u16| list[..got as usize].iter().any(|d| d.usUsagePage == 1 && d.usUsage == usage && d.hwndTarget == hwnd && d.dwFlags.0 & RIDEV_INPUTSINK.0 != 0);
        (has(6), has(2))
    }

    /// On the hook thread: removes both hooks and installs them again (unless a test has turned them off).
    pub(super) fn install() {
        use windows::Win32::UI::WindowsAndMessaging::{SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, WH_KEYBOARD_LL, WH_MOUSE_LL};
        INSTALLED.store(false, SeqCst);
        for h in &HOOKS {
            let old = h.swap(0, SeqCst);
            if old != 0 {
                let _ = unsafe { UnhookWindowsHookEx(HHOOK(old as _)) };
            }
        }
        if !BLOCKED.load(SeqCst) {
            let module = unsafe { windows::Win32::System::LibraryLoader::GetModuleHandleW(None) }.ok();
            let kb = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(super::hook), module.map(|m| m.into()), 0) };
            let mouse_blocked = MOUSE_BLOCKED.load(SeqCst);
            let ms = (!mouse_blocked).then(|| unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(super::mouse), module.map(|m| m.into()), 0) }).and_then(|r| r.ok());
            if kb.is_err() {
                warn!("keyhook: the keyboard hook could not be installed; Esc twice will not stop tasks and automation will not type or click");
            }
            if ms.is_none() && !mouse_blocked {
                warn!("keyhook: the mouse hook could not be installed; automation will not type or click");
            }
            HOOKS[0].store(kb.as_ref().map(|h| h.0 as isize).unwrap_or(0), SeqCst);
            HOOKS[1].store(ms.as_ref().map(|h| h.0 as isize).unwrap_or(0), SeqCst);
            INSTALLED.store(kb.is_ok() && ms.is_some(), SeqCst);
        }
        RAW_OK.store(register_raw(), SeqCst);
        GENERATION.fetch_add(1, SeqCst);
    }

    pub(super) fn on_thread_message(m: u32) {
        match m {
            REINSTALL => install(),
            OFF => {
                BLOCKED.store(true, SeqCst);
                install();
            }
            ON => {
                BLOCKED.store(false, SeqCst);
                install();
            }
            RAW_OFF => {
                RAW_BLOCKED.store(true, SeqCst);
                install();
            }
            RAW_ON => {
                RAW_BLOCKED.store(false, SeqCst);
                install();
            }
            MOUSE_OFF => {
                // As Windows removes a hook that answers too slowly: only the mouse hook goes, and EsyPilot is not told.
                MOUSE_BLOCKED.store(true, SeqCst);
                let old = HOOKS[1].swap(0, SeqCst);
                if old != 0 {
                    let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::UnhookWindowsHookEx(windows::Win32::UI::WindowsAndMessaging::HHOOK(old as _)) };
                }
                GENERATION.fetch_add(1, SeqCst);
            }
            MOUSE_ON => {
                MOUSE_BLOCKED.store(false, SeqCst);
                install();
            }
            _ => {}
        }
    }

    /// Asks the hook thread to act on `m` and waits until it has.
    fn ask_hook_thread(m: u32) -> bool {
        use windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW;
        let g = GENERATION.load(SeqCst);
        let t = HOOK_THREAD.load(SeqCst);
        if t == 0 || unsafe { PostThreadMessageW(t, m, Default::default(), Default::default()) }.is_err() {
            return false;
        }
        let end = Instant::now() + Duration::from_millis(1000);
        while Instant::now() < end {
            if GENERATION.load(SeqCst) != g {
                return true;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        false
    }

    /// Test only: removes the hooks for real and keeps them removed (`off`), or installs them again.
    pub fn hooks_off_for_test(off: bool) -> bool {
        ask_hook_thread(if off { OFF } else { ON })
    }

    /// Test only: unregisters Raw Input for real and keeps it off (`off`), or registers it again.
    pub fn raw_off_for_test(off: bool) -> bool {
        ask_hook_thread(if off { RAW_OFF } else { RAW_ON })
    }

    /// Test only: removes the mouse hook alone, without telling the rest of EsyPilot, as Windows does with a hook that
    /// answers too slowly; while `off`, sessions cannot install it again. `false` installs both hooks again.
    pub fn mouse_hook_off_for_test(off: bool) -> bool {
        ask_hook_thread(if off { MOUSE_OFF } else { MOUSE_ON })
    }

    /// Sends a pointer move of one pixel and back carrying `extra` (EsyPilot's tag, its heartbeat value, a mark, or 0 as
    /// another program would). The mouse checks use it.
    pub fn send_mouse(extra: usize) -> bool {
        send_events(false, true, extra)
    }

    /// Sends one heartbeat pair; true if Windows took both events.
    fn send_beat() -> bool {
        send_events(true, true, PROBE)
    }

    /// The heartbeat's events, all or part (`key`: the key release, `mouse`: the pointer move and back), carrying `extra`.
    /// True if Windows took them all.
    fn send_events(key: bool, mouse: bool, extra: usize) -> bool {
        use windows::Win32::UI::Input::KeyboardAndMouse::*;
        let k = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_NONAME, dwFlags: KEYEVENTF_KEYUP, dwExtraInfo: extra, ..Default::default() } } };
        // Windows drops mouse events that change nothing (a move or a wheel turn of zero) before the hooks, so the mouse
        // beat is a move of one pixel and its reverse, both swallowed by the hook: the pointer never moves. Were the
        // hook gone, it would move one pixel and straight back.
        let mv = |dx: i32| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dwFlags: MOUSEEVENTF_MOVE, dwExtraInfo: extra, ..Default::default() } } };
        let mut events = Vec::new();
        if key {
            events.push(k);
        }
        if mouse {
            events.extend([mv(1), mv(-1)]);
        }
        let n = unsafe { SendInput(&events, std::mem::size_of::<INPUT>() as i32) };
        if extra == PROBE {
            SENT.fetch_add(n as u64, SeqCst);
        }
        n as usize == events.len()
    }

    // ---- Diagnostic only (owner's request, 21 December 2026): what the input diagnostic records. Nothing here decides
    // whether automation stops or goes on.

    /// Carried by the hook-order check's own events ("ESSW").
    pub const MARK: usize = 0x4553_5357;
    /// Marked events seen by: keyboard hook, mouse hook, Raw Input key, Raw Input mouse.
    static MARKED: [AtomicU64; 4] = [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];

    pub(super) fn marked(i: usize) {
        MARKED[i].fetch_add(1, SeqCst);
    }

    pub fn marked_counts() -> [u64; 4] {
        [0, 1, 2, 3].map(|i| MARKED[i].load(SeqCst))
    }

    /// Installs the hooks again, as every session does; true if both are in.
    pub fn reinstall() -> bool {
        ask_hook_thread(REINSTALL) && INSTALLED.load(SeqCst)
    }

    /// Which watchers answer one heartbeat within `within`: keyboard hook, mouse hook, Raw Input.
    pub fn who_answers(within: Duration) -> [bool; 3] {
        let before = beat_counts();
        if send_beat() {
            std::thread::sleep(within);
        }
        let now = beat_counts();
        [0, 1, 2].map(|i| now[i] > before[i])
    }

    /// Sends the heartbeat's events, all or part, outside a session (the diagnostic's watching stages).
    pub fn send_probe(key: bool, mouse: bool) -> bool {
        send_events(key, mouse, PROBE)
    }

    /// Sends a key release of an unassigned key and a pointer move of one pixel and back, marked for the hook-order check.
    pub fn send_marked() -> bool {
        send_events(true, true, MARK)
    }

    /// One event in the diagnostic's timeline.
    #[derive(Debug, Clone, serde::Serialize)]
    pub struct Ev {
        /// Milliseconds on the performance counter, the clock the test window's own witness uses too.
        pub ms: f64,
        /// Which watcher or witness saw it.
        pub by: &'static str,
        pub kind: &'static str,
        /// Keys and buttons: pressed (true) or released.
        pub down: Option<bool>,
        /// Hooks: Windows marked it as sent by a program.
        pub injected: bool,
        /// Raw Input: the device's handle, 0 for none.
        pub device: isize,
        /// Keys: Shift, Enter, Esc, Ctrl, Alt, Win or other. Never which character.
        pub key: &'static str,
        /// Hooks: the event's extra information (`dwExtraInfo`); Raw Input: its `ExtraInformation`. EsyPilot's own
        /// events carry its tag or heartbeat value here.
        pub extra: usize,
        /// Raw Input pointer moves: the movement Windows reports (`lLastX`, `lLastY`).
        pub delta: Option<(i32, i32)>,
    }

    static TRACING: AtomicBool = AtomicBool::new(false);
    /// The timeline also keeps EsyPilot's own tagged events and heartbeats (`mouse_own_events_distinguishable` only).
    static TRACE_ALL: AtomicBool = AtomicBool::new(false);
    static TRACE: Mutex<Vec<Ev>> = Mutex::new(Vec::new());
    const TRACE_MAX: usize = 20_000;

    pub fn qpc_ms() -> f64 {
        use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
        let (mut c, mut f) = (0i64, 0i64);
        unsafe {
            let _ = QueryPerformanceCounter(&mut c);
            let _ = QueryPerformanceFrequency(&mut f);
        }
        c as f64 * 1000.0 / f.max(1) as f64
    }

    /// The only key names the diagnostic keeps.
    pub fn key_name(vk: u32) -> &'static str {
        match vk {
            0x10 | 0xA0 | 0xA1 => "Shift",
            0x0D => "Enter",
            0x1B => "Esc",
            0x11 | 0xA2 | 0xA3 => "Ctrl",
            0x12 | 0xA4 | 0xA5 => "Alt",
            0x5B | 0x5C => "Win",
            _ => "other",
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn note(by: &'static str, kind: usize, down: Option<bool>, injected: bool, device: isize, vk: Option<u32>, extra: usize, delta: Option<(i32, i32)>) {
        if !TRACING.load(SeqCst) {
            return;
        }
        let ev = Ev { ms: qpc_ms(), by, kind: ["key", "click", "move", "wheel"][kind], down, injected, device, key: vk.map(key_name).unwrap_or(""), extra, delta };
        let mut t = TRACE.lock().unwrap_or_else(|e| e.into_inner());
        if t.len() < TRACE_MAX {
            t.push(ev);
        }
    }

    /// Notes one of EsyPilot's own tagged events or heartbeats, only when the timeline keeps them (`trace_start_all`).
    pub(super) fn note_own(by: &'static str, kind: usize, injected: bool, extra: usize) {
        if TRACE_ALL.load(SeqCst) {
            note(by, kind, None, injected, 0, None, extra, None);
        }
    }

    /// Starts the timeline afresh.
    pub fn trace_start() {
        TRACE.lock().unwrap_or_else(|e| e.into_inner()).clear();
        TRACE_ALL.store(false, SeqCst);
        TRACING.store(true, SeqCst);
    }

    /// Starts the timeline afresh, keeping EsyPilot's own tagged events and heartbeats too.
    pub fn trace_start_all() {
        trace_start();
        TRACE_ALL.store(true, SeqCst);
    }

    /// Stops the timeline and hands it over.
    pub fn trace_stop() -> Vec<Ev> {
        TRACING.store(false, SeqCst);
        TRACE_ALL.store(false, SeqCst);
        std::mem::take(&mut *TRACE.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// A keyboard, mouse or other input device Windows reports, with its device path (no personal data).
    #[derive(Debug, Clone, serde::Serialize)]
    pub struct Device {
        pub handle: isize,
        pub kind: &'static str,
        pub name: String,
    }

    pub fn devices() -> Vec<Device> {
        use windows::Win32::UI::Input::*;
        let size = std::mem::size_of::<RAWINPUTDEVICELIST>() as u32;
        let mut n = 0u32;
        unsafe { GetRawInputDeviceList(None, &mut n, size) };
        let mut list = vec![RAWINPUTDEVICELIST::default(); n as usize + 4];
        n = list.len() as u32;
        let got = unsafe { GetRawInputDeviceList(Some(list.as_mut_ptr()), &mut n, size) };
        if got == u32::MAX {
            return Vec::new();
        }
        list[..got as usize].iter().map(|d| {
            let mut buf = [0u16; 512];
            let mut len = buf.len() as u32;
            let r = unsafe { GetRawInputDeviceInfoW(Some(d.hDevice), RIDI_DEVICENAME, Some(buf.as_mut_ptr() as *mut _), &mut len) };
            let name = if r == u32::MAX { String::new() } else { String::from_utf16_lossy(&buf[..(r as usize).min(buf.len())]).trim_end_matches('\0').to_string() };
            let kind = match d.dwType { RIM_TYPEKEYBOARD => "keyboard", RIM_TYPEMOUSE => "mouse", _ => "other input device" };
            Device { handle: d.hDevice.0 as isize, kind, name }
        }).collect()
    }

    /// Whether Windows delivers keyboard and mouse Raw Input to EsyPilot's hidden window right now.
    pub fn raw_registered() -> (bool, bool) {
        registered_to(HWND(RAW_HWND.load(SeqCst) as _))
    }

    fn beat_counts() -> [u64; 3] {
        [BEATS[0].load(SeqCst), BEATS[1].load(SeqCst), RAW_BEATS.load(SeqCst)]
    }

    /// True once every watcher has answered since `before`: the keyboard hook, the mouse hook and Raw Input.
    fn answered(before: [u64; 3]) -> bool {
        let now = beat_counts();
        (0..3).all(|i| now[i] > before[i])
    }

    /// Sends a heartbeat and waits up to `within` for both hooks and Raw Input to answer it.
    pub fn heartbeat(within: Duration) -> bool {
        let before = beat_counts();
        if !send_beat() {
            return false;
        }
        let end = Instant::now() + within;
        loop {
            if answered(before) {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            std::thread::sleep(Duration::from_micros(500));
        }
    }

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

    /// One typing or clicking operation. Only one at a time; closing it (drop) makes the gate hold back everything.
    pub struct Session {
        _one: std::sync::MutexGuard<'static, ()>,
        next_beat: std::cell::Cell<Instant>,
        beat_sent: std::cell::Cell<[u64; 3]>,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
    pub struct Counts {
        /// EsyPilot's presses (or characters) that reached the target.
        pub passed: u64,
        /// Its presses held back by the gate, or characters not sent.
        pub held: u64,
        /// Diagnostic sessions only: presses that reached another window.
        pub elsewhere: u64,
    }

    /// What the hooks saw, for the log and the tests (counts only, never which keys).
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
    pub struct Seen {
        /// Not EsyPilot's, marked by Windows as hardware input: keys (down and up), button presses and releases,
        /// pointer moves, wheel turns.
        pub hardware: [u64; 4],
        /// Not EsyPilot's, marked as sent by a program.
        pub program: [u64; 4],
        /// Raw Input from a real device (D-034), by the same kinds.
        pub raw_device: [u64; 4],
        /// Raw Input with no device that was not EsyPilot's (other programs).
        pub raw_program: [u64; 4],
        /// Heartbeat events answered: keyboard hook, mouse hook (two mouse events a beat), Raw Input.
        pub beats: [u64; 3],
    }

    impl Seen {
        pub fn since(&self, before: &Seen) -> Seen {
            let d = |a: [u64; 4], b: [u64; 4]| [0, 1, 2, 3].map(|i| a[i] - b[i]);
            Seen {
                hardware: d(self.hardware, before.hardware),
                program: d(self.program, before.program),
                raw_device: d(self.raw_device, before.raw_device),
                raw_program: d(self.raw_program, before.raw_program),
                beats: [0, 1, 2].map(|i| self.beats[i] - before.beats[i]),
            }
        }
        pub fn describe(&self) -> String {
            let k = |a: [u64; 4]| format!("{} key events, {} button events, {} pointer moves, {} wheel turns", a[0], a[1], a[2], a[3]);
            format!(
                "hooks, hardware input: {}; hooks, input from programs: {}; Raw Input from devices: {}; Raw Input from programs: {}; heartbeats answered: keyboard hook {}, mouse hook {}, Raw Input {}",
                k(self.hardware), k(self.program), k(self.raw_device), k(self.raw_program), self.beats[0], self.beats[1], self.beats[2]
            )
        }
    }

    pub fn seen() -> Seen {
        let r = |a: &[AtomicU64; 4]| [0, 1, 2, 3].map(|i| a[i].load(SeqCst));
        Seen { hardware: r(&OTHER[0]), program: r(&OTHER[1]), raw_device: r(&RAW[0]), raw_program: r(&RAW[1]), beats: beat_counts() }
    }

    /// Whether the Raw Input watch is registered and delivered to EsyPilot's hidden window.
    pub fn raw_ready() -> bool {
        RAW_OK.load(SeqCst)
    }

    /// Characters the open session has delivered so far.
    pub fn typed_so_far() -> u64 {
        TYPED.load(SeqCst)
    }

    /// Milliseconds since each hook was last called by Windows for anything: [keyboard, mouse].
    pub fn since_last_call_ms() -> [u64; 2] {
        let now = now_us();
        [0, 1].map(|i| now.saturating_sub(LAST_CALL[i].load(SeqCst)) / 1000)
    }

    /// Opens a session for `target` (a top-level window). With `focus`, the control with the keyboard focus in that
    /// window must also stay the same. The hooks are installed again and must answer a heartbeat first; if they do
    /// not, EsyPilot must not type or click at all.
    pub fn begin(target: HWND, thread: u32, focus: bool, observe: bool) -> Result<Session, &'static str> {
        let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        if !ask_hook_thread(REINSTALL) || !INSTALLED.load(SeqCst) {
            return Err("EsyPilot could not install its keyboard and mouse watch");
        }
        if !RAW_OK.load(SeqCst) {
            return Err("EsyPilot could not start its Raw Input watch on keyboard and mouse input");
        }
        if !heartbeat(HEARTBEAT) {
            let b = seen().beats;
            warn!("heartbeat not answered: keyboard hook {}, mouse hook {}, Raw Input {} beats so far, sent {}", b[0], b[1], b[2], SENT.load(SeqCst));
            return Err("EsyPilot could not confirm that it sees keyboard and mouse input");
        }
        TARGET.store(target.0 as isize, SeqCst);
        THREAD.store(thread, SeqCst);
        FOCUS.store(if focus { focus_of(thread) } else { 0 }, SeqCst);
        STOP_FRONT.store(0, SeqCst);
        for c in [&PASSED, &HELD, &ELSEWHERE, &TYPED, &TYPED_AT_STOP, &STOP_AT, &SEEN_AT] {
            c.store(0, SeqCst);
        }
        STOP.store(0, SeqCst);
        OBSERVE.store(observe, SeqCst);
        ACTIVE.store(true, SeqCst);
        // The first beat of the session goes out now; the first check, `HEARTBEAT` later, needs its answer.
        let beats = beat_counts();
        if !send_beat() {
            ACTIVE.store(false, SeqCst);
            return Err("EsyPilot could not confirm that it sees keyboard and mouse input");
        }
        Ok(Session { _one: one, next_beat: std::cell::Cell::new(Instant::now() + HEARTBEAT), beat_sent: std::cell::Cell::new(beats) })
    }

    impl Session {
        /// Why the gate stopped this session, 0 if it has not. Also runs the heartbeat: every `HEARTBEAT`, the beat sent
        /// at the last check must have been answered by both hooks and by Raw Input, or the session stops with `WATCH_LOST`.
        pub fn stopped(&self) -> u8 {
            if STOP.load(SeqCst) == 0 && Instant::now() >= self.next_beat.get() {
                if !answered(self.beat_sent.get()) {
                    stop(WATCH_LOST);
                } else {
                    self.beat_sent.set(beat_counts());
                    if !send_beat() {
                        stop(WATCH_LOST);
                    }
                    self.next_beat.set(Instant::now() + HEARTBEAT);
                }
            }
            if STOP.load(SeqCst) == 0 {
                return 0;
            }
            let _ = SEEN_AT.compare_exchange(0, now_us(), SeqCst, SeqCst);
            // Nothing is sent meanwhile: the caller, who sends, is waiting here.
            let end = Instant::now() + NAMING;
            while STOP.load(SeqCst) & UNNAMED != 0 && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(1));
            }
            STOP.load(SeqCst)
        }
        /// The sender reports each character it has delivered, so a stop knows how many came after it.
        pub fn typed(&self, n: u64) {
            TYPED.store(n, SeqCst);
        }
        /// The window that was in front when the gate stopped (0 if it has not).
        pub fn stop_front(&self) -> isize {
            STOP_FRONT.load(SeqCst)
        }
        /// When the gate stopped, on the `now_us` clock (0 if it has not).
        pub fn stop_at_us(&self) -> u64 {
            STOP_AT.load(SeqCst)
        }
        /// Characters delivered after the gate stopped (the one already on its way, at most).
        pub fn typed_after_stop(&self) -> u64 {
            if STOP.load(SeqCst) == 0 { 0 } else { TYPED.load(SeqCst).saturating_sub(TYPED_AT_STOP.load(SeqCst)) }
        }
        /// Waits `d`, or less if the gate stops meanwhile.
        pub fn pause(&self, d: Duration) {
            let end = Instant::now() + d;
            while Instant::now() < end && self.stopped() == 0 {
                std::thread::sleep(Duration::from_millis(1));
            }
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
        pub fn settle(&self, presses: u64, within: Duration) -> bool {
            let end = Instant::now() + within;
            loop {
                let c = self.counts();
                if c.passed + c.held >= presses {
                    return true;
                }
                if Instant::now() >= end {
                    return false;
                }
                std::thread::sleep(Duration::from_micros(200));
            }
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            ACTIVE.store(false, SeqCst);
            OBSERVE.store(false, SeqCst);
        }
    }

    /// The words for a stop by input that was not EsyPilot's.
    pub fn person_words(why: u8) -> Option<&'static str> {
        Some(match why {
            PERSON_KEY => "you pressed or released a key",
            PERSON_CLICK => "you pressed or released a mouse button",
            PERSON_MOVE => "you moved the mouse",
            PERSON_WHEEL => "you turned the mouse wheel",
            w if w == PERSON_KEY | FROM_PROGRAM => "another program sent a key",
            w if w == PERSON_CLICK | FROM_PROGRAM => "another program sent a mouse click",
            w if w == PERSON_MOVE | FROM_PROGRAM => "another program moved the mouse",
            w if w == PERSON_WHEEL | FROM_PROGRAM => "another program turned the mouse wheel",
            w if w == PERSON_CLICK | UNNAMED => "a mouse button was pressed or released",
            w if w == PERSON_MOVE | UNNAMED => "the mouse moved",
            w if w == PERSON_WHEEL | UNNAMED => "the mouse wheel turned",
            _ => return None,
        })
    }
}

/// `esypilot.exe --swallow-marked <seconds> <ready file>`: the hook-order check's helper, standing in for another
/// program. Its own low-level hooks, installed after EsyPilot's and so called first, swallow only events marked
/// `gate::MARK`. It writes the ready file once both hooks are in, and ends by itself after `seconds` (at most 30).
pub fn swallow_marked(args: &[String]) -> i32 {
    use windows::Win32::UI::WindowsAndMessaging::{SetTimer, SetWindowsHookExW, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_TIMER};
    unsafe extern "system" fn kb(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 && unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) }.dwExtraInfo == gate::MARK {
            return LRESULT(1);
        }
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }
    unsafe extern "system" fn ms(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 && unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) }.dwExtraInfo == gate::MARK {
            return LRESULT(1);
        }
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }
    let (Some(secs), Some(ready)) = (args.first().and_then(|a| a.parse::<u32>().ok()), args.get(1)) else { return 1 };
    unsafe {
        let module = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).ok().map(|m| m.into());
        if SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb), module, 0).is_err() || SetWindowsHookExW(WH_MOUSE_LL, Some(ms), module, 0).is_err() {
            return 3;
        }
        if std::fs::write(ready, "ready").is_err() {
            return 2;
        }
        SetTimer(None, 0, secs.min(30) * 1000, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() && msg.message != WM_TIMER {
            DispatchMessageW(&msg);
        }
    }
    0 // the hooks go with the process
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
        gate::other(gate::KEY, false); // the person typing with no session open changes nothing
        assert!(!gate::key(true, 66 << 16));
    }

    #[test]
    fn raw_input_from_a_device_is_always_the_person() {
        use gate::{classify_raw, raw_mouse_kind, Raw};
        for kind in [gate::KEY, gate::CLICK, gate::MOVE, gate::WHEEL] {
            assert_eq!(classify_raw(true, 0, kind), Raw::Person);
            assert_eq!(classify_raw(true, gate::TAG as u32, kind), Raw::Person, "a device cannot pass for EsyPilot");
            assert_eq!(classify_raw(true, gate::PROBE as u32, kind), Raw::Person, "nor for its heartbeat");
            assert_eq!(classify_raw(true, 0xFF51_5700, kind), Raw::Person, "pen and touch signature");
            assert_eq!(classify_raw(false, gate::PROBE as u32, kind), Raw::Beat);
            assert_eq!(classify_raw(false, gate::TAG as u32, kind), Raw::Own);
        }
        assert_eq!(classify_raw(false, 0, gate::KEY), Raw::Program);
        for kind in [gate::CLICK, gate::MOVE, gate::WHEEL] {
            assert_eq!(classify_raw(false, 0, kind), Raw::Unnamed, "a touchpad's events have no device");
        }
        for why in [gate::PERSON_CLICK, gate::PERSON_MOVE, gate::PERSON_WHEEL] {
            assert!(gate::person_words(why | gate::UNNAMED).is_some(), "a stop without words would not reach the caller");
        }
        assert_eq!(raw_mouse_kind(0x0001), gate::CLICK, "left button down");
        assert_eq!(raw_mouse_kind(0x0200), gate::CLICK, "fifth button up");
        assert_eq!(raw_mouse_kind(0x0400), gate::WHEEL);
        assert_eq!(raw_mouse_kind(0x0800), gate::WHEEL, "horizontal wheel");
        assert_eq!(raw_mouse_kind(0x0401), gate::CLICK, "a button wins over the wheel");
        assert_eq!(raw_mouse_kind(0), gate::MOVE);
    }

    #[test]
    fn diagnostic_keeps_only_key_names() {
        assert_eq!(gate::key_name(0x10), "Shift");
        assert_eq!(gate::key_name(0xA1), "Shift");
        assert_eq!(gate::key_name(0x0D), "Enter");
        assert_eq!(gate::key_name(0x41), "other", "letters are never named");
        assert_eq!(gate::key_name(0x35), "other", "nor digits");
    }

    #[test]
    fn hook_clock_wrapping_is_handled() {
        let mut e = EscTwice::default();
        e.key(true, true, u32::MAX - 100);
        e.key(true, false, u32::MAX - 50);
        assert!(e.key(true, true, 100));
    }
}
