//! Installed apps as the Start menu lists them (`shell:AppsFolder`: desktop and Store apps with their app user model
//! ids), plus `App Paths` programs not on Start, and launching them. A launch is always of an entry from this list,
//! never of a command line or a path built from someone's words.
use super::windows::{self as wins, WindowInfo};
use serde::Serialize;
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToStringAlloc};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::GetProcessId;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct App {
    pub name: String,
    /// The Start menu's parsing name: an app user model id for Store apps and most desktop apps, otherwise a path
    /// under a known folder. For `App Paths` entries, the program's path.
    pub id: String,
    pub store: bool,
    pub from_start: bool,
}

fn take(p: PWSTR) -> String {
    let s = unsafe { p.to_string() }.unwrap_or_default();
    unsafe { CoTaskMemFree(Some(p.0 as _)) };
    s
}

/// Runs `f` on a new single-threaded COM apartment, as the Shell expects.
pub fn sta<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let r = f();
        unsafe { CoUninitialize() };
        r
    }).join().expect("shell thread")
}

fn start_menu() -> windows::core::Result<Vec<App>> {
    unsafe {
        let folder: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        let mut out = Vec::new();
        loop {
            let mut one = [None];
            let mut got = 0;
            if items.Next(&mut one, Some(&mut got)).is_err() || got == 0 {
                break;
            }
            let Some(item) = one[0].take() else { break };
            let name = take(item.GetDisplayName(SIGDN_NORMALDISPLAY)?);
            let id = take(item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)?);
            let store = id.contains('!') && !id.contains('\\');
            out.push(App { name, id, store, from_start: true });
        }
        Ok(out)
    }
}

pub fn app_paths() -> Vec<App> {
    let mut out = Vec::new();
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut key = HKEY::default();
        if unsafe { RegOpenKeyExW(root, w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths"), None, KEY_READ, &mut key) }.is_err() {
            continue;
        }
        for i in 0.. {
            let mut buf = [0u16; 260];
            let mut len = buf.len() as u32;
            if unsafe { RegEnumKeyExW(key, i, Some(PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None) }.is_err() {
                break;
            }
            let exe = String::from_utf16_lossy(&buf[..len as usize]);
            let mut path = [0u16; 1024];
            let mut size = (path.len() * 2) as u32;
            let sub = HSTRING::from(exe.as_str());
            if unsafe { RegGetValueW(key, &sub, PCWSTR::null(), RRF_RT_REG_SZ, None, Some(path.as_mut_ptr() as _), Some(&mut size)) }.is_ok() {
                let p = String::from_utf16_lossy(&path[..(size as usize / 2).saturating_sub(1)]).trim_matches('"').to_string();
                if !p.is_empty() {
                    let name = exe.trim_end_matches(".exe").trim_end_matches(".EXE").to_string();
                    out.push(App { name, id: p, store: false, from_start: false });
                }
            }
        }
        unsafe {
            let _ = RegCloseKey(key);
        }
    }
    out
}

/// Every app on Start, then `App Paths` programs whose file is not already a Start entry.
pub fn installed() -> Result<Vec<App>, String> {
    let mut apps = sta(|| start_menu().map_err(|e| format!("Start menu apps could not be read: {e}")))?;
    let file = |s: &str| s.rsplit(['\\', '/']).next().unwrap_or(s).to_lowercase();
    let on_start: std::collections::HashSet<String> = apps.iter().map(|a| file(&a.id)).collect();
    for a in app_paths() {
        if !on_start.contains(&file(&a.id)) && !apps.iter().any(|b| b.id.eq_ignore_ascii_case(&a.id)) {
            apps.push(a);
        }
    }
    Ok(apps)
}

/// Apps whose name matches the words, best first: exact name, then name starting with them, then containing them.
pub fn find<'a>(apps: &'a [App], query: &str) -> Vec<&'a App> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(u8, &App)> = apps.iter().filter_map(|a| {
        let n = a.name.to_lowercase();
        let rank = if n == q { 0 } else if n.starts_with(&q) { 1 } else if n.contains(&q) { 2 } else { return None };
        Some((rank + if a.from_start { 0 } else { 3 }, a))
    }).collect();
    hits.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.name.len().cmp(&b.1.name.len())));
    hits.into_iter().map(|(_, a)| a).collect()
}

