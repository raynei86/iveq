//! Runs a language model on this computer: gets the engine and a suitable model,
//! starts the engine when it is needed, and makes sure it never outlives the app.

pub mod catalog;
mod fetch;
pub mod hardware;
mod server;

use catalog::{Catalog, Download, Model};
use hardware::Hardware;
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio_util::sync::CancellationToken;

#[derive(Debug, thiserror::Error)]
pub enum LocalError {
    #[error("the download stopped: {0}")]
    Offline(String),
    #[error("the downloaded file is damaged. Please try again.")]
    Damaged,
    #[error("stopped")]
    Stopped,
    #[error("there is not enough free disk space: {0} GB more is needed")]
    DiskFull(u64),
    #[error("this kind of computer is not supported")]
    Unsupported,
    #[error("the model has not been downloaded")]
    NotReady,
    #[error("the model could not start: {0}")]
    Start(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Where the running engine listens. The key is new for every start.
#[derive(Debug, Clone, PartialEq)]
pub struct Address {
    pub url: String,
    pub key: String,
}

pub struct Local {
    folder: PathBuf,
    pub catalog: Catalog,
    http: reqwest::Client,
    server: tokio::sync::Mutex<Option<server::Server>>,
}

/// A model file the user already has. It is used where it is, never copied.
const OWN: &str = "file:";

pub fn own_id(path: &Path) -> String {
    format!("{OWN}{}", path.display())
}

pub fn own_file(id: &str) -> Option<&Path> {
    id.strip_prefix(OWN).map(Path::new)
}

/// The usual format for local models starts with these letters.
pub fn is_model_file(path: &Path) -> bool {
    use std::io::Read;
    let mut start = [0; 4];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut start)).is_ok() && &start == b"GGUF"
}

