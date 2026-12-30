//! SQLite, used only from Rust (decision D-008), and settings read key by key (D-024).
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// One entry per schema version; tables arrive with the milestone that uses them.
const MIGRATIONS: &[&str] = &[
    // 1: Milestone 1
    "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
    // 2: Milestone 2, the apps and folders the person lets EsyPilot use (screens arrive in Milestone 4)
    "CREATE TABLE app_grants (app TEXT PRIMARY KEY, granted_ms INTEGER NOT NULL);
     CREATE TABLE folder_grants (path TEXT PRIMARY KEY, can_change INTEGER NOT NULL DEFAULT 0, granted_ms INTEGER NOT NULL);",
    // 3: Milestone 3, the AI provider (its key is in Windows Credential Manager, never here) and the tokens used
    "CREATE TABLE provider (service TEXT PRIMARY KEY, saved TEXT NOT NULL, models TEXT NOT NULL, model TEXT NOT NULL, ready INTEGER NOT NULL, test TEXT NOT NULL);
     CREATE TABLE usage (day TEXT NOT NULL, service TEXT NOT NULL, model TEXT NOT NULL, requests INTEGER NOT NULL, sent INTEGER NOT NULL,
       received INTEGER NOT NULL, cached INTEGER NOT NULL, PRIMARY KEY (day, service, model));",
    // 4: Milestone 3, requests that may be charged although they ended before the provider said how many tokens they used
    "ALTER TABLE usage ADD COLUMN uncounted INTEGER NOT NULL DEFAULT 0;",
    // 5: Milestone 4, tasks: the request, steps, approvals and timings, kept for 30 days (D-049). No window text and
    // nothing the model wrote.
    "CREATE TABLE task (id INTEGER PRIMARY KEY, request TEXT NOT NULL, state TEXT NOT NULL, detail TEXT NOT NULL DEFAULT '',
       started_ms INTEGER NOT NULL, changed_ms INTEGER NOT NULL, sent INTEGER NOT NULL DEFAULT 0, received INTEGER NOT NULL DEFAULT 0,
       steps INTEGER NOT NULL DEFAULT 0, work_ms INTEGER NOT NULL DEFAULT 0, allowances INTEGER NOT NULL DEFAULT 1);
     CREATE TABLE task_step (task INTEGER NOT NULL, n INTEGER NOT NULL, what TEXT NOT NULL, state TEXT NOT NULL, result TEXT NOT NULL,
       started_ms INTEGER NOT NULL, ended_ms INTEGER, PRIMARY KEY (task, n));
     CREATE TABLE task_approval (task INTEGER NOT NULL, what TEXT NOT NULL, yes INTEGER NOT NULL, at_ms INTEGER NOT NULL);
     CREATE TABLE task_change (task INTEGER NOT NULL, state TEXT NOT NULL, at_ms INTEGER NOT NULL);",
    // 6: Milestone 4, a permission belongs to the provider named on its card (D-046)
    "ALTER TABLE app_grants ADD COLUMN provider TEXT NOT NULL DEFAULT '';
     ALTER TABLE folder_grants ADD COLUMN provider TEXT NOT NULL DEFAULT '';",
    // 7: Milestone 4, the app's name as its card gave it, for the list in Settings
    "ALTER TABLE app_grants ADD COLUMN name TEXT NOT NULL DEFAULT '';",
];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Settings {
    /// Dodo on the desktop; off shows the small capsule instead. The agent works either way.
    pub dodo: bool,
    /// The agent's own cursor that shows where it acts. Never the Windows pointer.
    pub cursor: bool,
    /// Hold to talk, tap to type (decision D-013).
    pub shortcut: String,
    /// Dodo's colour (decision D-026): mint, sky, peach or stone. Only Dodo's drawing reads it.
    pub tone: String,
    /// One short sentence, spoken, when a task ends or needs the person.
    pub speak: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { dodo: true, cursor: true, shortcut: "Win+Alt+Space".into(), tone: "mint".into(), speak: true }
    }
}

/// Opens the database. One that cannot be read is renamed aside (returned) and a new one started, so a damaged file
/// never stops EsyPilot and is never silently deleted.
pub fn open(path: &Path) -> (Connection, Option<PathBuf>) {
    match try_open(path) {
        Ok(c) => (c, None),
        Err(e) => {
            warn!("database could not be read ({e}); keeping it aside and starting a new one");
            let stamp = crate::logs::now();
            let kept = path.with_file_name(format!(
                "esypilot.unreadable-{}-{}.db",
                stamp.0,
                stamp.1.replace([':', '.'], "")
            ));
            let moved = std::fs::rename(path, &kept).is_ok();
            for ext in ["-journal", "-wal", "-shm"] {
                let side = PathBuf::from(format!("{}{ext}", path.display()));
                let _ = std::fs::rename(&side, PathBuf::from(format!("{}{ext}", kept.display())));
            }
            let conn = try_open(path).unwrap_or_else(|e| {
                warn!("a new database could not be made either ({e}); settings last until EsyPilot closes");
                let c = Connection::open_in_memory().expect("in-memory SQLite");
                migrate(&c).expect("migrations on an empty in-memory database");
                c
            });
            (conn, moved.then_some(kept))
        }
    }
}

