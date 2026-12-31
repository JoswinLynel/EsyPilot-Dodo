//! The AI provider card's side of the core: saving a key, choosing a model, the connection test. The key itself passes
//! through `save_key` once, on its way in; a window can never read it back (D-041).
use crate::agent::mind::Mind;
use crate::gateway::check::{self, Step};
use crate::gateway::keys::{self, Secret};
use crate::gateway::{Error, Kind, Model, Provider, Service, Usage};
use crate::{logs, Shared};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::watch;

/// The one provider offered so far. OpenAI joins when there is a key to test it with (D-040).
const SERVICE: Service = Service::Gemini;
/// Who that sends the person's text to, as the cards say it.
pub const COMPANY: &str = "Google";

/// The provider in use, as permissions are kept for it.
pub fn id() -> &'static str {
    SERVICE.id()
}
/// Google's own choice for everyday tools and tasks (its "Choosing a model" page, 25 December 2026).
const RECOMMENDED: &str = "gemini-3.8-flash"; // the owner's choice, to keep costs low
const KEYS_PAGE: &str = "https://aistudio.google.com/api-keys";
const BILLING_PAGE: &str = "https://aistudio.google.com/billing";

/// What is known about the saved key. The key is not here: it is in Windows Credential Manager.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    saved: String,
    models: Vec<Model>,
    model: String,
    /// The chosen model has passed the test with this key, so tasks may use it.
    ready: bool,
    test: Option<Test>,
}

/// The last connection test.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Test {
    /// Local "2026-12-25 14:20".
    at: String,
    key: bool,
    answers: bool,
    tool: bool,
    problem: Option<Kind>,
}

#[derive(Default)]
pub struct Live {
    row: Option<Row>,
    /// The step under way, "check" or "test"; nothing else may change the key or the model meanwhile.
    busy: Option<&'static str>,
    stop: Option<watch::Sender<bool>>,
    /// Why the last key given was not saved.
    refused: Option<Kind>,
}

/// What the main window sees.
#[derive(Serialize, Clone)]
pub struct View {
    saved: Option<String>,
    models: Vec<Model>,
    model: Option<String>,
    recommended: &'static str,
    ready: bool,
    test: Option<Test>,
    busy: Option<&'static str>,
    refused: Option<Kind>,
    #[serde(flatten)]
    month: Month,
}

/// What was used this month: tokens, `cached` being the part of `sent` the provider had kept from before, and how many
/// requests are missing from them because they ended before it counted.
#[derive(Serialize, Clone, Default, Debug, PartialEq)]
pub struct Month {
    pub sent: u64,
    pub received: u64,
    pub cached: u64,
    pub uncounted: u64,
}

pub fn load(db: &Connection) -> Live {
    let row = read(db).unwrap_or_else(|e| {
        warn!("the AI provider could not be read ({e})");
        None
    });
    // The key may have been removed in Windows' own Credential Manager.
    let row = row.filter(|_| match keys::load(SERVICE.id(), &address()) {
        Ok(key) => key.is_some(),
        Err(e) => {
            warn!("Windows Credential Manager could not be read ({})", e.code());
            false
        }
    });
    Live { row, ..Live::default() }
}

fn read(db: &Connection) -> rusqlite::Result<Option<Row>> {
    db.query_row("SELECT saved, models, model, ready, test FROM provider WHERE service = ?1", [SERVICE.id()], |r| {
        let json = |i| r.get::<_, String>(i);
        Ok(Row {
            saved: r.get(0)?,
            models: serde_json::from_str(&json(1)?).unwrap_or_default(),
            model: r.get(2)?,
            ready: r.get(3)?,
            test: serde_json::from_str(&json(4)?).unwrap_or_default(),
        })
    })
    .optional()
}

fn write(db: &Connection, r: &Row) -> rusqlite::Result<()> {
    let json = |v: serde_json::Result<String>| v.expect("plain data serialises");
    db.execute(
        "INSERT OR REPLACE INTO provider (service, saved, models, model, ready, test) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![SERVICE.id(), r.saved, json(serde_json::to_string(&r.models)), r.model, r.ready, json(serde_json::to_string(&r.test))],
    )?;
    Ok(())
}

