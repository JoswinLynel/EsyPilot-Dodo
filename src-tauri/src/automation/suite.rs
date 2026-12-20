//! `esypilot.exe --automation-test <out.json>`: the automation checks against the fixture window, run inside the
//! running app so EsyPilot's own windows can be watched while other apps are driven. Writes results and quits.
//! Each Milestone 2 step adds its checks here.
use super::fixture::Fixture;
use crate::selftest::{finish, Check};
use std::path::PathBuf;
use std::time::Instant;
use tauri::AppHandle;
use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;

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

        finish(&app, &out, checks, Vec::new());
    });
}
