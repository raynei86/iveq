//! Downloads that can be stopped and continued, and are checked before use.

use crate::{LocalError, catalog::Download};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
    time::Duration,
};
use tokio_util::sync::CancellationToken;

pub(crate) fn client() -> reqwest::Client {
    // Both sites hand over to other servers, but never to an unencrypted one.
    let follow = reqwest::redirect::Policy::custom(|a| {
        if a.url().scheme() == "https" && a.previous().len() < 6 { a.follow() } else { a.stop() }
    });
    reqwest::Client::builder()
        .user_agent(concat!("iveq/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(60))
        .redirect(follow)
        .build()
        .expect("the client settings are valid")
}

pub(crate) async fn fetch(
    http: &reqwest::Client,
    d: &Download,
    to: &Path,
    stop: &CancellationToken,
    progress: &(dyn Fn(u64) + Send + Sync),
) -> Result<(), LocalError> {
    let part = to.with_extension("part");
    let mut tries = 0;
    loop {
        let before = std::fs::metadata(&part).map_or(0, |m| m.len());
        match append(http, d, &part, stop, progress).await {
            Ok(()) => break,
            Err(LocalError::Offline(e)) => {
                // Large files often take several connections. Only give up without progress.
                let moved = std::fs::metadata(&part).map_or(0, |m| m.len()) > before;
                tries = if moved { 0 } else { tries + 1 };
                if tries >= 4 {
                    return Err(LocalError::Offline(e));
                }
                tokio::select! {
                    () = stop.cancelled() => return Err(LocalError::Stopped),
                    () = tokio::time::sleep(Duration::from_secs(1 << tries)) => {}
                }
            }
            Err(e) => return Err(e),
        }
    }
    let (check, want) = (part.clone(), d.sha256.clone());
    let same = tokio::task::spawn_blocking(move || Ok::<_, std::io::Error>(sha256(&check)? == want));
    if !same.await.expect("no panic")? {
        std::fs::remove_file(&part)?;
        return Err(LocalError::Damaged);
    }
    Ok(std::fs::rename(part, to)?)
}

async fn append(
    http: &reqwest::Client,
    d: &Download,
    part: &Path,
    stop: &CancellationToken,
    progress: &(dyn Fn(u64) + Send + Sync),
) -> Result<(), LocalError> {
    let gone = |e: reqwest::Error| LocalError::Offline(e.without_url().to_string());
    let mut have = std::fs::metadata(part).map_or(0, |m| m.len());
    if have > d.size {
        std::fs::remove_file(part)?;
        have = 0;
    }
    if have == d.size {
        return Ok(());
    }
    let mut get = http.get(&d.url);
    if have > 0 {
        get = get.header("range", format!("bytes={have}-"));
    }
    let mut res = tokio::select! {
        () = stop.cancelled() => return Err(LocalError::Stopped),
        r = get.send() => r.map_err(gone)?,
    };
    match res.status().as_u16() {
        206 => {}
        200 => have = 0,
        s => return Err(LocalError::Offline(format!("status {s}"))),
    }
    // Not opened for appending: Windows then refuses to change the length.
    let mut file = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(part)?;
    file.set_len(have)?;
    file.seek(SeekFrom::End(0))?;
    progress(have);
    loop {
        let piece = tokio::select! {
            () = stop.cancelled() => return Err(LocalError::Stopped),
            p = res.chunk() => p.map_err(gone)?,
        };
        let Some(piece) = piece else { break };
        have += piece.len() as u64;
        if have > d.size {
            break;
        }
        file.write_all(&piece)?;
        progress(have);
    }
    file.sync_all()?;
    if have < d.size { Err(LocalError::Offline("the connection was cut".into())) } else { Ok(()) }
}

fn sha256(path: &Path) -> std::io::Result<String> {
    let (mut file, mut hash, mut buf) = (std::fs::File::open(path)?, Sha256::new(), vec![0; 1 << 20]);
    loop {
        match file.read(&mut buf)? {
            0 => break,
            n => hash.update(&buf[..n]),
        }
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
