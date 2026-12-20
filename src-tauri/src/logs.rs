//! Log files: one per day in `<data>\logs`, the newest 7 kept (decision D-023). Callers never pass secrets or content
//! the person typed or said; logs hold what happened, not what was in it.
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const KEEP: usize = 7;

struct Log {
    dir: PathBuf,
    date: String,
    file: Option<File>,
}

static LOG: Mutex<Option<Log>> = Mutex::new(None);

pub fn init(dir: PathBuf) {
    let _ = fs::create_dir_all(&dir);
    *LOG.lock().unwrap() = Some(Log { dir, date: String::new(), file: None });
}

pub fn write(level: &str, msg: &str) {
    let (date, time) = now();
    if cfg!(debug_assertions) {
        eprintln!("{time} {level} {msg}");
    }
    let Ok(mut guard) = LOG.lock() else { return };
    let Some(log) = guard.as_mut() else { return };
    if log.date != date || log.file.is_none() {
        log.file = OpenOptions::new().create(true).append(true).open(log.dir.join(format!("esypilot-{date}.log"))).ok();
        log.date = date;
        prune(&log.dir, KEEP);
    }
    if let Some(f) = log.file.as_mut() {
        let _ = writeln!(f, "{time} {level} {msg}");
    }
}

/// Deletes all but the newest `keep` log files (their names sort by date).
pub fn prune(dir: &Path, keep: usize) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("esypilot-") && n.ends_with(".log"))
        .collect();
    names.sort();
    for n in names.iter().rev().skip(keep) {
        let _ = fs::remove_file(dir.join(n));
    }
}

pub fn today() -> String {
    now().0
}

/// Local date ("2026-12-19") and time ("21:05:03.120").
pub fn now() -> (String, String) {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (
        format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay),
        format!("{:02}:{:02}:{:02}.{:03}", t.wHour, t.wMinute, t.wSecond, t.wMilliseconds),
    )
}

macro_rules! info { ($($t:tt)*) => { $crate::logs::write("INFO", &format!($($t)*)) } }
macro_rules! warn { ($($t:tt)*) => { $crate::logs::write("WARN", &format!($($t)*)) } }

#[cfg(test)]
mod tests {
    #[test]
    fn prune_keeps_newest() {
        let dir = std::env::temp_dir().join(format!("esypilot-logs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for d in 1..=9 {
            std::fs::write(dir.join(format!("esypilot-2026-12-0{d}.log")), "x").unwrap();
        }
        std::fs::write(dir.join("other.txt"), "x").unwrap();
        super::prune(&dir, 7);
        let mut left: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left.len(), 8, "7 logs and the unrelated file");
        assert_eq!(left[0], "esypilot-2026-12-03.log");
        assert!(left.contains(&"other.txt".to_string()));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
