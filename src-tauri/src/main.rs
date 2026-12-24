#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! The desktop window. It passes commands and events along, and does the few
//! things only a desktop can: file dialogs, opening links, showing a folder.

use iveq_app::{App, Asked, Host, Keys, Pick};
use iveq_store::StoreError;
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

/// Brings the window to the front when iveq is started a second time.
fn come_forward(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn main() {
    let own_folder = std::env::var_os("IVEQ_DATA").map(PathBuf::from);
    let mut builder = tauri::Builder::default();
    // With a folder of its own, a second copy does no harm.
    if own_folder.is_none() && !selftest() {
        // Has to be the first plugin, so that a second copy ends before it does anything.
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| come_forward(app)));
    }
    let app = builder
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![call, subscribe, selftest, selftest_report])
        .setup(|app| {
            let folder = match own_folder {
                Some(f) => f,
                None => app.path().app_data_dir()?,
            };
            match App::new(folder, Keys::system(), Desk(app.handle().clone())) {
                Ok(core) => app.manage(core),
                // Only if the plugin did not notice the other copy. The window stays hidden.
                Err(e @ StoreError::InUse) => {
                    eprintln!("{e}");
                    let handle = app.handle().clone();
                    if selftest() {
                        handle.exit(1);
                    } else {
                        let words = "iveq is already open.\niveq 已经打开。";
                        app.dialog().message(words).title("iveq").show(move |_| handle.exit(1));
                    }
                    return Ok(());
                }
                Err(e) => return Err(e.into()),
            };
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