/// Windows refuses to move a folder while its virus scanner still reads the new files.
fn move_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut tries = 0;
    loop {
        match std::fs::rename(from, to) {
            Err(e) if cfg!(windows) && e.kind() == std::io::ErrorKind::PermissionDenied && tries < 50 => tries += 1,
            r => return r,
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

impl Local {
    pub fn new(folder: PathBuf, catalog: Catalog) -> Self {
        Self { folder, catalog, http: fetch::client(), server: Default::default() }
    }

    fn engine_folder(&self) -> PathBuf {
        self.folder.join(format!("engine-{}", self.catalog.engine_version))
    }

    fn model_file(&self, m: &Model) -> PathBuf {
        self.folder.join("models").join(format!("{}.gguf", m.id))
    }

    pub fn engine_ready(&self) -> bool {
        self.program().is_some()
    }

    fn program(&self) -> Option<PathBuf> {
        let name = format!("llama-server{}", std::env::consts::EXE_SUFFIX);
        let folder = self.engine_folder();
        let inside = std::fs::read_dir(&folder).ok()?.flatten().map(|e| e.path());
        std::iter::once(folder).chain(inside).map(|f| f.join(&name)).find(|p| p.is_file())
    }

    /// Files get their final name only after their checksum was right.
    pub fn has(&self, m: &Model) -> bool {
        std::fs::metadata(self.model_file(m)).is_ok_and(|f| f.len() == m.file.size)
    }

    pub fn model(&self, id: &str) -> Option<&Model> {
        self.catalog.models.iter().find(|m| m.id == id)
    }

    pub fn free_disk(&self) -> u64 {
        // Unknown counts as enough: a full disk is still reported while writing.
        let Ok(disks) = sysinfo::Disks::new_with_refreshed_list() else { return u64::MAX };
        let folder = self.folder.canonicalize().unwrap_or_else(|_| self.folder.clone());
        // Windows adds a prefix that disk names do not have.
        let folder = PathBuf::from(folder.to_string_lossy().trim_start_matches(r"\\?\"));
        let holds = disks.iter().filter(|d| folder.starts_with(d.mount_point()));
        holds.max_by_key(|d| d.mount_point().as_os_str().len()).map_or(u64::MAX, |d| d.available_space())
    }

    async fn get(
        &self,
        d: &Download,
        to: &Path,
        stop: &CancellationToken,
        progress: &(dyn Fn(u64) + Send + Sync),
    ) -> Result<(), LocalError> {
        std::fs::create_dir_all(to.parent().expect("has a parent"))?;
        let have = std::fs::metadata(to.with_extension("part")).map_or(0, |m| m.len());
        // Keep some room for the books themselves.
        let needed = d.size.saturating_sub(have) + 500_000_000;
        let free = self.free_disk();
        if free < needed {
            return Err(LocalError::DiskFull((needed - free).div_ceil(1_000_000_000)));
        }
        fetch::fetch(&self.http, d, to, stop, progress).await
    }

    pub async fn install_engine(
        &self,
        stop: &CancellationToken,
        progress: &(dyn Fn(u64) + Send + Sync),
    ) -> Result<(), LocalError> {
        let d = self.catalog.engine.as_ref().ok_or(LocalError::Unsupported)?;
        if self.engine_ready() {
            return Ok(());
        }
        let zipped = d.url.ends_with(".zip");
        let archive = self.folder.join("engine.download");
        self.get(d, &archive, stop, progress).await?;
        let (folder, target) = (self.folder.clone(), self.engine_folder());
        tokio::task::spawn_blocking(move || {
            // Unpacked aside and moved, so a half-unpacked engine is never used.
            let aside = tempfile::tempdir_in(&folder)?;
            let file = std::fs::File::open(&archive)?;
            if zipped {
                zip::ZipArchive::new(file)
                    .and_then(|mut z| z.extract(aside.path()))
                    .map_err(|e| LocalError::Start(e.to_string()))?;
            } else {
                tar::Archive::new(flate2::read::GzDecoder::new(file)).unpack(aside.path())?;
            }
            for old in std::fs::read_dir(&folder)?.flatten() {
                if old.file_name().to_string_lossy().starts_with("engine-") {
                    std::fs::remove_dir_all(old.path())?;
                }
            }
            move_folder(&aside.keep(), &target)?;
            std::fs::remove_file(archive)?;
            Ok(())
        })
        .await
        .expect("no panic")
    }

    pub async fn install_model(
        &self,
        m: &Model,
        stop: &CancellationToken,
        progress: &(dyn Fn(u64) + Send + Sync),
    ) -> Result<(), LocalError> {
        if self.has(m) { Ok(()) } else { self.get(&m.file, &self.model_file(m), stop, progress).await }
    }

    pub fn remove_model(&self, m: &Model) -> Result<(), LocalError> {
        let file = self.model_file(m);
        for f in [file.with_extension("part"), file] {
            match std::fs::remove_file(f) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        Ok(())
    }

    /// Needs the engine, because the engine finds the graphics card.
    pub async fn hardware(&self) -> Result<Hardware, LocalError> {
        let program = self.program().ok_or(LocalError::NotReady)?;
        let mut c = server::command(&program);
        c.arg("--list-devices").stdout(Stdio::piped()).stderr(Stdio::null());
        let run = server::spawn(&mut c).await?.wait_with_output();
        let listing = match tokio::time::timeout(Duration::from_secs(40), run).await {
            Ok(Ok(o)) => String::from_utf8_lossy(&o.stdout).into_owned(),
            Ok(Err(e)) => return Err(LocalError::Start(e.to_string())),
            // A graphics driver that hangs is no use; the processor still is.
            Err(_) => String::new(),
        };
        let memory_mib = sysinfo::System::new().map_or(0, |mut s| {
            s.refresh_memory();
            s.total_memory() >> 20
        });
        Ok(Hardware { gpu: hardware::best_gpu(&listing), memory_mib })
    }

    /// Starts the engine with this model, or returns the one already running.
    pub async fn start(&self, id: &str) -> Result<Address, LocalError> {
        let file = match own_file(id) {
            Some(path) => path.is_file().then(|| path.to_path_buf()),
            None => self.model(id).filter(|m| self.has(m)).map(|m| self.model_file(m)),
        };
        let file = file.ok_or(LocalError::NotReady)?;
        let program = self.program().ok_or(LocalError::NotReady)?;
        let mut slot = self.server.lock().await;
        if let Some(s) = slot.as_mut().filter(|s| s.model == id)
            && s.is_running()
        {
            return Ok(s.address.clone());
        }
        if let Some(old) = slot.take() {
            old.stop().await;
        }
        let s = server::Server::start(&program, &file, id, &self.folder.join("engine.log")).await?;
        let address = s.address.clone();
        *slot = Some(s);
        Ok(address)
    }

    pub async fn stop(&self) {
        if let Some(s) = self.server.lock().await.take() {
            s.stop().await;
        }
    }
}
