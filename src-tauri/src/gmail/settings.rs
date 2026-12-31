//! The Email card's side of the core: signing in, checking, the name under emails, disconnecting. The two codes pass
//! through `gmail_connect` once, on their way in; a window can never read them back (D-041).
use super::account::{self, sign_in, Account, Client};
use super::{visible, Google, Problem};
use crate::agent::email::Post;
use crate::agent::Help;
use crate::{provider, Shared};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::watch;

const SETUP_PAGE: &str = "https://console.cloud.google.com/auth/overview/personal?apis=ws,wsmcp,tasksmcp&clientType=desktop&isAgent=true";
const CLIENTS_PAGE: &str = "https://console.cloud.google.com/auth/clients";
const MAIL_PAGE: &str = "https://mail.google.com/";
const CONNECTIONS_PAGE: &str = "https://myaccount.google.com/connections";

/// What is remembered between runs. The sign-in itself is in Windows Credential Manager.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
struct Kept {
    address: Option<String>,
    /// Goes under each email; empty for none.
    name: String,
    contacts: bool,
    /// Google has said that the sign-in is no longer good.
    ended: bool,
}

#[derive(Default)]
pub struct Live {
    kept: Kept,
    account: Option<Arc<Account>>,
    /// The two codes are saved.
    codes: bool,
    /// The step under way: "browser", "finish" or "leave".
    busy: Option<&'static str>,
    stop: Option<watch::Sender<bool>>,
    /// Google's sign-in page while EsyPilot waits for it, to open it again.
    page: Option<String>,
    problem: Option<Problem>,
    /// Disconnected here, but Google could not be told.
    left: bool,
}

/// What the main window sees.
#[derive(Serialize, Clone)]
pub struct View {
    address: Option<String>,
    name: String,
    contacts: bool,
    ended: bool,
    signed: bool,
    codes: bool,
    busy: Option<&'static str>,
    problem: Option<Problem>,
    said: Option<String>,
    left: bool,
}

/// Google, or a stand-in on this PC for a run with its own data folder (see `provider::address`).
pub(super) fn google() -> Google {
    match provider::test_server("ESYPILOT_TEST_GOOGLE") {
        Some(at) => Google { signin: format!("{at}/auth"), tokens: at.clone(), mail: format!("{at}/gmail"), people: format!("{at}/people"), ..Google::real() },
        None => Google::real(),
    }
}

/// Reads what is on this PC. Google is asked nothing until the card is opened or an email is written.
pub fn load(db: &Connection) -> Live {
    let kept = read(db).unwrap_or_else(|e| {
        warn!("the Gmail settings could not be read ({e})");
        Kept::default()
    });
    let g = google();
    let account = account::load(&g).unwrap_or(None).map(Arc::new);
    // The sign-in may have been removed in Windows' own Credential Manager.
    let kept = if account.is_some() { kept } else { Kept { name: kept.name, ..Kept::default() } };
    Live { kept, account, codes: matches!(account::load_client(&g), Ok(Some(_))), ..Live::default() }
}

fn read(db: &Connection) -> rusqlite::Result<Kept> {
    let raw: Option<String> = db.query_row("SELECT value FROM settings WHERE key = 'gmail'", [], |r| r.get(0)).optional()?;
    Ok(raw.and_then(|r| serde_json::from_str(&r).ok()).unwrap_or_default())
}

fn write(db: &Connection, k: &Kept) -> rusqlite::Result<()> {
    let raw = serde_json::to_string(k).expect("plain data serialises");
    db.execute("INSERT OR REPLACE INTO settings (key, value) VALUES ('gmail', ?1)", [raw]).map(|_| ())
}

fn view(app: &AppHandle) -> View {
    let s = app.state::<Shared>();
    let l = s.gmail.lock().unwrap();
    View {
        address: l.kept.address.clone(),
        name: l.kept.name.clone(),
        contacts: l.kept.contacts,
        ended: l.kept.ended,
        signed: l.account.is_some(),
        codes: l.codes,
        busy: l.busy,
        problem: l.problem,
        said: l.problem.map(|p| p.to_string()),
        left: l.left,
    }
}

fn show(app: &AppHandle) -> View {
    let v = view(app);
    let _ = app.emit_to("main", "gmail", &v);
    v
}

/// Changes what is known, in memory and on the disk.
fn change(app: &AppHandle, f: impl FnOnce(&mut Live)) -> Result<(), String> {
    let s = app.state::<Shared>();
    let db = s.db.lock().unwrap();
    let mut live = s.gmail.lock().unwrap();
    f(&mut live);
    write(&db, &live.kept).map_err(|e| {
        warn!("the Gmail settings could not be saved: {e}");
        format!("This could not be saved: {e}")
    })
}

