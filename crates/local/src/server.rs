//! One engine process. It listens on this computer only and needs a random key, so
//! other programs and web pages cannot use it.

use crate::{Address, LocalError};
use std::{
    path::Path,
    process::Stdio,
    time::{Duration, Instant},
};
use tokio::process::{Child, Command};

/// Enough for our largest request and its answer.
const CONTEXT: u32 = 16_384;

pub(crate) struct Server {
    child: Child,
    pub model: String,
    pub address: Address,
    #[cfg(windows)]
    _job: Option<win32job::Job>,
}

/// A command that shows no window, ignores the user's own engine settings, and ends
/// with the app even if the app crashes (on Windows this happens in `start`).
pub(crate) fn command(program: &Path) -> Command {
    let mut c = Command::new(program);
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("LLAMA_") {
            c.env_remove(name);
        }
    }
    c.stdin(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    #[cfg(target_os = "linux")]
    // SAFETY: prctl is safe to call between fork and exec.
    unsafe {
        c.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            Ok(())
        });
    }
    c
}

/// Linux refuses to run a file for a moment after it was written if another process
/// started meanwhile. Waiting briefly is the usual remedy.
pub(crate) async fn spawn(c: &mut Command) -> Result<Child, LocalError> {
    let mut tries = 0;
    loop {
        match c.spawn() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && tries < 40 => tries += 1,
            r => return r.map_err(|e| LocalError::Start(e.to_string())),
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

impl Server {
    pub async fn start(program: &Path, model: &Path, id: &str, log: &Path) -> Result<Self, LocalError> {
        let port = std::net::TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port();
        let mut secret = [0u8; 24];
        getrandom::fill(&mut secret).map_err(|e| LocalError::Start(e.to_string()))?;
        let key: String = secret.iter().map(|b| format!("{b:02x}")).collect();
        let mut c = command(program);
        c.arg("--model").arg(model);
        c.args(["--host", "127.0.0.1", "--port", &port.to_string(), "--ctx-size", &CONTEXT.to_string()]);
        // One request at a time gets the whole context. Idle for ten minutes, the model
        // leaves memory, and comes back by itself with the next request.
        c.args(["--parallel", "1", "--sleep-idle-seconds", "600", "--cache-ram", "1024", "--no-ui", "--offline"]);
        c.env("LLAMA_API_KEY", &key);
        c.stdout(Stdio::null()).stderr(std::fs::File::create(log)?);
        let child = spawn(&mut c).await?;
        let mut s = Self {
            #[cfg(windows)]
            _job: tie_to_this_process(&child),
            child,
            model: id.into(),
            address: Address { url: format!("http://127.0.0.1:{port}/v1"), key },
        };
        let http = reqwest::Client::builder().timeout(Duration::from_secs(5)).no_proxy().build();
        let http = http.map_err(|e| LocalError::Start(e.to_string()))?;
        let begun = Instant::now();
        // Reading a large model from a slow disk takes minutes.
        while begun.elapsed() < Duration::from_secs(600) {
            if !s.is_running() {
                return Err(LocalError::Start(last_line(log)));
            }
            let health = http.get(format!("http://127.0.0.1:{port}/health")).send().await;
            if health.is_ok_and(|r| r.status().is_success()) {
                return Ok(s);
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        s.stop().await;
        Err(LocalError::Start("it took too long".into()))
    }

    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub async fn stop(mut self) {
        let _ = self.child.kill().await;
    }
}

fn last_line(log: &Path) -> String {
    let text = std::fs::read(log).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    let line = text.lines().rev().find(|l| l.contains("error")).or(text.lines().last()).unwrap_or("no reason given");
    line.chars().take(200).collect()
}

/// Windows ends every process in the job when the app's handle to it closes.
#[cfg(windows)]
fn tie_to_this_process(child: &Child) -> Option<win32job::Job> {
    let mut limits = win32job::ExtendedLimitInfo::new();
    limits.limit_kill_on_job_close();
    let job = win32job::Job::create_with_limit_info(&limits).ok()?;
    job.assign_process(child.raw_handle()? as isize).ok()?;
    Some(job)
}