fn try_open(path: &Path) -> rusqlite::Result<Connection> {
    let c = Connection::open(path)?;
    let check: String = c.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if check != "ok" {
        return Err(rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT), Some(check)));
    }
    migrate(&c)?;
    Ok(c)
}

pub fn migrate(c: &Connection) -> rusqlite::Result<()> {
    let version: usize = c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
    if version > MIGRATIONS.len() {
        warn!("database is from a newer EsyPilot (schema {version}); using it as it is");
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
        let tx = c.unchecked_transaction()?;
        tx.execute_batch(sql)?;
        tx.execute_batch(&format!("PRAGMA user_version = {}", i + 1))?;
        tx.commit()?;
    }
    Ok(())
}

/// The settings, and the names of any that could not be read and went back to their defaults.
pub fn load_settings(c: &Connection) -> (Settings, Vec<String>) {
    let defaults = serde_json::to_value(Settings::default()).expect("settings serialise");
    let mut map = defaults.as_object().expect("settings are an object").clone();
    let mut reset = Vec::new();
    let rows: rusqlite::Result<Vec<(String, String)>> = c
        .prepare("SELECT key, value FROM settings")
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect());
    match rows {
        Ok(rows) => {
            for (key, raw) in rows {
                let Some(default) = map.get(&key) else { continue }; // a setting from a newer version: left alone
                match serde_json::from_str::<Value>(&raw) {
                    Ok(v) if std::mem::discriminant(&v) == std::mem::discriminant(default) => {
                        map.insert(key, v);
                    }
                    _ => reset.push(key),
                }
            }
        }
        Err(e) => {
            warn!("settings could not be read ({e})");
            reset = map.keys().cloned().collect();
        }
    }
    (serde_json::from_value(Value::Object(map)).unwrap_or_default(), reset)
}

pub fn save_settings(c: &Connection, s: &Settings) -> rusqlite::Result<()> {
    let tx = c.unchecked_transaction()?;
    if let Value::Object(map) = serde_json::to_value(s).expect("settings serialise") {
        for (k, v) in map {
            tx.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![k, v.to_string()],
            )?;
        }
    }
    tx.commit()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        migrate(&c).unwrap();
        c
    }

    #[test]
    fn empty_database_gives_defaults() {
        let c = mem();
        assert_eq!(load_settings(&c), (Settings::default(), vec![]));
        let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v as usize, MIGRATIONS.len());
        migrate(&c).unwrap(); // running again changes nothing
    }

    #[test]
    fn saved_settings_come_back() {
        let c = mem();
        let s = Settings { dodo: false, cursor: true, shortcut: "Ctrl+Alt+K".into(), tone: "sky".into(), speak: false };
        save_settings(&c, &s).unwrap();
        save_settings(&c, &s).unwrap(); // the second save updates, not duplicates
        assert_eq!(load_settings(&c), (s, vec![]));
    }

    #[test]
    fn one_bad_value_resets_only_that_setting() {
        let c = mem();
        save_settings(&c, &Settings { dodo: false, cursor: false, shortcut: "Ctrl+Alt+K".into(), tone: "peach".into(), speak: true }).unwrap();
        c.execute("DELETE FROM settings WHERE key = 'tone'", []).unwrap(); // saved by a version before colours: default, not a reset
        c.execute("UPDATE settings SET value = '\"yes\"' WHERE key = 'dodo'", []).unwrap(); // wrong type
        c.execute("UPDATE settings SET value = '{not json' WHERE key = 'cursor'", []).unwrap();
        c.execute("INSERT INTO settings VALUES ('from_a_newer_version', '1')", []).unwrap();
        let (s, reset) = load_settings(&c);
        assert_eq!(s, Settings { dodo: true, cursor: true, shortcut: "Ctrl+Alt+K".into(), tone: "mint".into(), speak: true });
        let mut reset = reset;
        reset.sort();
        assert_eq!(reset, vec!["cursor".to_string(), "dodo".to_string()]);
    }

    #[test]
    fn unreadable_file_is_kept_aside() {
        crate::logs::init(std::env::temp_dir().join("esypilot-test-logs"));
        let dir = std::env::temp_dir().join(format!("esypilot-db-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("esypilot.db");
        std::fs::write(&path, b"this is not a database, it is sixteen-plus bytes of text").unwrap();
        let (c, kept) = open(&path);
        let kept = kept.expect("the damaged file is kept");
        assert!(kept.exists());
        assert_eq!(std::fs::read(&kept).unwrap(), b"this is not a database, it is sixteen-plus bytes of text");
        save_settings(&c, &Settings::default()).unwrap();
        drop(c);
        let (c, kept_again) = open(&path);
        assert!(kept_again.is_none(), "the new database opens cleanly");
        assert_eq!(load_settings(&c).1, Vec::<String>::new());
        drop(c);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