/// The app user model id a window belongs to, as the taskbar groups it. Store apps' frames carry it.
pub fn window_app_id(h: HWND) -> Option<String> {
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(h).ok()?;
        let mut v = store.GetValue(&PKEY_AppUserModel_ID).ok()?;
        let s = PropVariantToStringAlloc(&v).ok().map(take);
        let _ = PropVariantClear(&mut v);
        s.filter(|s| !s.is_empty())
    }
}

/// The name people know a window's app by: its name on Start, or how the program file describes itself, or `app`, which
/// is what `identity` gives.
pub fn friendly(hwnd: isize, app: &str, installed: &[App]) -> String {
    let h = wins::hwnd(hwnd);
    let id = window_app_id(h);
    let on_start = installed.iter().find(|a| a.from_start && (a.id.eq_ignore_ascii_case(app) || id.as_ref().is_some_and(|i| i.eq_ignore_ascii_case(&a.id))));
    on_start.map(|a| a.name.clone()).or_else(|| if app.ends_with(".exe") { description(&wins::process_info(wins::pid_of(h)).0) } else { None }).unwrap_or_else(|| app.to_string())
}

/// The program file's own description, such as "Notepad".
fn description(path: &str) -> Option<String> {
    use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    let file = HSTRING::from(path);
    unsafe {
        let mut data = vec![0u8; GetFileVersionInfoSizeW(&file, None) as usize];
        if data.is_empty() || GetFileVersionInfoW(&file, None, data.len() as u32, data.as_mut_ptr() as _).is_err() {
            return None;
        }
        let read = |what: &str| {
            let (mut at, mut len) = (std::ptr::null_mut(), 0u32);
            (VerQueryValueW(data.as_ptr() as _, &HSTRING::from(what), &mut at, &mut len).as_bool() && !at.is_null() && len > 0).then_some((at as *const u16, len as usize))
        };
        let (language, n) = read("\\VarFileInfo\\Translation")?;
        if n < 4 {
            return None;
        }
        let (text, n) = read(&format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", language.read_unaligned(), language.add(1).read_unaligned()))?;
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(text, n));
        Some(text.trim_end_matches('\0').trim().to_string()).filter(|t| !t.is_empty())
    }
}

/// What the person's permission belongs to: the program's file name, or for a Store app its own app id, because all of
/// them share one host program. Lower case; empty if Windows does not say.
pub fn identity(hwnd: isize) -> String {
    let h = wins::hwnd(hwnd);
    let file = wins::process_info(wins::pid_of(h)).0.rsplit('\\').next().unwrap_or("").to_lowercase();
    if file == "applicationframehost.exe" { window_app_id(h).unwrap_or_default().to_lowercase() } else { file }
}

/// Starts the app. Returns the process id when Windows gives one (Store apps' and most desktop launches do).
pub fn launch(app: &App) -> Result<Option<u32>, String> {
    let app = app.clone();
    sta(move || unsafe {
        if app.store {
            let m: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)
                .map_err(|e| format!("Windows could not start Store apps: {e}"))?;
            let pid = m.ActivateApplication(&HSTRING::from(app.id.as_str()), PCWSTR::null(), AO_NONE)
                .map_err(|e| format!("{} did not start: {e}", app.name))?;
            return Ok(Some(pid));
        }
        let file = HSTRING::from(if app.from_start { format!("shell:AppsFolder\\{}", app.id) } else { app.id.clone() });
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI,
            lpFile: PCWSTR(file.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        ShellExecuteExW(&mut info).map_err(|e| format!("{} did not start: {e}", app.name))?;
        if info.hProcess.is_invalid() {
            return Ok(None);
        }
        let pid = GetProcessId(info.hProcess);
        let _ = CloseHandle(info.hProcess);
        Ok(Some(pid).filter(|&p| p != 0))
    })
}

