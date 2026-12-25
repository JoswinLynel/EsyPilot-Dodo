//! The apps and folders the person lets EsyPilot use. Everything else is refused (default deny). In Milestone 2 only
//! the automation test grants anything (its own fixture and scratch folder, in its own data folder); the screens where
//! the person grants apps and folders arrive with the agent in Milestone 4.
use rusqlite::{params, Connection};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct Permits {
    /// Program file names, lower case, such as "excel.exe".
    pub apps: Vec<String>,
    /// Folders and whether EsyPilot may change things in them.
    pub folders: Vec<(PathBuf, bool)>,
    /// The person lets EsyPilot borrow the real mouse pointer for a click (D-035). Never stored; nothing sets it but the
    /// automation test until the person can be asked (Milestone 4).
    pub pointer: bool,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

pub fn grant_app(c: &Connection, file: &str) -> rusqlite::Result<()> {
    c.execute("INSERT OR REPLACE INTO app_grants (app, granted_ms) VALUES (?1, ?2)", params![file.to_lowercase(), now_ms()]).map(|_| ())
}

pub fn grant_folder(c: &Connection, path: &Path, can_change: bool) -> rusqlite::Result<()> {
    c.execute("INSERT OR REPLACE INTO folder_grants (path, can_change, granted_ms) VALUES (?1, ?2, ?3)", params![path.to_string_lossy(), can_change, now_ms()]).map(|_| ())
}

impl Permits {
    pub fn load(c: &Connection) -> Permits {
        let apps = c.prepare("SELECT app FROM app_grants").and_then(|mut s| s.query_map([], |r| r.get(0))?.collect()).unwrap_or_default();
        let folders = c.prepare("SELECT path, can_change FROM folder_grants")
            .and_then(|mut s| s.query_map([], |r| Ok((PathBuf::from(r.get::<_, String>(0)?), r.get(1)?)))?.collect())
            .unwrap_or_default();
        Permits { apps, folders, pointer: false }
    }

    /// The program path's file name is granted.
    pub fn app(&self, image: &str) -> bool {
        let file = image.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
        !file.is_empty() && self.apps.contains(&file)
    }

    /// Whether `path` is inside a granted folder, and if so whether changes are allowed there. The path is resolved
    /// first, so `..` and links cannot reach outside.
    pub fn folder(&self, path: &Path) -> Option<bool> {
        let real = std::fs::canonicalize(path).ok()?;
        self.folders.iter().filter_map(|(f, change)| Some((std::fs::canonicalize(f).ok()?, *change)))
            .find(|(f, _)| real.starts_with(f)).map(|(_, c)| c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_deny_and_folders_resolved() {
        let c = Connection::open_in_memory().unwrap();
        crate::storage::migrate(&c).unwrap();
        assert!(!Permits::load(&c).app("C:\\Windows\\notepad.exe"), "nothing granted");
        assert!(!Permits::load(&c).pointer, "the real pointer is the person's");
        grant_app(&c, "Fixture.EXE").unwrap();
        let root = std::env::temp_dir().join(format!("esypilot-permits-{}", std::process::id()));
        let inside = root.join("granted");
        let outside = root.join("other");
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        grant_folder(&c, &inside, false).unwrap();
        let p = Permits::load(&c);
        assert!(p.app("D:\\x\\fixture.exe") && !p.app("D:\\x\\other.exe") && !p.app(""));
        assert_eq!(p.folder(&inside), Some(false));
        assert_eq!(p.folder(&inside.join("..").join("other")), None, "`..` cannot escape");
        assert_eq!(p.folder(&outside), None);
        let _ = std::fs::remove_dir_all(&root);
    }
}
