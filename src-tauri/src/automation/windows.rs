//! Top-level windows through `EnumWindows`, never through UI Automation's root element, which hangs when any app is not
//! responding (EsyType). EsyPilot's own windows are left out by process id.
use serde::Serialize;
use windows::core::BOOL;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Serialize, Clone, Debug)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub pid: u32,
    pub title: String,
    pub class: String,
    /// Full path of the program, when Windows lets us read it.
    pub image: String,
    pub minimized: bool,
    /// Runs with higher rights than EsyPilot (or its rights cannot be read): it can be neither read nor driven, and
    /// EsyPilot never asks for administrator rights to get round that.
    pub elevated: bool,
}

pub fn hwnd(h: isize) -> HWND {
    HWND(h as _)
}

pub fn pid_of(h: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}

fn text(h: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(h, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n])
}

fn class(h: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(h, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n])
}

/// Hidden from view by Windows (another virtual desktop, a suspended Store app) though "visible" to `IsWindowVisible`.
pub fn cloaked(h: HWND) -> bool {
    let mut c = 0u32;
    unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut c as *mut u32 as *mut _, 4) }.is_ok() && c != 0
}

struct Process(HANDLE);
impl Drop for Process {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// The program's path and whether it runs elevated. A process we cannot open at all counts as elevated.
pub fn process_info(pid: u32) -> (String, bool) {
    let Ok(h) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else { return (String::new(), true) };
    let p = Process(h);
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let image = match unsafe { QueryFullProcessImageNameW(p.0, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len) } {
        Ok(()) => String::from_utf16_lossy(&buf[..len as usize]),
        Err(_) => String::new(),
    };
    let mut token = HANDLE::default();
    if unsafe { OpenProcessToken(p.0, TOKEN_QUERY, &mut token) }.is_err() {
        return (image, true);
    }
    let t = Process(token);
    let mut e = TOKEN_ELEVATION::default();
    let mut got = 0;
    let read = unsafe { GetTokenInformation(t.0, TokenElevation, Some(&mut e as *mut _ as *mut _), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut got) };
    (image, read.is_err() || e.TokenIsElevated != 0)
}

pub fn info(h: HWND) -> WindowInfo {
    let pid = pid_of(h);
    let (image, elevated) = process_info(pid);
    WindowInfo { hwnd: h.0 as isize, pid, title: text(h), class: class(h), image, minimized: unsafe { IsIconic(h).as_bool() }, elevated }
}

fn all() -> Vec<HWND> {
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
        unsafe { &mut *(out.0 as *mut Vec<HWND>) }.push(h);
        BOOL(1)
    }
    let mut v: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

fn shown(h: HWND) -> bool {
    (unsafe { IsWindowVisible(h).as_bool() }) && !cloaked(h)
}

/// Windows a person could see and switch to: visible, not cloaked, not owned by another window, not EsyPilot's.
pub fn list() -> Vec<WindowInfo> {
    let me = std::process::id();
    all().into_iter()
        .filter(|&h| shown(h) && pid_of(h) != me)
        .filter(|&h| unsafe { GetWindow(h, GW_OWNER) }.map_or(true, |o| o.0.is_null()))
        .filter(|&h| unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } & WS_EX_TOOLWINDOW.0 as isize == 0)
        .map(info)
        .collect()
}

/// The shown windows of one process, including owned ones such as dialogs and menus (never EsyPilot's own).
pub fn of_process(pid: u32) -> Vec<WindowInfo> {
    if pid == std::process::id() {
        return Vec::new();
    }
    all().into_iter().filter(|&h| pid_of(h) == pid && shown(h)).map(info).collect()
}