/// What a task needs to write emails, or what the person has to do in Settings first. The account cannot change while a
/// task runs (`Busy::start`).
pub fn post(app: &AppHandle) -> Result<Post, Help> {
    let s = app.state::<Shared>();
    let l = s.gmail.lock().unwrap();
    let (a, from) = l.account.clone().zip(l.kept.address.clone()).ok_or(Help::Connect)?;
    if l.kept.ended {
        return Err(Help::SignIn);
    }
    let app = app.clone();
    Ok(Post::new(a, from, l.kept.name.clone(), move |p| {
        // The Email card says it too, and the next task need not ask Google to know.
        let _ = change(&app, |l| {
            l.kept.ended |= matches!(p, Problem::SignIn | Problem::Codes);
            l.problem = Some(p);
        });
        show(&app);
    }))
}

/// Marks a step as under way, so that two cannot run at once. The step ends when this is dropped, however it ends.
struct Busy<'a>(&'a AppHandle);

impl<'a> Busy<'a> {
    fn start(app: &'a AppHandle, what: &'static str) -> Result<(Self, watch::Receiver<bool>), String> {
        if crate::agent::running() {
            return Err("A task is running. Stop it first, or wait until it has ended.".into());
        }
        let s = app.state::<Shared>();
        let mut l = s.gmail.lock().unwrap();
        if l.busy.is_some() {
            return Err("EsyPilot is still talking to Google. Wait a moment, or stop it.".into());
        }
        let (tx, rx) = watch::channel(false);
        *l = Live { busy: Some(what), stop: Some(tx), problem: None, left: false, ..std::mem::take(&mut *l) };
        Ok((Busy(app), rx))
    }
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        let s = self.0.state::<Shared>();
        let mut l = s.gmail.lock().unwrap();
        *l = Live { busy: None, stop: None, page: None, ..std::mem::take(&mut *l) };
    }
}

/// These pass by themselves and say nothing about the sign-in.
fn passing(p: Problem) -> bool {
    matches!(p, Problem::Offline | Problem::Silent | Problem::Busy | Problem::Limit)
}

/// Asks Google whether the sign-in still works, and its contacts server whether it answers, and remembers that.
async fn look(app: &AppHandle) {
    let Some(a) = app.state::<Shared>().gmail.lock().unwrap().account.clone() else { return };
    let (allowed, problem) = match a.check().await {
        // The name is nobody's; it is only about whether Google answers.
        Ok(true) => (Some(true), a.find("EsyPilot").await.err()),
        Ok(false) => (Some(false), None),
        Err(p) => (None, Some(p)),
    };
    let _ = change(app, |l| {
        if !l.account.as_ref().is_some_and(|b| Arc::ptr_eq(&a, b)) {
            return; // signed in anew or disconnected meanwhile
        }
        l.kept.address = a.address().or(l.kept.address.take());
        l.kept.contacts = allowed.unwrap_or(l.kept.contacts);
        l.kept.ended = match problem {
            Some(Problem::SignIn | Problem::Codes) => true,
            Some(p) if passing(p) => l.kept.ended,
            _ => false,
        };
        l.problem = problem.filter(|p| !passing(*p) || l.kept.address.is_none());
    });
}

#[tauri::command]
pub fn gmail_state(app: AppHandle) -> View {
    view(&app)
}

/// Asked by the card when it opens, and by "Try again".
#[tauri::command]
pub async fn gmail_check(app: AppHandle) -> View {
    if app.state::<Shared>().gmail.lock().unwrap().busy.is_none() {
        look(&app).await;
    }
    show(&app)
}

/// Opens Google's page in the person's browser and waits for them there, up to five minutes. Without codes it uses the
/// saved ones.
#[tauri::command]
pub async fn gmail_connect(app: AppHandle, id: Option<String>, secret: Option<String>) -> Result<View, String> {
    let g = google();
    let client = match id.zip(secret) {
        Some((id, secret)) => Client::new(id, secret).ok_or("These are not the two codes. The client ID ends in .apps.googleusercontent.com, and the secret goes in the second field.")?,
        None => account::load_client(&g).map_err(|p| p.to_string())?.ok_or("Paste the two codes first.")?,
    };
    let (busy, stop) = Busy::start(&app, "browser")?;
    let s = app.state::<Shared>();
    let open = |page: &str| {
        s.gmail.lock().unwrap().page = Some(page.into());
        show(&app);
        browse(&g, page)
    };
    let result = sign_in(&g, client, open, stop).await;
    let codes = matches!(account::load_client(&g), Ok(Some(_)));
    let mut saved = Ok(());
    match result {
        Ok(a) => {
            let mut before = None;
            saved = change(&app, |l| {
                let address = a.address();
                before = l.account.replace(Arc::new(a)).filter(|_| l.kept.address != address);
                l.kept = Kept { address, ended: false, ..std::mem::take(&mut l.kept) };
                (l.codes, l.busy, l.page) = (codes, Some("finish"), None);
            });
            show(&app);
            // Another account than before: its pass would stay good at Google with nobody to use it. For the same
            // account that must not be done, because Google cancels both.
            if let Some(b) = before {
                b.cancel().await;
            }
            look(&app).await;
        }
        Err(p) => {
            let was = {
                let mut l = s.gmail.lock().unwrap();
                l.codes = codes;
                l.account.is_some()
            };
            if was {
                look(&app).await; // what happened on Google's page may have ended the earlier sign-in
            }
            s.gmail.lock().unwrap().problem = Some(p).filter(|p| *p != Problem::Stopped);
        }
    }
    drop(busy);
    let v = show(&app);
    saved.map(|()| v)
}

