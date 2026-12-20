//! `esypilot.exe --automation-test <out.json>`: the automation checks against the fixture window, run inside the
//! running app so EsyPilot's own windows can be watched while other apps are driven. Writes results and quits.
//! Each Milestone 2 step adds its checks here.
use super::fixture::Fixture;
use super::windows;
use tauri::Manager;
use crate::selftest::{finish, Check};
use std::path::PathBuf;
use std::time::Instant;
use tauri::AppHandle;
use ::windows::Win32::UI::WindowsAndMessaging::{IsWindowVisible, ShowWindow, SW_HIDE, SW_SHOW};

pub fn run(app: AppHandle, out: PathBuf) {
    std::thread::spawn(move || {
        let scratch = out.parent().map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let mut checks = Vec::new();
        macro_rules! add {
            ($name:expr, $pass:expr, $detail:expr) => {{
                let (name, pass, detail): (&'static str, Option<bool>, String) = ($name, $pass, $detail);
                info!("automation-test {name}: {pass:?} {detail}");
                checks.push(Check { name, pass, detail });
            }};
        }

        // Step 1: the fixture starts, is found by the process id it reports, and closes by itself.
        let t = Instant::now();
        match Fixture::start(&scratch) {
            Ok(fx) => {
                let shown = unsafe { IsWindowVisible(fx.hwnd).as_bool() };
                add!("fixture_starts", Some(shown), format!("process {}, window {:?} shown {shown}, ready in {} ms", fx.pid, fx.hwnd.0, t.elapsed().as_millis()));
                let pid = fx.pid;
                let closed = fx.close();
                add!("fixture_closes", Some(closed), format!("process {pid} {}", if closed { "ended after its window closed" } else { "had to be stopped" }));
            }
            Err(e) => add!("fixture_starts", Some(false), e),
        }

        // Step 2: window enumeration.
        match Fixture::start(&scratch) {
            Ok(fx) => {
                let all = windows::list();
                let mine = all.iter().find(|w| w.pid == fx.pid);
                add!("windows_finds_fixture_by_process", Some(mine.is_some_and(|w| w.hwnd == fx.hwnd.0 as isize && !w.elevated && w.image.to_lowercase().ends_with("powershell.exe"))),
                    format!("{} windows listed, {} elevated; fixture: {:?}", all.len(), all.iter().filter(|w| w.elevated).count(),
                        mine.map(|w| (w.title.clone(), w.class.clone(), w.elevated, w.image.rsplit('\\').next().unwrap_or("").to_string()))));
                let own: Vec<_> = all.iter().filter(|w| w.pid == std::process::id()).collect();
                let ours_exist = ["main", "dodo"].iter().filter(|l| app.get_webview_window(l).is_some()).count();
                add!("windows_leaves_out_esypilot", Some(own.is_empty() && ours_exist > 0), format!("{ours_exist} EsyPilot windows open, {} listed", own.len()));
                unsafe { let _ = ShowWindow(fx.hwnd, SW_HIDE); }
                std::thread::sleep(std::time::Duration::from_millis(300));
                let hidden_listed = windows::list().iter().any(|w| w.pid == fx.pid);
                unsafe { let _ = ShowWindow(fx.hwnd, SW_SHOW); }
                std::thread::sleep(std::time::Duration::from_millis(300));
                let back = windows::list().iter().any(|w| w.pid == fx.pid);
                add!("windows_skips_hidden", Some(!hidden_listed && back), format!("hidden fixture listed {hidden_listed}; shown again listed {back}"));
                fx.close();
            }
            Err(e) => add!("windows_finds_fixture_by_process", Some(false), e),
        }

        finish(&app, &out, checks, Vec::new());
    });
}
