use crate::{StoreError, open_project};
use rusqlite::{Connection, OpenFlags, Transaction, TransactionBehavior};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use tokio::sync::oneshot;

type Job = Box<dyn FnOnce(&mut Connection) + Send>;

/// One book. All writes go through a single thread, so a job and a person editing
/// at the same time can never interleave inside a transaction.
#[derive(Clone)]
pub struct Store {
    inner: Arc<Inner>,
}

struct Inner {
    path: PathBuf,
    jobs: Mutex<Option<mpsc::Sender<Job>>>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    readers: Mutex<Vec<Connection>>,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        let mut db = open_project(path)?;
        let (jobs, queue) = mpsc::channel::<Job>();
        let thread = std::thread::Builder::new().name("iveq-writer".into()).spawn(move || {
            for job in queue {
                job(&mut db);
            }
            // Fold the write-ahead log in, leaving a single file behind.
            let _ = db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        })?;
        let inner = Inner {
            path: path.into(),
            jobs: Mutex::new(Some(jobs)),
            thread: Mutex::new(Some(thread)),
            readers: Mutex::default(),
        };
        Ok(Self { inner: Arc::new(inner) })
    }

    /// Runs `f` in one transaction. Any error rolls everything back.
    pub async fn write<T, F>(&self, f: F) -> Result<T, StoreError>
    where
        T: Send + 'static,
        F: FnOnce(&Transaction) -> Result<T, StoreError> + Send + 'static,
    {
        let (done, result) = oneshot::channel();
        let job: Job = Box::new(move |db| {
            let run = || {
                let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
                let value = f(&tx)?;
                tx.commit()?;
                Ok(value)
            };
            let _ = done.send(run());
        });
        let sender = self.inner.jobs.lock().unwrap().clone().ok_or(StoreError::Closed)?;
        sender.send(job).map_err(|_| StoreError::Closed)?;
        result.await.map_err(|_| StoreError::Closed)?
    }

    /// Reads never wait for a write in progress.
    pub fn read<T>(&self, f: impl FnOnce(&Connection) -> Result<T, StoreError>) -> Result<T, StoreError> {
        let pooled = self.inner.readers.lock().unwrap().pop();
        let db = match pooled {
            Some(db) => db,
            None => Connection::open_with_flags(&self.inner.path, OpenFlags::SQLITE_OPEN_READ_ONLY)?,
        };
        let result = f(&db);
        let mut readers = self.inner.readers.lock().unwrap();
        if readers.len() < 4 {
            readers.push(db);
        }
        result
    }

    /// A complete copy, safe to take while a job is running.
    pub fn save_copy(&self, to: &Path) -> Result<(), StoreError> {
        self.read(|db| Ok(db.backup("main", to, None::<fn(rusqlite::backup::Progress)>)?))
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.readers.get_mut().unwrap().clear();
        drop(self.jobs.get_mut().unwrap().take());
        if let Some(t) = self.thread.get_mut().unwrap().take()
            && t.thread().id() != std::thread::current().id()
        {
            let _ = t.join();
        }
    }
}
