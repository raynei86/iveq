//! Developer tool: the real app core behind a local web page, for testing the UI
//! in an ordinary browser. Never part of a release.
//!
//! cargo run -p iveq-app --example dev-bridge -- PORT DATA_DIR UI_DIR OPEN_FILE SAVE_DIR [DELAY_MS]
//!
//! It also starts a stand-in provider on PORT+1 (key `good`, `bad` or `broke`) and
//! small stand-in downloads for local models on PORT+2. Needs the fake-engine example.

#[path = "../tests/support/mod.rs"]
mod support;

use iveq_app::{App, Asked, Host, Install, Keys, Outside, Pick, Progress};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use support::{read, respond, serve};
use tokio::io::AsyncWriteExt;

struct Desk {
    open: PathBuf,
    save: PathBuf,
}

impl Host for Desk {
    fn pick_open(&self, what: Pick) -> Asked {
        let p = match what {
            Pick::Model => self.open.with_extension("gguf"),
            Pick::Glossary => self.open.with_extension("json"),
            Pick::Project => self.open.with_extension("iveq"),
            Pick::Novel => self.open.clone(),
        };
        Box::pin(async { Some(p) })
    }
    /// Every file named after the novel and "earlier", such as `novel-earlier-1.txt`.
    fn pick_volumes(&self) -> Asked<Vec<PathBuf>> {
        let start = format!("{}-earlier", self.open.file_stem().unwrap().to_string_lossy());
        let files = std::fs::read_dir(self.open.parent().unwrap()).unwrap().map(|f| f.unwrap());
        let found = files.filter(|f| f.file_name().to_string_lossy().starts_with(&start)).map(|f| f.path()).collect();
        Box::pin(async { found })
    }
    fn pick_save(&self, name: String) -> Asked {
        let p = self.save.join(name);
        Box::pin(async { Some(p) })
    }
    fn open_link(&self, url: &str) {
        println!("link {url}");
    }
    fn reveal(&self, file: &Path) {
        println!("reveal {}", file.display());
    }
    /// IVEQ_INSTALL=ok, fail (to download) or broken (to install): a stand-in updater.
    fn can_update(&self) -> bool {
        std::env::var_os("IVEQ_INSTALL").is_some()
    }
    fn download_update(&self, progress: Progress) -> Asked<Result<Install, String>> {
        Box::pin(async move {
            if std::env::var("IVEQ_INSTALL").is_ok_and(|v| v == "fail") {
                return Err("a stand-in failure".to_string());
            }
            // Slow enough to be seen.
            for done in [50, 100] {
                progress(done, Some(100));
                tokio::time::sleep(Duration::from_millis(1500)).await;
            }
            Ok(Box::new(|| {
                // As long as it takes to type a password.
                std::thread::sleep(Duration::from_millis(1500));
                if std::env::var("IVEQ_INSTALL").is_ok_and(|v| v == "broken") {
                    return Err("a stand-in failure".to_string());
                }
                println!("install");
                Ok(())
            }) as Install)
        })
    }
    fn restart(&self) {
        println!("restart");
    }
}

#[tokio::main]
async fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let port: u16 = a[0].parse().unwrap();
    let delay = a.get(5).map_or(0, |d| d.parse().unwrap());
    let provider = support::provider(port + 1, Duration::from_millis(delay)).await;
    let desk = Desk { open: PathBuf::from(&a[3]), save: PathBuf::from(&a[4]) };
    // IVEQ_REAL_MODELS=1 uses the real engine and models instead of the stand-ins.
    let catalog = match std::env::var_os("IVEQ_REAL_MODELS") {
        Some(_) => iveq_app::catalog::Catalog::official(),
        None => support::local_catalog(port + 2).await,
    };
    // IVEQ_BUSY=1 makes it a Tuesday morning in China, when DeepSeek charges double.
    let clock = match std::env::var_os("IVEQ_BUSY") {
        Some(_) => || "2026-12-22T02:00:00Z".parse().unwrap(),
        None => jiff::Timestamp::now,
    };
    // IVEQ_UPDATE=1 offers a newer version.
    let releases = std::env::var_os("IVEQ_UPDATE").map(|_| provider.replace("/v1", "/release"));
    let app =
        App::with(PathBuf::from(&a[1]), Keys::session_only(), desk, Outside { catalog, clock, releases }).unwrap();
    let ui = Arc::new(PathBuf::from(&a[2]));
    let (events, _) = tokio::sync::broadcast::channel::<String>(4096);
    let snapshot = Arc::new(Mutex::new(()));
    let origin = format!("http://127.0.0.1:{port}");
    let page = serve(port, move |mut s| {
        let (app, ui, events, snapshot, origin) =
            (app.clone(), ui.clone(), events.clone(), snapshot.clone(), origin.clone());
        async move {
            let Some(r) = read(&mut s).await else { return };
            let path = r.head.split(' ').nth(1).unwrap_or("/").to_string();
            // Other web pages open in the same browser must not reach the bridge.
            let from = r.head.lines().find_map(|l| l.to_lowercase().strip_prefix("origin: ").map(str::to_string));
            if from.is_some_and(|o| o != origin) {
                return respond(&mut s, 403, "", b"").await;
            }
            match path.as_str() {
                "/call" => {
                    let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
                    let (status, body) = match app.call(v["name"].as_str().unwrap(), v["args"].clone()).await {
                        Ok(v) => (200, v.to_string()),
                        Err(e) => (400, serde_json::to_string(&e).unwrap()),
                    };
                    respond(&mut s, status, "content-type: application/json\r\n", body.as_bytes()).await;
                }
                // What the close button of the window does.
                "/close" => respond(&mut s, 200, "", app.ask_close().to_string().as_bytes()).await,
                // What dropping files on the window does, or opening them with iveq.
                "/files" => {
                    app.files_came(serde_json::from_slice(&r.body).unwrap());
                    respond(&mut s, 200, "", b"").await;
                }
                "/over" => {
                    app.files_over(r.body == b"true");
                    respond(&mut s, 200, "", b"").await;
                }
                "/events" => {
                    let mut listen = events.subscribe();
                    let first = {
                        let _one_at_a_time = snapshot.lock().unwrap();
                        let send = events.clone();
                        app.subscribe(move |e| drop(send.send(serde_json::to_string(&e).unwrap()))).unwrap()
                    };
                    let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-store\r\n\r\n";
                    let first = format!("{head}event: snapshot\ndata: {}\n\n", serde_json::to_string(&first).unwrap());
                    let _ = s.write_all(first.as_bytes()).await;
                    while let Ok(e) = listen.recv().await {
                        if s.write_all(format!("data: {e}\n\n").as_bytes()).await.is_err() {
                            return;
                        }
                    }
                }
                p => {
                    let p = if p == "/" { "index.html" } else { p.trim_start_matches('/') };
                    let kind = match p.rsplit('.').next() {
                        Some("html") => "text/html",
                        Some("js") => "text/javascript",
                        Some("css") => "text/css",
                        _ => "application/octet-stream",
                    };
                    match std::fs::read(ui.join(p)).ok().filter(|_| !p.contains("..")) {
                        Some(b) => respond(&mut s, 200, &format!("content-type: {kind}\r\n"), &b).await,
                        None => respond(&mut s, 404, "", b"").await,
                    }
                }
            }
        }
    })
    .await;
    println!("page {page}\nprovider {provider}");
    std::future::pending::<()>().await;
}