/// Waits for a shown window of the app: by app id (Store apps run under a host process) or by the launched process. An app
/// that is open already may hand over to its running copy: then a new window of the same program, or, after 3 seconds
/// without one, the one it has.
pub fn wait_for_window(app: &App, pid: Option<u32>, within: Duration) -> Option<WindowInfo> {
    let program = pid.map(|p| wins::process_info(p).0).filter(|p| !app.store && !p.is_empty() && !p.to_lowercase().ends_with("\\explorer.exe"));
    let before: Vec<isize> = wins::list().iter().map(|w| w.hwnd).collect();
    let start = Instant::now();
    while start.elapsed() < within {
        let now = wins::list();
        // A window that was there before may be one the person is working in, so a new one gets the first chance.
        let old_too = start.elapsed() > within / 5;
        let found = now.iter().find(|w| {
            pid == Some(w.pid) || (old_too || !before.contains(&w.hwnd))
                && (window_app_id(wins::hwnd(w.hwnd)).is_some_and(|id| id.eq_ignore_ascii_case(&app.id))
                    || program.as_ref().is_some_and(|p| wins::process_info(w.pid).0.eq_ignore_ascii_case(p)))
        });
        if let Some(w) = found {
            return Some(w.clone());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}

/// The `launch_application` step: start the app, wait for its window, and make sure that window is in front.
/// Returns the window and whether Windows put it in front by itself (false: EsyPilot had to bring it forward).
pub fn launch_and_show(app: &App, within: Duration) -> Result<(WindowInfo, bool), String> {
    let pid = launch(app)?;
    let w = wait_for_window(app, pid, within).ok_or_else(|| format!("{} started, but no window appeared within {} s", app.name, within.as_secs()))?;
    let h = wins::hwnd(w.hwnd);
    let deadline = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < deadline {
        if unsafe { GetForegroundWindow() } == h {
            return Ok((w, true));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    if focus_window(h) {
        Ok((w, false))
    } else {
        Err(format!("{}'s window opened but Windows kept it behind another window", app.name))
    }
}

/// Brings a window to the front and checks it got there. Windows refuses this to a program the person is not using;
/// that is reported, not worked around.
pub fn focus_window(h: HWND) -> bool {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
    }
    let deadline = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < deadline {
        if unsafe { GetForegroundWindow() } == h {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

/// Process ids whose program file is named `exe` (for example "CalculatorApp.exe").
pub fn running(exe: &str) -> Vec<u32> {
    let mut ids = vec![0u32; 4096];
    let mut got = 0;
    if unsafe { windows::Win32::System::ProcessStatus::EnumProcesses(ids.as_mut_ptr(), (ids.len() * 4) as u32, &mut got) }.is_err() {
        return Vec::new();
    }
    ids.truncate(got as usize / 4);
    ids.into_iter().filter(|&p| wins::process_info(p).0.rsplit('\\').next().is_some_and(|f| f.eq_ignore_ascii_case(exe))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str, from_start: bool) -> App {
        App { name: name.into(), id: name.into(), store: false, from_start }
    }

    #[test]
    fn a_program_says_what_it_is() {
        let windows = std::env::var("SystemRoot").unwrap();
        assert!(description(&format!("{windows}\\explorer.exe")).is_some_and(|d| d.contains("Explorer")));
        assert_eq!(description("C:\\not there.exe"), None);
    }

    #[test]
    fn find_ranks_exact_then_prefix_then_contains_and_start_first() {
        let apps = [app("Calculator Plus", true), app("calc", false), app("Calculator", true), app("Windows Calculator Tools", true)];
        let names: Vec<_> = find(&apps, "calculator").iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Calculator", "Calculator Plus", "Windows Calculator Tools"]);
        assert_eq!(find(&apps, "CALC")[0].name, "Calculator", "Start entries before App Paths ones");
        assert!(find(&apps, "  ").is_empty());
    }
}