/// Tokens per day and model, for the card's monthly total and later the Insights page.
pub fn count(db: &Connection, day: &str, model: &str, u: Usage) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO usage (day, service, model, requests, sent, received, cached, uncounted) VALUES (?1, ?2, ?3, 1, ?4, ?5, ?6, ?7)
         ON CONFLICT DO UPDATE SET requests = requests + 1, sent = sent + excluded.sent, received = received + excluded.received, cached = cached + excluded.cached,
           uncounted = uncounted + excluded.uncounted",
        params![day, SERVICE.id(), model, u.input as i64, u.output as i64, u.cache_read as i64, u == Usage::default()],
    )?;
    Ok(())
}

pub fn month(db: &Connection, day: &str) -> rusqlite::Result<Month> {
    let sql = "SELECT TOTAL(sent), TOTAL(received), TOTAL(cached), TOTAL(uncounted) FROM usage WHERE service = ?1 AND day LIKE ?2";
    db.query_row(sql, params![SERVICE.id(), format!("{}%", &day[..8])], |r| {
        let n = |i| r.get::<_, f64>(i).map(|n| n as u64);
        Ok(Month { sent: n(0)?, received: n(1)?, cached: n(2)?, uncounted: n(3)? })
    })
}

/// Every request made through it is counted, however it ends.
/// shortcut: one cut off by EsyPilot itself closing is not, add a row when it starts if that proves common.
fn connect(app: &AppHandle, address: &str, key: Secret) -> Result<Provider, Error> {
    Provider::new(SERVICE, address, key, counter(app))
}

fn counter(app: &AppHandle) -> impl Fn(&str, Usage) + Send + Sync + 'static {
    let app = app.clone();
    move |model, u| {
        if let Err(e) = count(&app.state::<Shared>().db.lock().unwrap(), &logs::today(), model, u) {
            warn!("tokens could not be counted: {e}");
        }
    }
}

/// Whether tasks can be sent: "ready", or what is missing, "key" or "test".
pub fn ready(app: &AppHandle) -> &'static str {
    match &app.state::<Shared>().provider.lock().unwrap().row {
        None => "key",
        Some(r) if !r.ready => "test",
        Some(_) => "ready",
    }
}

/// The chosen model for one task, with the person's key. `mail`: Gmail is connected.
pub fn mind(app: &AppHandle, request: &str, mail: bool) -> Result<Mind, String> {
    let model = app.state::<Shared>().provider.lock().unwrap().row.as_ref().filter(|r| r.ready).map(|r| r.model.clone()).ok_or("Finish the AI setup in Settings first.")?;
    let at = address();
    let key = keys::load(SERVICE.id(), &at).map_err(|e| {
        warn!("Windows Credential Manager could not be read ({})", e.code());
        "Windows could not read the key. Try again."
    })?;
    let key = key.ok_or("The key is no longer in Windows Credential Manager. Add it again in Settings.")?;
    // Low is measured on this model only (D-057); others keep their own setting.
    let effort = (model == RECOMMENDED).then_some("low");
    Mind::new(SERVICE, &at, key, &model, effort, mail, request, counter(app)).map_err(|e| e.to_string())
}

/// Google's address, or a test server on this PC. That needs a run with its own data folder, whose keys are apart from
/// the person's (`keys::prefix`), so a real key never goes there.
pub fn address() -> String {
    test_server("ESYPILOT_TEST_PROVIDER").unwrap_or_else(|| SERVICE.address().into())
}

/// The test server named in this environment variable, if this run may use one.
pub fn test_server(variable: &str) -> Option<String> {
    test_address(std::env::var_os("ESYPILOT_DATA_DIR").is_some(), std::env::var(variable).ok())
}

fn test_address(own_data: bool, address: Option<String>) -> Option<String> {
    address.filter(|a| own_data && crate::gateway::is_this_pc(a))
}

fn view(app: &AppHandle) -> View {
    let s = app.state::<Shared>();
    let month = month(&s.db.lock().unwrap(), &logs::today()).unwrap_or_default();
    let live = s.provider.lock().unwrap();
    let row = live.row.as_ref();
    View {
        saved: row.map(|r| r.saved.clone()),
        models: row.map(|r| r.models.clone()).unwrap_or_default(),
        model: row.map(|r| r.model.clone()),
        recommended: RECOMMENDED,
        ready: row.is_some_and(|r| r.ready),
        test: row.and_then(|r| r.test.clone()),
        busy: live.busy,
        refused: live.refused,
        month,
    }
}

fn show(app: &AppHandle) -> View {
    let v = view(app);
    let _ = app.emit_to("main", "provider", &v);
    let _ = app.emit_to("dodo", "settings", crate::app_state_of(app)); // whether the panel can send tasks
    v
}

