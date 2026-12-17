// Freefall Windows shell: tray, popover window, brain supervision,
// credential-manager key storage, push-to-talk shortcut.
// Built on Windows with `npm run tauri build`; see ../README.md.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    Manager, State,
};

struct Brain(Mutex<Option<Child>>);

fn http_get(addr: &str, path: &str) -> Result<String, String> {
    let mut s = TcpStream::connect(addr).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(3))).ok();
    write!(s, "GET {path} HTTP/1.0\r\nHost: localhost\r\n\r\n")
        .map_err(|e| e.to_string())?;
    let mut out = String::new();
    s.read_to_string(&mut out).map_err(|e| e.to_string())?;
    Ok(out.split("\r\n\r\n").nth(1).unwrap_or("").to_string())
}

/// Planner-agent status (Muse route) for the popover/doctor.
#[tauri::command]
fn agent_status(addr: String) -> Result<String, String> {
    http_get(&addr, "/muse/status")
}

/// Store a provider key in Windows Credential Manager (Freefall/<vendor>).
/// The key goes from the settings field to the vault only; it is never
/// logged, persisted in web storage, or sent anywhere by the shell.
#[tauri::command]
fn store_key(vendor: String, key: String) -> Result<(), String> {
    keyring::Entry::new(&format!("Freefall/{vendor}"), "api-key")
        .map_err(|e| e.to_string())?
        .set_password(&key)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn key_present(vendor: String) -> bool {
    keyring::Entry::new(&format!("Freefall/{vendor}"), "api-key")
        .and_then(|e| e.get_password())
        .is_ok()
}

#[tauri::command]
fn delete_key(vendor: String) -> Result<(), String> {
    keyring::Entry::new(&format!("Freefall/{vendor}"), "api-key")
        .map_err(|e| e.to_string())?
        .delete_credential()
        .map_err(|e| e.to_string())
}

/// Start the bundled brain (supervision: one child, killed on exit).
#[tauri::command]
fn brain_start(state: State<Brain>, exe_dir: String) -> Result<(), String> {
    let mut slot = state.0.lock().unwrap();
    if slot.as_mut().map(|c| c.try_wait().ok().flatten().is_none()) == Some(true) {
        return Ok(());
    }
    let child = Command::new(format!("{exe_dir}\\freefall-brain.cmd"))
        .spawn()
        .map_err(|e| e.to_string())?;
    *slot = Some(child);
    Ok(())
}

#[tauri::command]
fn brain_stop(state: State<Brain>) {
    if let Some(mut c) = state.0.lock().unwrap().take() {
        let _ = c.kill();
    }
}

fn main() {
    tauri::Builder::default()
        .manage(Brain(Mutex::new(None)))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .invoke_handler(tauri::generate_handler![
            agent_status,
            store_key,
            key_present,
            delete_key,
            brain_start,
            brain_stop
        ])
        .setup(|app| {
            let show = MenuItem::with_id(app, "show", "Open Freefall", true, None::<&str>)?;
            let stop = MenuItem::with_id(app, "stop", "Stop task (Esc twice)", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &stop, &quit])?;
            TrayIconBuilder::new()
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let tauri::tray::TrayIconEvent::Click {
                        button: tauri::tray::MouseButton::Left,
                        button_state: tauri::tray::MouseButtonState::Up,
                        ..
                    } = event
                    {
                        if let Some(w) = tray.app_handle().get_webview_window("main") {
                            if w.is_visible().unwrap_or(false) {
                                let _ = w.hide();
                            } else {
                                let _ = w.show();
                                let _ = w.set_focus();
                            }
                        }
                    }
                })
                .build(app)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Freefall shell");
}
