//! The task panel in Dodo's window and the lists of permissions in Settings. The panel can answer, pause and stop a
//! task; it cannot change a setting, a permission or the key.
use crate::agent::{self, Said};
use crate::automation::permits::{self, Grant};
use crate::provider;
use crate::Shared;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

/// Tasks can be sent: only in the test mode with scripted tasks, until real ones come (Milestone 4 plan, step 7).
pub fn tasks_on() -> bool {
    agent::show::FILE.get().is_some()
}

/// Tells the panel and the tray whenever the task changed. It can be called from the keyboard hook's helper thread, so
/// it waits for nothing.
pub fn watch(app: &AppHandle) {
    let app = app.clone();
    agent::on_change(move || {
        let _ = app.emit_to("dodo", "task", ());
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

#[tauri::command]
pub fn task_start(app: AppHandle, request: String, heard: bool) -> Result<(), String> {
    let request = request.trim();
    if !tasks_on() || request.is_empty() {
        return Err("EsyPilot cannot do tasks yet.".into());
    }
    let db = app.state::<Shared>().db.clone();
    agent::show::start(db, request, heard).map(|_| ()).ok_or_else(|| "A task is still running, or this scripted task does not exist.".into())
}

/// `card` is the one the person saw: an answer to an earlier card counts for nothing. False: it came too late.
#[tauri::command]
pub fn task_answer(card: u64, said: String, words: String) -> bool {
    let said = match said.as_str() {
        "yes" => Said::Yes,
        "always" => Said::Always,
        "no" => Said::No,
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

/// The panel's way to the main window or to the provider's page for credits. Async: making a window inside a command
/// that runs on the main thread would hang.
#[tauri::command]
pub async fn panel_open(app: AppHandle, page: String) -> Result<(), String> {
    match page.as_str() {
        "settings" | "key" => {
            crate::open_main_at(&app, &page);
            Ok(())
        }
        "credits" => provider::provider_page("billing".into()),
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
