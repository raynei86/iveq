//! A short list of errors, kept on this computer to help with reports. It says what
//! failed and how, never with which book, words, files or keys: messages can quote
//! those, so they are left out.

use crate::App;
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};

const MOST: u64 = 64 * 1024;

pub(crate) struct Log {
    path: PathBuf,
    turn: Mutex<()>,
}

/// What an error says about itself without quoting anything.
pub(crate) fn sqlite(e: &iveq_store::StoreError) -> String {
    use iveq_store::StoreError as E;
    match e {
        E::Sqlite(e) => format!("sqlite {:?}", e.sqlite_error().map(|e| e.extended_code)),
        E::Io(e) => io(e),
        E::Corrupt(_) => "corrupt".into(),
        _ => String::new(),
    }
}

pub(crate) fn io(e: &std::io::Error) -> String {
    format!("io {:?} {:?}", e.kind(), e.raw_os_error())
}

impl Log {
    pub(crate) fn new(folder: &Path) -> Self {
        Self { path: folder.join("errors.log"), turn: Mutex::default() }
    }

    pub(crate) fn add(&self, what: &str) {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        let now = jiff::Timestamp::now().strftime("%Y-%m-%d %H:%M:%SZ");
        let line = format!("{now} {} {what}\n", env!("CARGO_PKG_VERSION"));
        // Without a log everything else still works.
        let _ = self.write(&line);
    }

    fn write(&self, line: &str) -> std::io::Result<()> {
        if std::fs::metadata(&self.path).is_ok_and(|m| m.len() > MOST) {
            let old = self.read();
            let half = old.lines().skip(old.lines().count() / 2);
            std::fs::write(&self.path, half.flat_map(|l| [l, "\n"]).collect::<String>())?;
        }
        std::fs::OpenOptions::new().create(true).append(true).open(&self.path)?.write_all(line.as_bytes())
    }

    pub(crate) fn read(&self) -> String {
        std::fs::read(&self.path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
    }
}

impl App {
    /// The latest errors, newest last.
    pub(crate) fn log_read(&self) -> String {
        let all = self.s.log.read();
        let lines: Vec<&str> = all.lines().collect();
        lines[lines.len().saturating_sub(200)..].join("\n")
    }

    /// An error in the page. It passes only the kind of error and places in iveq's own
    /// code, and nothing else can get through.
    pub(crate) fn log_page(&self, kind: String, places: Vec<String>) {
        let plain = |s: &str| s.len() < 60 && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-:".contains(c));
        if !plain(&kind) || !(kind.ends_with("Error") || kind.ends_with("Exception")) {
            return;
        }
        let place = |s: &&String| plain(s) && s.contains(".js:");
        let places: Vec<&str> = places.iter().filter(place).take(5).map(String::as_str).collect();
        self.s.log.add(&format!("page {kind} {}", places.join(" ")));
    }

    /// Also writes down where the app itself fails, but not its message.
    pub fn log_panics(&self) {
        let (app, before) = (self.clone(), std::panic::take_hook());
        std::panic::set_hook(Box::new(move |p| {
            if let Some(at) = p.location() {
                let file = at.file().replace('\\', "/");
                // The folder of whoever built it says nothing.
                let short: Vec<&str> = file.rsplit('/').take(4).collect();
                let short: Vec<&str> = short.into_iter().rev().collect();
                app.s.log.add(&format!("panic {}:{}", short.join("/"), at.line()));
            }
            before(p);
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_stays_small_and_keeps_the_latest() {
        let dir = tempfile::tempdir().unwrap();
        let log = Log::new(dir.path());
        for n in 0..3000 {
            log.add(&format!("error {n:05}"));
        }
        let text = log.read();
        assert!(text.len() as u64 <= MOST + 100);
        assert!(text.ends_with("error 02999\n") && text.lines().all(|l| l.contains(" error 0")));
        assert!(text.lines().count() > 500);
    }
}
