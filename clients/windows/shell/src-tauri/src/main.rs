// Freefall Windows shell entry point (scaffold).
// Tray, popover supervision of brain+client, overlay and push-to-talk
// land here in phase 1; see ../README.md.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running Freefall shell");
}