/// Changes the saved row in the database and in memory, or in neither.
fn change(app: &AppHandle, f: impl FnOnce(&mut Row)) -> Result<(), String> {
    let s = app.state::<Shared>();
    let db = s.db.lock().unwrap();
    let mut live = s.provider.lock().unwrap();
    let mut row = live.row.clone().ok_or("There is no key saved.")?;
    f(&mut row);
    write(&db, &row).map_err(|e| format!("This could not be saved: {e}"))?;
    live.row = Some(row);
    Ok(())
}

/// Marks a step as under way, so that two cannot run at once. The step ends when this is dropped, however it ends.
struct Busy<'a>(&'a AppHandle);

impl<'a> Busy<'a> {
    fn start(app: &'a AppHandle, what: &'static str) -> Result<(Self, watch::Receiver<bool>), String> {
        if crate::agent::running() {
            return Err("A task is using the key and the model. Stop it first, or wait until it has ended.".into());
        }
        let s = app.state::<Shared>();
        let mut live = s.provider.lock().unwrap();
        if live.busy.is_some() {
            return Err("EsyPilot is still talking to Google. Wait a moment, or stop it.".into());
        }
        let (tx, rx) = watch::channel(false);
        live.busy = Some(what);
        live.stop = Some(tx);
        Ok((Busy(app), rx))
    }
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        let s = self.0.state::<Shared>();
        let mut live = s.provider.lock().unwrap();
        live.busy = None;
        live.stop = None;
    }
}

#[tauri::command]
pub fn provider_state(app: AppHandle) -> View {
    view(&app)
}

/// Asks Google whether it knows the key (free, no tokens) and saves it only if it does.
#[tauri::command]
pub async fn provider_save_key(app: AppHandle, key: String) -> Result<View, String> {
    let key = Secret::new(key).ok_or("That is not a whole key. Copy it again and paste all of it.")?;
    let (busy, stop) = Busy::start(&app, "check")?;
    app.state::<Shared>().provider.lock().unwrap().refused = None;
    show(&app);
    let at = address();
    // The provider keeps the key only while it is asked; saving needs it afterwards.
    let (p, models) = match connect(&app, &at, key) {
        Ok(p) => {
            let m = p.models(stop).await;
            (Some(p), m)
        }
        Err(e) => (None, Err(e)),
    };
    let result = match (p, models) {
        (Some(p), Ok(models)) if !models.is_empty() => save(&app, &at, &p.into_key(), models),
        (_, r) => {
            let kind = r.err().map_or(Kind::ModelUnavailable, |e| {
                info!("{} key not saved: {:?} ({})", SERVICE.id(), e.kind, e.detail);
                e.kind
            });
            app.state::<Shared>().provider.lock().unwrap().refused = (kind != Kind::Stopped).then_some(kind);
            Ok(())
        }
    };
    drop(busy);
    let v = show(&app);
    result.map(|()| v)
}

fn save(app: &AppHandle, address: &str, key: &Secret, models: Vec<Model>) -> Result<(), String> {
    let s = app.state::<Shared>();
    let db = s.db.lock().unwrap();
    let mut live = s.provider.lock().unwrap();
    let has = |id: &str| models.iter().any(|m| m.id == id);
    let model = match &live.row {
        Some(r) if has(&r.model) => r.model.clone(),
        _ if has(RECOMMENDED) => RECOMMENDED.into(),
        _ => models[0].id.clone(),
    };
    let row = Row { saved: logs::today(), models, model, ready: false, test: None };
    let failed = |e: String| {
        warn!("{} key could not be saved: {e}", SERVICE.id());
        "Windows could not save the key, so EsyPilot did not keep it. Try again.".to_string()
    };
    let tx = db.unchecked_transaction().map_err(|e| failed(e.to_string()))?;
    write(&tx, &row).map_err(|e| failed(e.to_string()))?;
    keys::save(SERVICE.id(), address, key).map_err(|e| failed(e.code().to_string()))?;
    if let Err(e) = tx.commit() {
        if live.row.is_none() {
            let _ = keys::remove(SERVICE.id()); // never a key that no screen shows
        }
        return Err(failed(e.to_string()));
    }
    info!("{} key saved, {} models", SERVICE.id(), row.models.len());
    live.row = Some(row);
    Ok(())
}

