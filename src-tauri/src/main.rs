#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! The desktop window. It passes commands and events along, and does the few
//! things only a desktop can: file dialogs, opening links, showing a folder.

mod place;

use iveq_app::{App, Asked, Host, Install, Keys, Pick, Progress};
use iveq_store::StoreError;
use iveq_types::{AppError, EventEnvelope, Snapshot};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Sender, channel},
    },
    time::Duration,
};
use tauri::{
    DragDropEvent, Manager, RunEvent, WindowEvent,
    ipc::Channel,
    utils::{config::BundleType, platform::bundle_type},
};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder, FilePath};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_updater::UpdaterExt;

struct Desk(tauri::AppHandle, Sender<bool>);

/// Keeps the computer from falling asleep while told to. The screen may still turn off.
/// Windows ties the request to a thread, so one thread makes and ends all of them.
fn stay_awake() -> Sender<bool> {
    let (send, receive) = channel::<bool>();
    std::thread::spawn(move || {
        let mut held = None;
        for on in receive {
            if !on {
                held = None;
            } else if held.is_none() {
                let mut awake = keepawake::Builder::default();
                awake.idle(true).reason("Translating a book").app_name("iveq").app_reverse_domain("io.iveq.desktop");
                held = awake.create().inspect_err(|e| eprintln!("the computer may fall asleep: {e}")).ok();
            }
        }
    });
    send
}

/// Set while the page asks whether to close. Closing once more does not ask again, so
/// a page that does not answer cannot keep the window open.
#[derive(Default)]
struct Closing(AtomicBool);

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
    fn open_link(&self, url: &str) {
        let _ = tauri_plugin_opener::open_url(url, None::<&str>);
    }
    fn reveal(&self, file: &Path) {
        let _ = tauri_plugin_opener::reveal_item_in_dir(file);
    }
    fn working(&self, on: bool) {
        let _ = self.1.send(on);
    }
    /// Only a packaged copy says what it came as.
    fn can_update(&self) -> bool {
        matches!(
            bundle_type(),
            Some(BundleType::AppImage | BundleType::Deb | BundleType::Rpm | BundleType::Nsis | BundleType::App)
        )
    }
    fn download_update(&self, progress: Progress) -> Asked<Result<Install, String>> {
        let app = self.0.clone();
        Box::pin(async move {
            let said = |e: tauri_plugin_updater::Error| e.to_string();
            let updater = app.updater_builder().timeout(Duration::from_secs(30)).build().map_err(said)?;
            let mut update = updater.check().await.map_err(said)?.ok_or("latest.json names no newer version")?;
            // So that a connection that stalls does not keep the button busy for good.
            update.timeout = Some(Duration::from_secs(30 * 60));
            let mut done = 0;
            let count = |piece: usize, total| {
                done += piece as u64;
                progress(done, total);
            };
            let bytes = update.download(count, || {}).await.map_err(said)?;
            Ok(Box::new(move || {
                place::save(&app);
                match bundle_type() {
                    Some(kind @ (BundleType::Deb | BundleType::Rpm)) => install_the_package(kind, &bytes),
                    _ => update.install(bytes).map_err(said),
                }
            }) as Install)
        })
    }
    /// The new copy starts after this one has let go of its books.
    fn restart(&self) {
        self.0.request_restart();
    }
}

/// The command that installs a `.deb` or `.rpm`. The updater's own way goes on to ask
/// for the password in two more ways when the person cancels, and may wait in a
/// terminal nobody sees. Since RPM 6, its `rpm -U` also refuses a package without an
/// RPM signature. iveq's own signature is checked before.
fn package_install(
    kind: BundleType,
    there: impl Fn(&str) -> bool,
    package: &Path,
) -> impl Iterator<Item = &std::ffi::OsStr> {
    let words: &[&str] = match kind {
        BundleType::Deb => &["apt-get", "install", "-y"],
        _ if there("dnf") => &["dnf", "install", "-y"],
        _ => &["zypper", "--non-interactive", "--no-gpg-checks", "install"],
    };
    words.iter().map(std::ffi::OsStr::new).chain([package.as_os_str()])
}