#[tauri::command]
pub fn gmail_stop(app: AppHandle) {
    if let Some(stop) = &app.state::<Shared>().gmail.lock().unwrap().stop {
        let _ = stop.send(true);
    }
}

/// The name under each email.
#[tauri::command]
pub fn gmail_name(app: AppHandle, name: String) -> Result<View, String> {
    let name = clean(&name);
    change(&app, |l| l.kept.name = name)?;
    Ok(show(&app))
}

fn clean(name: &str) -> String {
    visible(name).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(100).collect()
}

/// Has Google cancel the sign-in and deletes it here. The two codes stay for the next time (D-071).
#[tauri::command]
pub async fn gmail_disconnect(app: AppHandle) -> Result<View, String> {
    let (busy, _) = Busy::start(&app, "leave")?;
    show(&app);
    let account = app.state::<Shared>().gmail.lock().unwrap().account.clone();
    let told = match account {
        Some(a) => a.disconnect().await.map_err(|_| "Windows could not delete the sign-in. Try again, or remove it in Windows Credential Manager under EsyPilot.")?,
        None => true,
    };
    let saved = change(&app, |l| {
        l.account = None;
        l.kept = Kept { name: std::mem::take(&mut l.kept.name), ..Kept::default() };
        l.left = !told;
    });
    drop(busy);
    let v = show(&app);
    saved.map(|()| v)
}

/// Opens one of Google's pages in the person's browser. The window names the page, never an address.
#[tauri::command]
pub fn gmail_page(app: AppHandle, page: String) -> Result<(), String> {
    let url = match page.as_str() {
        "setup" => SETUP_PAGE.to_string(),
        "clients" => CLIENTS_PAGE.into(),
        "connections" => CONNECTIONS_PAGE.into(),
        "mail" => MAIL_PAGE.into(), // shortcut: the browser's own account, which may be another one; name it once that confuses somebody
        "signin" => app.state::<Shared>().gmail.lock().unwrap().page.clone().ok_or("EsyPilot is no longer waiting for this page.")?,
        _ => return Err("EsyPilot does not know this page.".into()),
    };
    // The sign-in address is not shown: it is long and good only once.
    let shown = if page == "signin" { String::new() } else { format!(" The page is {url}") };
    if browse(&google(), &url) { Ok(()) } else { Err(format!("Windows could not open your browser.{shown}")) }
}

/// A test's stand-in is told about the page instead of a real browser.
fn browse(g: &Google, url: &str) -> bool {
    use std::io::{Read, Write};
    if !crate::gateway::is_this_pc(&g.tokens) {
        return provider::browse(url);
    }
    let told = || -> Option<()> {
        let at = reqwest::Url::parse_with_params(&format!("{}/opened", g.tokens), [("u", url)]).ok()?;
        let mut c = std::net::TcpStream::connect((at.host_str()?, at.port()?)).ok()?;
        write!(c, "GET {}?{} HTTP/1.1\r\nhost: this-pc\r\nconnection: close\r\n\r\n", at.path(), at.query()?).ok()?;
        c.read_to_end(&mut Vec::new()).ok().map(|_| ())
    };
    told().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_remembered_lives_beside_the_settings_without_disturbing_them() {
        let db = Connection::open_in_memory().unwrap();
        crate::storage::migrate(&db).unwrap();
        assert_eq!(read(&db).unwrap(), Kept::default());
        let kept = Kept { address: Some("a@example.com".into()), name: "Sam".into(), contacts: true, ended: false };
        write(&db, &Kept::default()).unwrap();
        write(&db, &kept).unwrap();
        let (settings, reset) = crate::storage::load_settings(&db);
        assert!(reset.is_empty());
        crate::storage::save_settings(&db, &settings).unwrap();
        assert_eq!(read(&db).unwrap(), kept);
        // Without the sign-in in Credential Manager nobody is connected; the name stays.
        assert_eq!(load(&db).kept, Kept { name: "Sam".into(), ..Kept::default() });
        db.execute("UPDATE settings SET value = 'x' WHERE key = 'gmail'", []).unwrap();
        assert_eq!(read(&db).unwrap(), Kept::default());
        assert_eq!(clean("  Sam\r\nBcc: x\u{202e} "), "Sam Bcc: x");
    }
}