#[tauri::command]
pub fn provider_remove_key(app: AppHandle) -> Result<View, String> {
    let (busy, _) = Busy::start(&app, "remove")?;
    keys::remove(SERVICE.id()).map_err(|e| {
        warn!("{} key could not be removed: {}", SERVICE.id(), e.code());
        "Windows could not remove the key. Try again, or remove it in Windows Credential Manager under EsyPilot.".to_string()
    })?;
    {
        let s = app.state::<Shared>();
        // The key is gone, so the row means nothing even if this fails: `load` checks for the key first.
        if let Err(e) = s.db.lock().unwrap().execute("DELETE FROM provider WHERE service = ?1", [SERVICE.id()]) {
            warn!("the provider's row could not be deleted: {e}");
        }
        let mut live = s.provider.lock().unwrap();
        live.row = None;
        live.refused = None;
    }
    info!("{} key removed", SERVICE.id());
    drop(busy);
    Ok(show(&app))
}

/// Another model has not been tested, so tasks wait until it has.
#[tauri::command]
pub fn provider_set_model(app: AppHandle, model: String) -> Result<View, String> {
    let (busy, _) = Busy::start(&app, "model")?;
    let known = app.state::<Shared>().provider.lock().unwrap().row.as_ref().is_some_and(|r| r.models.iter().any(|m| m.id == model));
    if !known {
        return Err("This model is not in your account's list.".into());
    }
    change(&app, |r| {
        if r.model != model {
            r.model = model;
            r.ready = false;
            r.test = None;
        }
    })?;
    drop(busy);
    Ok(show(&app))
}

/// Whether the saved key works, the chosen model answers, and it can use a tool. Costs two short requests.
#[tauri::command]
pub async fn provider_test(app: AppHandle) -> Result<View, String> {
    let (busy, stop) = Busy::start(&app, "test")?;
    let s = app.state::<Shared>();
    let row = s.provider.lock().unwrap().row.clone().ok_or("There is no key saved.")?;
    let (before, model) = (row.test, row.model);
    let (_, time) = logs::now();
    let mut test = Test { at: format!("{} {}", logs::today(), &time[..5]), key: false, answers: false, tool: false, problem: None };
    let progress = |t: &Test| {
        if let Some(r) = s.provider.lock().unwrap().row.as_mut() {
            r.test = Some(t.clone());
        }
        show(&app);
    };
    progress(&test);
    let at = address();
    let key = keys::load(SERVICE.id(), &at).map_err(|e| {
        warn!("Windows Credential Manager could not be read ({})", e.code());
        "Windows could not read the key. Try again.".to_string()
    });
    let result = match key {
        Err(e) => {
            put_back(&app, before);
            return Err(e);
        }
        Ok(None) => {
            put_back(&app, before);
            return Err("The key is no longer in Windows Credential Manager. Paste it again with Replace key.".into());
        }
        Ok(Some(key)) => async {
            let p = connect(&app, &at, key)?;
            let models = p.models(stop.clone()).await?; // free; also brings new models into the list
            test.key = true;
            if let Some(r) = s.provider.lock().unwrap().row.as_mut() {
                r.models = models;
            }
            progress(&test);
            let step = |step| {
                match step {
                    Step::Answers => test.answers = true,
                    Step::UsesTool => test.tool = true,
                }
                progress(&test);
            };
            check::probe(&p, &model, &code_word(), step, stop).await
        }
        .await,
    };
    match result {
        Err(e) if e.kind == Kind::Stopped => put_back(&app, before),
        r => {
            test.problem = r.err().map(|e| e.kind);
            info!("{} {model}: tested, key {}, answers {}, tool {}, {:?}", SERVICE.id(), test.key, test.answers, test.tool, test.problem);
            finish(&app, test)?;
        }
    }
    drop(busy);
    Ok(show(&app))
}

fn put_back(app: &AppHandle, before: Option<Test>) {
    if let Some(r) = app.state::<Shared>().provider.lock().unwrap().row.as_mut() {
        r.test = before;
    }
}

/// Problems that pass by themselves say nothing about the key or the model: they are shown, not kept.
fn passing(k: Kind) -> bool {
    matches!(k, Kind::Network | Kind::Silent | Kind::Busy)
}

fn finish(app: &AppHandle, test: Test) -> Result<(), String> {
    if test.problem.is_some_and(passing) {
        put_back(app, Some(test));
        return Ok(());
    }
    change(app, |r| {
        r.ready = still_ready(r.ready, &test);
        r.test = Some(test);
    })
}

/// Running out of credit or reaching a limit does not undo an earlier pass; a key, account or model that fails does.
fn still_ready(was: bool, t: &Test) -> bool {
    match t.problem {
        None => t.tool,
        Some(Kind::NoCredit | Kind::Limit) => was,
        Some(_) => false,
    }
}

