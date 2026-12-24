//! Files from outside: dropped on the window, or opened with iveq in a file manager.
//! The window hands over paths. The page learns only the name, and asks to open it.

use crate::{App, Fail};
use iveq_types::*;
use std::path::{Path, PathBuf};

pub(crate) struct Waiting {
    path: PathBuf,
    file: WaitingFile,
}

fn is_copy(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("iveq"))
}

fn problem(path: &Path) -> Option<&'static str> {
    let ending = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    if !path.exists() {
        Some("This file was not found.")
    } else if path.is_dir() || !["epub", "txt", "text", "html", "htm", "xhtml", "iveq"].contains(&ending.as_str()) {
        Some("iveq opens EPUB, TXT and HTML files, and books copied from iveq.")
    } else {
        None
    }
}

impl App {
    /// Files were dropped on the window or opened with iveq. Changes nothing until the
    /// page asks for the file.
    pub fn files_came(&self, paths: Vec<PathBuf>) {
        let (path, file) = match paths.as_slice() {
            [] => return,
            [path] => {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                (path.clone(), WaitingFile { name, problem: problem(path).map(Into::into) })
            }
            _ => {
                let problem = "iveq opens one file at a time. Please choose just one.";
                (PathBuf::new(), WaitingFile { name: String::new(), problem: Some(problem.into()) })
            }
        };
        *self.s.waiting.lock().unwrap() = Some(Waiting { path, file: file.clone() });
        self.send(None, AppEvent::FileWaiting { file });
    }

    /// Files are being held over the window, or no longer.
    pub fn files_over(&self, over: bool) {
        self.send(None, AppEvent::FileOver { over });
    }

    pub(crate) fn waiting_file(&self) -> Option<WaitingFile> {
        self.s.waiting.lock().unwrap().as_ref().map(|w| w.file.clone())
    }

    /// Reads the waiting novel for the import preview, or puts the waiting copy on the shelf.
    pub(crate) async fn file_open(&self) -> Result<OpenedFile, Fail> {
        let waiting = self.s.waiting.lock().unwrap().take();
        let path = waiting.ok_or_else(|| Fail::new(ErrorCode::NotFound, "Please choose the file again."))?.path;
        Ok(if is_copy(&path) {
            OpenedFile::Book { id: self.shelve_copy(path).await? }
        } else {
            OpenedFile::Novel { preview: self.preview_file(path).await? }
        })
    }

    pub(crate) fn file_decline(&self) {
        *self.s.waiting.lock().unwrap() = None;
    }
}
