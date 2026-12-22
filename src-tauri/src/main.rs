#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! M0 shell: hosts the token-editor spike. Real commands arrive with M2.

use iveq_types::TokenIssue;
use tauri::{Manager, ipc::Channel};

#[tauri::command]
fn spike_validate(source: String, text: String) -> Vec<TokenIssue> {
    iveq_types::validate(&source, &text)
}

/// Sends numbered messages so the page can check that none are lost or reordered.
#[tauri::command]
fn spike_stream(count: u32, channel: Channel<u32>) -> Result<(), String> {
    std::thread::spawn(move || (0..count).try_for_each(|i| channel.send(i)));
    Ok(())
}

/// `IVEQ_SELFTEST=1` runs the page's checks, prints them and exits.
#[tauri::command]
fn spike_selftest() -> bool {
    std::env::var_os("IVEQ_SELFTEST").is_some()
}

#[tauri::command]
fn spike_report(app: tauri::AppHandle, report: String, ok: bool) {
    if spike_selftest() {
        println!("{report}");
        app.exit(i32::from(!ok));
    }
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![spike_validate, spike_stream, spike_selftest, spike_report])
        .setup(|app| {
            if !spike_selftest() {
                app.get_webview_window("main").expect("main window").show()?;
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("failed to start iveq");
}