/// Asks for the password in the system's own window, once.
fn install_the_package(kind: BundleType, bytes: &[u8]) -> Result<(), String> {
    // A folder only this person can write to, so the file cannot be swapped.
    let dir = tempfile::Builder::new().prefix("iveq-update").tempdir().map_err(|e| e.to_string())?;
    // The package managers tell the kind from the ending.
    let package = dir.path().join(if kind == BundleType::Deb { "iveq.deb" } else { "iveq.rpm" });
    std::fs::write(&package, bytes).map_err(|e| e.to_string())?;
    let there = |program: &str| Path::new("/usr/bin").join(program).exists();
    let ran = std::process::Command::new("pkexec").args(package_install(kind, there, &package)).status();
    match ran {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!("installing the package ended with {status}")),
        Err(e) => Err(format!("pkexec could not be run: {e}")),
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

#[tauri::command]
fn close_answer(app: tauri::AppHandle, closing: tauri::State<'_, Closing>, close: bool) {
    if close {
        place::save(&app);
        app.exit(0);
    } else {
        closing.0.store(false, Ordering::SeqCst);
    }
}

#[tauri::command]
fn fullscreen(window: tauri::WebviewWindow, on: bool) {
    let _ = window.set_fullscreen(on);
}

/// The page writes the text, because it knows the language and what happened.
#[tauri::command]
fn notify(app: tauri::AppHandle, title: String, body: String) {
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        eprintln!("no notification: {e}");
    }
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

/// Files that came before the app was ready.
#[derive(Default)]
struct Early(Mutex<Vec<PathBuf>>);

/// The files a copy of iveq was started with. Relative ones are in the folder it was started from.
fn files(args: impl Iterator<Item = OsString>, folder: &Path) -> Vec<PathBuf> {
    args.skip(1).filter(|a| !a.to_string_lossy().starts_with('-')).map(|a| folder.join(a)).collect()
}

/// The page asks for them when it is ready. It never sees where they are.
fn files_came(app: &tauri::AppHandle, files: Vec<PathBuf>) {
    match app.try_state::<App>() {
        Some(core) => core.files_came(files),
        None => app.state::<Early>().0.lock().unwrap().extend(files),
    }
}

fn main() {
    let own_folder = std::env::var_os("IVEQ_DATA").map(PathBuf::from);
    let mut builder = tauri::Builder::default();
    // With a folder of its own, a second copy does no harm.
    if own_folder.is_none() && !selftest() {
        // Has to be the first plugin, so that a second copy ends before it does anything.
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, folder| {
            come_forward(app);
            files_came(app, files(args.into_iter().map(OsString::from), Path::new(&folder)));
        }));
    }
    let started_with =
        if selftest() { vec![] } else { files(std::env::args_os(), &std::env::current_dir().unwrap_or_default()) };
    let app = builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(Closing::default())
        .manage(Early(Mutex::new(started_with)))
        .on_window_event(|window, event| {
            let app = window.app_handle();
            match event {
                WindowEvent::Resized(_) | WindowEvent::Moved(_) => place::moved(app),
                WindowEvent::CloseRequested { .. } => place::save(app),
                _ => {}
            }
            if let WindowEvent::CloseRequested { api, .. } = event
                && !app.state::<Closing>().0.load(Ordering::SeqCst)
                && app.try_state::<App>().is_some_and(|core| core.ask_close())
            {
                app.state::<Closing>().0.store(true, Ordering::SeqCst);
                api.prevent_close();
                come_forward(app);
            }
            if let WindowEvent::DragDrop(drag) = event
                && let Some(core) = app.try_state::<App>()
            {
                match drag {
                    DragDropEvent::Enter { paths, .. } if !paths.is_empty() => core.files_over(true),
                    DragDropEvent::Drop { paths, .. } => {
                        core.files_over(false);
                        core.files_came(paths.clone());
                    }
                    DragDropEvent::Leave => core.files_over(false),
                    _ => {}
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            call,
            subscribe,
            close_answer,
            fullscreen,
            notify,
            selftest,
            selftest_report
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            app.notification().on_action(move |_| come_forward(&handle))?;
            let folder = match own_folder {
                Some(f) => f,
                None => app.path().app_data_dir()?,
            };
            match App::new(folder.clone(), Keys::system(), Desk(app.handle().clone(), stay_awake())) {
                Ok(core) => {
                    core.log_panics();
                    app.manage(core)
                }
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
            let early = std::mem::take(&mut *app.state::<Early>().0.lock().unwrap());
            files_came(app.handle(), early);
            if !selftest() {
                place::restore(app.handle(), &folder);
                app.get_webview_window("main").expect("main window").show()?;
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to start iveq");
    app.run(|app, event| {
        // How a Mac hands over files, also those iveq was started with.
        #[cfg(target_os = "macos")]
        if let RunEvent::Opened { urls } = &event {
            come_forward(app);
            files_came(app, urls.iter().filter_map(|u| u.to_file_path().ok()).collect());
        }
        if let RunEvent::ExitRequested { .. } = event
            && let Some(core) = app.try_state::<App>()
        {
            // Requests in flight are dropped; everything finished is already saved.
            tauri::async_runtime::block_on(core.shutdown());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The updater's own way asks for the password up to three times, and `rpm -U`
    /// refuses iveq's package, which has no RPM signature.
    #[test]
    fn a_package_is_installed_by_the_systems_package_manager() {
        let words = |kind, there: &str| {
            let file = Path::new("/tmp/x/iveq");
            package_install(kind, |program| program == there, file)
                .map(|a| a.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(words(BundleType::Deb, "dnf"), ["apt-get", "install", "-y", "/tmp/x/iveq"]);
        assert_eq!(words(BundleType::Rpm, "dnf"), ["dnf", "install", "-y", "/tmp/x/iveq"]);
        assert_eq!(
            words(BundleType::Rpm, "zypper"),
            ["zypper", "--non-interactive", "--no-gpg-checks", "install", "/tmp/x/iveq"]
        );
    }

    #[test]
    fn arguments_name_files() {
        let named = |args: &[&str]| files(args.iter().map(OsString::from), Path::new("/books"));
        assert_eq!(named(&["iveq"]), Vec::<PathBuf>::new());
        assert_eq!(named(&["iveq", "--flag", "a b.epub"]), [Path::new("/books").join("a b.epub")]);
        #[cfg(unix)]
        assert_eq!(named(&["iveq", "/elsewhere/雨.txt"]), [PathBuf::from("/elsewhere/雨.txt")]);
    }
}