/// A word nobody can guess, for the test's tool to return. It is not a secret.
fn code_word() -> String {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    format!("moss-{:06}", n / 1000)
}

/// Ends the check or test under way; its connection closes at once.
#[tauri::command]
pub fn provider_stop(app: AppHandle) {
    if let Some(stop) = &app.state::<Shared>().provider.lock().unwrap().stop {
        let _ = stop.send(true);
    }
}

/// Opens one of the provider's own pages in the person's browser. The window names the page, never an address.
#[tauri::command]
pub fn provider_page(page: String) -> Result<(), String> {
    let url = match page.as_str() {
        "keys" => KEYS_PAGE,
        "billing" => BILLING_PAGE,
        _ => return Err("EsyPilot does not know this page.".into()),
    };
    if browse(url) { Ok(()) } else { Err(format!("Windows could not open your browser. The page is {url}")) }
}

/// Opens an address in the person's browser. Only for addresses EsyPilot made itself.
pub fn browse(url: &str) -> bool {
    use windows::core::{w, HSTRING};
    use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL) }.0 as usize > 32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::storage::migrate(&c).unwrap();
        c
    }

    fn row() -> Row {
        let m = Model { id: "gemini-helium".into(), name: "Gemini Helium".into(), context: Some(1), max_output: None };
        let test = Test { at: "2026-12-25 14:20".into(), key: true, answers: true, tool: false, problem: Some(Kind::NoCredit) };
        Row { saved: "2026-12-25".into(), models: vec![m], model: "gemini-helium".into(), ready: true, test: Some(test) }
    }

    #[test]
    fn a_saved_provider_comes_back_and_counts_only_with_its_key() {
        let db = db();
        assert_eq!(read(&db).unwrap(), None);
        write(&db, &row()).unwrap();
        write(&db, &Row { test: None, ..row() }).unwrap();
        assert_eq!(read(&db).unwrap(), Some(Row { test: None, ..row() }));
        write(&db, &row()).unwrap();
        assert_eq!(read(&db).unwrap(), Some(row()));
        assert!(load(&db).row.is_none(), "a row whose key is gone from Credential Manager must not look saved");
    }

    #[test]
    fn tokens_add_up_per_month() {
        let db = db();
        let u = |input, output, cache_read| Usage { input, output, cache_read, cache_write: 0 };
        for (day, model, x) in [
            ("2026-12-24", "gemini-helium", u(100, 10, 60)),
            ("2026-12-25", "gemini-helium", u(20, 2, 0)),
            ("2026-12-25", "gemini-3.8-flash", u(3, 1, 0)),
            ("2026-12-25", "gemini-helium", Usage::default()),
            ("2026-12-25", "gemini-helium", Usage::default()),
            ("2026-11-30", "gemini-helium", u(9000, 900, 9)),
        ] {
            count(&db, day, model, x).unwrap();
        }
        assert_eq!(month(&db, "2026-12-31").unwrap(), Month { sent: 123, received: 13, cached: 60, uncounted: 2 });
        assert_eq!(month(&db, "2027-01-01").unwrap(), Month::default());
        let row = "SELECT requests, uncounted FROM usage WHERE day = '2026-12-25' AND model = 'gemini-helium'";
        assert_eq!(db.query_row(row, [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))).unwrap(), (3, 2));
    }

    #[test]
    fn a_test_server_needs_its_own_data_folder_and_this_pc() {
        let a = |own, at: &str| test_address(own, Some(at.into()));
        assert_eq!(a(true, "http://127.0.0.1:9").as_deref(), Some("http://127.0.0.1:9"));
        assert_eq!(a(false, "http://127.0.0.1:9"), None, "the person's own key could go to it");
        assert_eq!(a(true, "https://example.com"), None);
        assert_eq!(test_address(true, None), None);
    }

    #[test]
    fn only_a_pass_makes_ready_and_only_a_real_failure_undoes_it() {
        let t = |tool, problem| Test { at: String::new(), key: true, answers: true, tool, problem };
        for (was, test, want) in [
            (false, t(true, None), true),
            (true, t(false, None), false),
            (true, t(false, Some(Kind::NoCredit)), true),
            (false, t(false, Some(Kind::NoCredit)), false),
            (true, t(false, Some(Kind::Key)), false),
            (true, t(false, Some(Kind::ModelUnavailable)), false),
        ] {
            assert_eq!(still_ready(was, &test), want, "{test:?}");
        }
    }
}
