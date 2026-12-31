//! The task panel in Dodo's window and the lists of permissions in Settings. The panel can answer, pause and stop a
//! task; it cannot change a setting, a permission or the key.
use crate::agent::quick::Quick;
use crate::agent::tools::Desk;
use crate::agent::{self, Said, State};
use crate::automation::permits::{self, Grant};
use crate::provider;
use crate::Shared;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

/// As in the panel's field.
const LONGEST: usize = 4000;

/// The test mode with scripted tasks.
pub fn scripted() -> bool {
    agent::show::FILE.get().is_some()
}

/// Whether tasks can be sent: "ready", or what is missing in Settings, "key" or "test".
pub fn tasks(app: &AppHandle) -> &'static str {
    if scripted() { "ready" } else { provider::ready(app) }
}

/// Tells the panel and the tray whenever the task changed. It can be called from the keyboard hook's helper thread, so
/// it waits for nothing.
pub fn watch(app: &AppHandle) {
    let app = app.clone();
    agent::on_change(move || {
        let _ = app.emit_to("dodo", "task", ());
        crate::speech::say::follow(&app);
        // The pointer stays with its last control while EsyPilot works or a card waits, and leaves when it lets go.
        let busy = agent::shown().is_some_and(|c| !matches!(c.view().state, State::Question | State::Paused) && !c.view().state.ended());
        if let Some(c) = app.state::<Shared>().cursor.as_ref().filter(|_| !busy) {
            c.hide();
        }
        let h = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Some(stop) = h.state::<Shared>().stop_menu.lock().unwrap().as_ref() {
                let _ = stop.set_enabled(agent::running());
            }
        });
    });
}

/// The running task, or the last one until the person has closed it.
#[tauri::command]
pub fn task_view() -> Option<Value> {
    agent::shown().map(|c| c.json())
}

/// Async: reading the key and preparing the connection must not hold up the windows.
#[tauri::command]
pub async fn task_start(app: AppHandle, request: String, heard: bool) -> Result<(), String> {
    begin(&app, &request, heard)
}

/// Starts a task from words that were typed or, if `heard`, spoken.
pub fn begin(app: &AppHandle, request: &str, heard: bool) -> Result<(), String> {
    let request = request.trim();
    if request.is_empty() || request.chars().count() > LONGEST {
        return Err(format!("A request can have 1 to {LONGEST} characters."));
    }
    let db = app.state::<Shared>().db.clone();
    if scripted() {
        return agent::show::start(db, request, heard).map(|_| ()).ok_or_else(|| "A task is still running, or this scripted task does not exist.".into());
    }
    let post = crate::gmail::settings::post(app);
    let brain = Quick::new(request, Box::new(provider::mind(app, request, post.is_ok())?));
    let desk = Desk::new(db.clone(), provider::id(), provider::COMPANY).with_post(post);
    agent::start(db, request, heard, Box::new(brain), Box::new(desk), agent::LIMITS).map(|_| ()).ok_or_else(|| "A task is still running, or EsyPilot could not save this one.".into())
}

/// `card` is the one the person saw: an answer to an earlier card counts for nothing. False: it came too late.
#[tauri::command]
pub fn task_answer(card: u64, said: String, words: String) -> bool {
    let said = match said.as_str() {
        "yes" => Said::Yes,
        "always" => Said::Always,
        "no" => Said::No,
        "pick" => match words.parse() {
            Ok(n) => Said::Pick(n),
            Err(_) => return false,
        },
        "words" if !words.trim().is_empty() => Said::Words(words.trim().into()),
        _ => return false,
    };
    agent::shown().is_some_and(|c| c.answer(card, said))
}

#[tauri::command]
pub fn task_pause() {
    if let Some(c) = agent::shown() {
        c.pause();
    }
}

#[tauri::command]
pub fn task_stop() -> bool {
    agent::stop_current()
}

/// The person has seen how the last task ended.
#[tauri::command]
pub fn task_dismiss() {
    agent::dismiss();
}

/// The panel's way to the main window, to the provider's page for credits or to Gmail. Async: making a window inside a command
/// that runs on the main thread would hang.
#[tauri::command]
pub async fn panel_open(app: AppHandle, page: String) -> Result<(), String> {
    match page.as_str() {
        "settings" | "key" | "email" => {
            crate::open_main_at(&app, &page);
            Ok(())
        }
        "credits" => provider::provider_page("billing".into()),
        "gmail" => crate::gmail::settings::gmail_page(app, "mail".into()),
        _ => Err("EsyPilot does not know this page.".into()),
    }
}

/// What the person allowed for good, for the provider in use (D-046). Main window only, as is removing it.
#[tauri::command]
pub fn permits_list(app: AppHandle) -> Result<Vec<Grant>, String> {
    permits::list(&app.state::<Shared>().db.lock().unwrap(), provider::id()).map_err(|e| format!("The list could not be read: {e}"))
}

/// A running task asks again from its next step on.
#[tauri::command]
pub fn permits_remove(app: AppHandle, kind: String, id: String) -> Result<Vec<Grant>, String> {
    permits::remove(&app.state::<Shared>().db.lock().unwrap(), provider::id(), &kind, &id).map_err(|e| format!("It could not be removed: {e}"))?;
    info!("a permission was removed in Settings ({kind})"); // not which one: a path can be private
    permits_list(app)
}
