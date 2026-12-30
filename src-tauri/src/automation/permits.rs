//! The apps and folders the person lets EsyPilot use. Everything else is refused (default deny). In Milestone 2 only
//! the automation test grants anything (its own fixture and scratch folder, in its own data folder); since Milestone 4
//! the person's answers to `agent::tools` do.
use rusqlite::{params, Connection};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct Permits {
    /// As `apps::identity` gives them, lower case, such as "excel.exe".
    pub apps: Vec<String>,
    /// Folders and whether EsyPilot may change things in them.
    pub folders: Vec<(PathBuf, bool)>,
    /// The person lets EsyPilot borrow the real mouse pointer for this click (D-045). Never stored.
    pub pointer: bool,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// `name`: the app's name as the person saw it on the card.
pub fn grant_app(c: &Connection, app: &str, name: &str, provider: &str) -> rusqlite::Result<()> {
    c.execute("INSERT OR REPLACE INTO app_grants (app, name, granted_ms, provider) VALUES (?1, ?2, ?3, ?4)", params![app.to_lowercase(), name, now_ms(), provider]).map(|_| ())
}

/// A permission as Settings lists it.
#[derive(serde::Serialize, Debug)]
pub struct Grant {
    /// "app" or "folder".
    pub kind: &'static str,
    /// The program file, Store app id or path.
    pub id: String,
    pub name: String,
    pub since_ms: i64,
}

pub fn list(c: &Connection, provider: &str) -> rusqlite::Result<Vec<Grant>> {
    let apps = c.prepare("SELECT app, name, granted_ms FROM app_grants WHERE provider = ?1")?.query_map([provider], |r| {
        let (id, name): (String, String) = (r.get(0)?, r.get(1)?);
        Ok(Grant { kind: "app", name: if name.is_empty() { id.clone() } else { name }, id, since_ms: r.get(2)? })
    })?.collect::<rusqlite::Result<Vec<_>>>()?;
    let folders = c.prepare("SELECT path, granted_ms FROM folder_grants WHERE provider = ?1")?.query_map([provider], |r| {
        let id: String = r.get(0)?;
        let name = Path::new(&id).file_name().map_or_else(|| id.clone(), |n| n.to_string_lossy().into_owned());
        Ok(Grant { kind: "folder", name, id, since_ms: r.get(1)? })
    })?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut all: Vec<Grant> = apps.into_iter().chain(folders).collect();
    all.sort_by_key(|g| g.name.to_lowercase());
    Ok(all)
}

pub fn remove(c: &Connection, provider: &str, kind: &str, id: &str) -> rusqlite::Result<()> {
    let sql = if kind == "app" { "DELETE FROM app_grants WHERE provider = ?1 AND app = ?2" } else { "DELETE FROM folder_grants WHERE provider = ?1 AND path = ?2" };
    c.execute(sql, params![provider, id]).map(|_| ())
}

pub fn grant_folder(c: &Connection, path: &Path, can_change: bool, provider: &str) -> rusqlite::Result<()> {
    c.execute("INSERT OR REPLACE INTO folder_grants (path, can_change, granted_ms, provider) VALUES (?1, ?2, ?3, ?4)", params![path.to_string_lossy(), can_change, now_ms(), provider]).map(|_| ())
}

impl Permits {
    /// The grants given for this provider: what is read in an app or folder is sent to it (D-046).
    pub fn load(c: &Connection, provider: &str) -> Permits {
        let apps = c.prepare("SELECT app FROM app_grants WHERE provider = ?1").and_then(|mut s| s.query_map([provider], |r| r.get(0))?.collect()).unwrap_or_default();
        let folders = c.prepare("SELECT path, can_change FROM folder_grants WHERE provider = ?1")
            .and_then(|mut s| s.query_map([provider], |r| Ok((PathBuf::from(r.get::<_, String>(0)?), r.get(1)?)))?.collect())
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
        assert!(!Permits::load(&c, "g").app("C:\\Windows\\notepad.exe"), "nothing granted");
        assert!(!Permits::load(&c, "g").pointer, "the real pointer is the person's");
        grant_app(&c, "Fixture.EXE", "Fixture", "g").unwrap();
        let root = std::env::temp_dir().join(format!("esypilot-permits-{}", std::process::id()));
        let inside = root.join("granted");
        let outside = root.join("other");
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        grant_folder(&c, &inside, false, "g").unwrap();
        let other = Permits::load(&c, "another provider");
        assert!(!other.app("fixture.exe") && other.folder(&inside).is_none(), "a yes belongs to the provider named on the card");
        let p = Permits::load(&c, "g");
        assert!(p.app("D:\\x\\fixture.exe") && !p.app("D:\\x\\other.exe") && !p.app(""));
        assert_eq!(p.folder(&inside), Some(false));
        assert_eq!(p.folder(&inside.join("..").join("other")), None, "`..` cannot escape");
        assert_eq!(p.folder(&outside), None);
        let _ = std::fs::remove_dir_all(&root);
    }
}
