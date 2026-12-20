//! `esypilot.exe --automation-test <out.json>`: the automation checks against the fixture window, run inside the
//! running app so EsyPilot's own windows can be watched while other apps are driven. Writes results and quits.
//! Each Milestone 2 step adds its checks here.
use super::fixture::Fixture;
use super::{apps, windows};
use std::os::windows::process::CommandExt;
use tauri::Manager;
use crate::selftest::{finish, Check};
use std::path::PathBuf;
use std::time::Instant;
use tauri::AppHandle;
use ::windows::Win32::Foundation::{LPARAM, WPARAM};
use ::windows::Win32::UI::WindowsAndMessaging::{IsWindowVisible, PostMessageW, ShowWindow, SW_HIDE, SW_SHOW, WM_CLOSE};

pub fn run(app: AppHandle, out: PathBuf) {
    std::thread::spawn(move || {
        let _ = unsafe { ::windows::Win32::System::Com::CoInitializeEx(None, ::windows::Win32::System::Com::COINIT_MULTITHREADED) };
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

        // Step 3: apps on Start, finding by name, launching a Store app, focusing windows.
        match apps::installed() {
            Ok(all) => {
                let start = all.iter().filter(|a| a.from_start).count();
                let shell = std::process::Command::new("powershell.exe")
                    .args(["-NoProfile", "-Command", "(New-Object -ComObject Shell.Application).NameSpace('shell:AppsFolder').Items().Count"])
                    .creation_flags(0x0800_0000).output().ok()
                    .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<usize>().ok());
                add!("apps_match_start_menu", Some(shell == Some(start)),
                    format!("{start} on Start ({} Store apps), {} more from App Paths; the Shell's own count {shell:?}", all.iter().filter(|a| a.store).count(), all.len() - start));
                let calc = apps::find(&all, "calculator").first().map(|a| (*a).clone());
                add!("apps_find_by_name", Some(calc.as_ref().is_some_and(|c| c.store && c.id.starts_with("Microsoft.WindowsCalculator"))),
                    format!("first match for \"calculator\": {:?}", calc.as_ref().map(|c| (&c.name, &c.id))));
                match calc {
                    Some(_) if !apps::running("CalculatorApp.exe").is_empty() =>
                        add!("apps_launch_store_app", None, "Calculator is already open, so the test leaves it alone".into()),
                    Some(calc) => {
                        let t = Instant::now();
                        match apps::launch_and_show(&calc, std::time::Duration::from_secs(15)) {
                            Ok((w, by_itself)) => {
                                let ms = t.elapsed().as_millis();
                                add!("apps_launch_store_app", Some(true), format!("window {} of {} in front after {ms} ms ({}); app id {:?}",
                                    w.class, w.image.rsplit('\\').next().unwrap_or(""), if by_itself { "Windows put it there" } else { "EsyPilot brought it forward" },
                                    apps::window_app_id(windows::hwnd(w.hwnd))));
                                {
                                    unsafe { let _ = PostMessageW(Some(windows::hwnd(w.hwnd)), WM_CLOSE, WPARAM(0), LPARAM(0)); }
                                    let deadline = Instant::now() + std::time::Duration::from_secs(10);
                                    let mut gone = false;
                                    while Instant::now() < deadline && !gone {
                                        std::thread::sleep(std::time::Duration::from_millis(200));
                                        gone = !windows::list().iter().any(|x| x.hwnd == w.hwnd);
                                    }
                                    let until = Instant::now() + std::time::Duration::from_secs(10);
                                    while Instant::now() < until && !apps::running("CalculatorApp.exe").is_empty() {
                                        std::thread::sleep(std::time::Duration::from_millis(250));
                                    }
                                    add!("apps_closes_what_it_started", Some(gone), format!("Calculator's window closed {gone}; its process ended within 10 s {} (Windows ends suspended Store apps itself; the test never stops them)", apps::running("CalculatorApp.exe").is_empty()));
                                }
                            }
                            Err(e) => add!("apps_launch_store_app", Some(false), e),
                        }
                    }
                    None => add!("apps_launch_store_app", None, "Calculator is not installed".into()),
                }
            }
            Err(e) => add!("apps_match_start_menu", Some(false), e),
        }
        match (Fixture::start(&scratch), Fixture::start(&scratch)) {
            (Ok(a), Ok(b)) => {
                let first = apps::focus_window(a.hwnd);
                let second = apps::focus_window(b.hwnd);
                let back = apps::focus_window(a.hwnd);
                add!("apps_focus_window", Some(first && second && back), format!("first fixture {first}, second {second}, first again {back}"));
                a.close();
                b.close();
            }
            (a, b) => add!("apps_focus_window", Some(false), format!("{:?} {:?}", a.err(), b.err())),
        }

        finish(&app, &out, checks, Vec::new());
    });
}
