// Listing the commands makes Tauri check them against each window's capability file (src-tauri/capabilities):
// a command a window's file does not allow is refused for that window.
const COMMANDS: &[&str] = &[
    "app_state",
    "save_settings",
    "cursor_demo",
    "dodo_layout",
    "provider_state",
    "provider_save_key",
    "provider_remove_key",
    "provider_set_model",
    "provider_test",
    "provider_stop",
    "provider_page",
    "gmail_state",
    "gmail_check",
    "gmail_connect",
    "gmail_stop",
    "gmail_name",
    "gmail_disconnect",
    "gmail_page",
    "task_view",
    "task_start",
    "task_answer",
    "task_pause",
    "task_stop",
    "task_dismiss",
    "panel_open",
    "permits_list",
    "permits_remove",
];

fn main() {
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)))
        .expect("tauri build step failed");
}
