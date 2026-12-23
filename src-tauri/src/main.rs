#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! The desktop window. It passes commands and events along, and does the few
//! things only a desktop can: file dialogs, opening links, showing a folder.

use iveq_app::{App, Asked, Host, Keys, Pick};
use iveq_types::{AppError, EventEnvelope, Snapshot};
use std::path::{Path, PathBuf};
use tauri::{Manager, RunEvent, ipc::Channel};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder, FilePath};

struct Desk(tauri::AppHandle);

impl Desk {
    fn dialog(&self) -> FileDialogBuilder<tauri::Wry> {
        let dialog = self.0.dialog().file();
        match self.0.get_webview_window("main") {
            Some(w) => dialog.set_parent(&w),
            None => dialog,
        }
    }
}

const NOVELS: &[&str] = &["epub", "txt", "html", "htm", "xhtml"];

fn chosen(ask: impl FnOnce(Box<dyn FnOnce(Option<FilePath>) + Send>)) -> Asked {
    let (send, receive) = tokio::sync::oneshot::channel();
    ask(Box::new(move |p| drop(send.send(p))));
    Box::pin(async { receive.await.ok()??.into_path().ok() })
}

impl Host for Desk {
    fn pick_open(&self, what: Pick) -> Asked {
        let dialog = match what {
            Pick::Novel => self.dialog().add_filter("EPUB, TXT, HTML", NOVELS),
            Pick::Project => self.dialog().add_filter("iveq", &["iveq"]),
            Pick::Glossary => self.dialog().add_filter("JSON", &["json"]),
            Pick::Model => self.dialog().add_filter("GGUF", &["gguf"]),
        };
        chosen(|done| dialog.pick_file(done))
    }
    fn pick_volumes(&self) -> Asked<Vec<PathBuf>> {
        let dialog = self.dialog().add_filter("EPUB, TXT, HTML", NOVELS);
        let (send, receive) = tokio::sync::oneshot::channel();
        dialog.pick_files(move |p| drop(send.send(p)));
        Box::pin(async {
            let files = receive.await.ok().flatten().unwrap_or_default();
            files.into_iter().filter_map(|f| f.into_path().ok()).collect()
        })
    }
    fn pick_save(&self, suggested: String) -> Asked {
        let ending = suggested.rsplit('.').next().unwrap_or_default().to_string();
        let dialog = self.dialog().add_filter(ending.to_uppercase(), &[&ending]).set_file_name(suggested);
        chosen(|done| dialog.save_file(done))
    }
    fn open_link(&self, url: &'static str) {
        let _ = tauri_plugin_opener::open_url(url, None::<&str>);
    }
    fn reveal(&self, file: &Path) {
        let _ = tauri_plugin_opener::reveal_item_in_dir(file);
    }
}

#[tauri::command]
async fn call(
    app: tauri::State<'_, App>,
    name: String,
    args: serde_json::Value,
) -> Result<serde_json::Value, AppError> {
    app.call(&name, args).await
}

#[tauri::command]
fn subscribe(app: tauri::State<'_, App>, channel: Channel<EventEnvelope>) -> Result<Snapshot, AppError> {
    app.subscribe(move |e| drop(channel.send(e)))
}

/// `IVEQ_SELFTEST=1` runs the page's own checks, prints them and exits.
#[tauri::command]
fn selftest() -> bool {
    std::env::var_os("IVEQ_SELFTEST").is_some()
}

#[tauri::command]
fn selftest_report(app: tauri::AppHandle, report: String, ok: bool) {
    if selftest() {
        println!("{report}");
        app.exit(i32::from(!ok));
    }
}

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![call, subscribe, selftest, selftest_report])
        .setup(|app| {
            let folder = match std::env::var_os("IVEQ_DATA") {
                Some(f) => PathBuf::from(f),
                None => app.path().app_data_dir()?,
            };
            app.manage(App::new(folder, Keys::system(), Desk(app.handle().clone()))?);
            if !selftest() {
                app.get_webview_window("main").expect("main window").show()?;
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to start iveq");
    app.run(|app, event| {
        if let RunEvent::ExitRequested { .. } = event
            && let Some(core) = app.try_state::<App>()
        {
            // Requests in flight are dropped; everything finished is already saved.
            tauri::async_runtime::block_on(core.shutdown());
        }
    });
}
