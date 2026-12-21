//! The tests' own window (`scripts/fixture/fixture.ps1`). Tests drive only a fixture they started, identified by the
//! process id it reports, and close only that process.
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, IsWindow, PostMessageW, WM_CLOSE};

const NO_CONSOLE: u32 = 0x0800_0000; // CREATE_NO_WINDOW

pub struct Fixture {
    child: Child,
    pub pid: u32,
    pub hwnd: HWND,
    /// The file the test writes a command word into (see fixture.ps1).
    pub cmd: PathBuf,
}

fn script() -> PathBuf {
    // shortcut: the script is found beside the source tree, fine for a developer test; an installed build has no tests.
    std::env::var_os("ESYPILOT_FIXTURE").map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/fixture/fixture.ps1")))
}

impl Fixture {
    /// Starts a fixture and waits until its window is shown and belongs to the process we started.
    pub fn start(scratch: &std::path::Path) -> Result<Fixture, String> {
        Self::start_with(scratch, None)
    }

    /// As `start`, and with `witness` the window notes the input it receives in that file (the input diagnostic).
    pub fn start_with(scratch: &std::path::Path, witness: Option<&std::path::Path>) -> Result<Fixture, String> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let ready = scratch.join(format!("fixture-{}-{}.json", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_file(&ready);
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]).arg(script()).arg("-Ready").arg(&ready).arg("-Command").arg(ready.with_extension("cmd"));
        if let Some(w) = witness {
            cmd.arg("-Witness").arg(w);
        }
        let child = cmd
            .creation_flags(NO_CONSOLE)
            .spawn().map_err(|e| format!("fixture did not start: {e}"))?;
        let mut fx = Fixture { pid: child.id(), child, hwnd: HWND::default(), cmd: ready.with_extension("cmd") };
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            // The file can be seen while it is still empty or half written: read again until it parses.
            if let Some(v) = std::fs::read_to_string(&ready).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(t.trim_start_matches('\u{feff}')).ok()) {
                let (pid, hwnd) = (v["pid"].as_u64().unwrap_or(0) as u32, v["hwnd"].as_i64().unwrap_or(0));
                let _ = std::fs::remove_file(&ready);
                if pid != fx.pid {
                    return Err(format!("fixture reported process {pid}, but the test started {}", fx.pid));
                }
                fx.hwnd = HWND(hwnd as _);
                let mut owner = 0;
                unsafe { GetWindowThreadProcessId(fx.hwnd, Some(&mut owner)) };
                if owner != fx.pid {
                    return Err(format!("window {hwnd:#x} belongs to process {owner}, not the fixture {}", fx.pid));
                }
                return Ok(fx);
            }
            if let Ok(Some(code)) = fx.child.try_wait() {
                return Err(format!("fixture exited early ({code})"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err("fixture window did not appear within 20 s".into())
    }

    /// Asks the fixture to do something without input: `hang` (its window stops answering for 30 s), `remove` (the
    /// rebuilt button goes away), `rebuild` (it is replaced by a new one), `status <text>` (its status line shows text).
    pub fn command(&self, what: &str) {
        let _ = std::fs::write(&self.cmd, what);
    }

    /// Asks the fixture's window to close and waits for its process to end. True if it ended by itself.
    pub fn close(mut self) -> bool {
        unsafe {
            if IsWindow(Some(self.hwnd)).as_bool() {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false // Drop stops it
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // Only ever our own child process.
        if let Ok(None) = self.child.try_wait() {
            warn!("fixture {} still running; stopping the process the test started", self.pid);
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
