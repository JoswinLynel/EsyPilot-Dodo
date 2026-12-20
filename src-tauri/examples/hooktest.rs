// Diagnostic for the keyboard hook (see docs/milestones/m1-report.md, "Esc twice"). Installs a WH_KEYBOARD_LL hook as
// EsyPilot does, opens a small window of its own, brings it to the front and sends F24 and Esc tagged with a marker;
// the hook swallows its own tagged keys, so nothing reaches any app. `listen <seconds>` only counts key events.
use std::sync::atomic::{AtomicU64, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static SEEN: AtomicU64 = AtomicU64::new(0);
static ESC: AtomicU64 = AtomicU64::new(0);
const TAG: usize = 0x45_5350;

unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 {
        SEEN.fetch_add(1, Ordering::SeqCst);
        let kb = &*(l.0 as *const KBDLLHOOKSTRUCT);
        if kb.dwExtraInfo == TAG {
            if kb.vkCode == VK_ESCAPE.0 as u32 {
                ESC.fetch_add(1, Ordering::SeqCst);
            }
            return LRESULT(1); // our own tagged keys never reach any app
        }
    }
    CallNextHookEx(None, code, w, l)
}

fn main() {
    std::thread::spawn(|| unsafe {
        let m = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).ok();
        println!("hook installed: {}", SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), m.map(|m| m.into()), 0).is_ok());
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
    });
    std::thread::sleep(std::time::Duration::from_millis(300));
    if let Some(secs) = std::env::args().skip_while(|a| a != "listen").nth(1).and_then(|n| n.parse::<u64>().ok()) {
        std::thread::sleep(std::time::Duration::from_secs(secs));
        println!("listened {secs} s: saw {} key events", SEEN.load(Ordering::SeqCst));
        return;
    }
    unsafe {
        let w = CreateWindowExW(WS_EX_TOPMOST, windows::core::w!("STATIC"), windows::core::w!("hooktest"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 300, 200, None, None, None, None).unwrap();
        for _ in 0..20 {
            let _ = SetForegroundWindow(w);
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = DispatchMessageW(&m);
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let front = GetForegroundWindow() == w;
        println!("own window in front: {front}");
        if front {
            for vk in [VK_F24, VK_ESCAPE] {
                for up in [false, true] {
                    let i = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, dwExtraInfo: TAG, ..Default::default() } } };
                    SendInput(&[i], std::mem::size_of::<INPUT>() as i32);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(300));
            println!("the hook saw {} key events, {} of them Esc (want 4 and 2)", SEEN.load(Ordering::SeqCst), ESC.load(Ordering::SeqCst));
        }
        let _ = DestroyWindow(w);
    }
}
