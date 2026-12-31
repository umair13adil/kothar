//! Downloads a model from the catalog. Runs only when the user asks for it.
//!
//! A stopped or broken download goes on where it was. The finished file is
//! checked against its SHA-256 before Kothar uses it.

use crate::catalog::Entry;
use crate::computer::free_bytes;
use anyhow::{bail, ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Asked for one piece at a time, so a dead connection ends after a while.
const PIECE: u64 = 256 << 20;
const PIECE_LIMIT: Duration = Duration::from_secs(180);
/// Kept free on the disk after the download.
const SPARE: u64 = 2_000_000_000;

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Progress {
    pub got: u64,
    pub total: u64,
    /// All of it is here and is being checked.
    pub checking: bool,
}

fn part(dir: &Path, m: &Entry) -> PathBuf {
    dir.join(format!("{}.part", m.file))
}

/// The system's certificates, which also work behind a company's proxy. On a
/// Mac, the encryption is the system's too.
pub fn tls() -> ureq::tls::TlsConfig {
    let made = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier);
    #[cfg(target_os = "macos")]
    let made = made.provider(ureq::tls::TlsProvider::NativeTls);
    made.build()
}

/// How much of a stopped download is already here.
pub fn started(dir: &Path, m: &Entry) -> u64 {
    part(dir, m).metadata().map(|f| f.len()).unwrap_or(0)
}

/// Forgets a stopped download and frees its space.
pub fn discard(dir: &Path, m: &Entry) -> Result<()> {
    match std::fs::remove_file(part(dir, m)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// Returns the file, or `None` if `stop` was set.
pub fn run(dir: &Path, m: &Entry, stop: &AtomicBool, on: impl Fn(Progress)) -> Result<Option<PathBuf>> {
    fetch(dir, m, &m.url(), stop, on)
}

fn fetch(dir: &Path, m: &Entry, url: &str, stop: &AtomicBool, on: impl Fn(Progress)) -> Result<Option<PathBuf>> {
    std::fs::create_dir_all(dir)?;
    let done = dir.join(m.file);
    let part = part(dir, m);
    let mut got = started(dir, m);
    if got > m.bytes {
        std::fs::remove_file(&part)?;
        got = 0;
    }
    if let Some(free) = free_bytes(dir) {
        let need = m.bytes - got + SPARE;
        if free < need {
            bail!(
                "Not enough free disk space. {} needs {:.1} GB more, and {:.1} GB is free. Free some space or pick a smaller model.",
                m.name, need as f64 / 1e9, free as f64 / 1e9
            );
        }
    }
    let http = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .user_agent(concat!("Kothar/", env!("CARGO_PKG_VERSION")))
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_global(Some(PIECE_LIMIT))
            .tls_config(tls())
            .build(),
    );
    let mut file = OpenOptions::new().create(true).append(true).open(&part)?;
    let mut failures = 0;
    while got < m.bytes {
        let before = got;
        let r = piece(&http, url, m.bytes, &mut got, &mut file, stop, &on);
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        if let Err(e) = r {
            // Any progress starts the count again.
            failures = if got > before { 1 } else { failures + 1 };
            if failures >= 5 {
                return Err(e.context("The download stopped. Check your internet connection, then try again. It goes on where it was"));
            }
            for _ in 0..failures * 10 {
                if stop.load(Ordering::Relaxed) {
                    return Ok(None);
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }
    file.sync_all()?;
    drop(file);
    on(Progress { got, total: m.bytes, checking: true });
    let Some(hash) = hash(&part, stop)? else { return Ok(None) };
    if hash != m.sha256 {
        std::fs::remove_file(&part)?;
        bail!("The download was damaged, so Kothar deleted it. Please try again.");
    }
    std::fs::rename(&part, &done)?;
    Ok(Some(done))
}

fn piece(
    http: &ureq::Agent,
    url: &str,
    total: u64,
    got: &mut u64,
    file: &mut File,
    stop: &AtomicBool,
    on: &impl Fn(Progress),
) -> Result<()> {
    let last = (*got + PIECE).min(total) - 1;
    let mut reply = http.get(url).header("Range", format!("bytes={got}-{last}")).call()?;
    ensure!(reply.status() == 206, "the server sent {}", reply.status());
    let mut body = reply.body_mut().as_reader().take(last + 1 - *got);
    let mut buf = vec![0; 1 << 18];
    let mut told = Instant::now() - Duration::from_secs(1);
    while *got <= last {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        let n = body.read(&mut buf)?;
        ensure!(n > 0, "the connection closed early");
        file.write_all(&buf[..n]).context("could not write to the disk")?;
        *got += n as u64;
        if told.elapsed() > Duration::from_millis(250) || *got > last {
            told = Instant::now();
            on(Progress { got: *got, total, checking: false });
        }
    }
    Ok(())
}

fn hash(path: &Path, stop: &AtomicBool) -> Result<Option<String>> {
    let mut f = File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0; 1 << 20];
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let n = f.read(&mut buf)?;
        if n == 0 {
            return Ok(Some(h.finalize().iter().map(|b| format!("{b:02x}")).collect()));
        }
        h.update(&buf[..n]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::sync::{Arc, Mutex};

    /// Serves `data` in ranges and closes the first connection halfway.
    fn server(data: Vec<u8>) -> (String, Arc<Mutex<Vec<String>>>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/m.gguf", l.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(vec![]));
        let log = asked.clone();
        std::thread::spawn(move || {
            for (i, s) in l.incoming().flatten().enumerate() {
                let mut range = String::new();
                for line in BufReader::new(&s).lines().map_while(Result::ok).take_while(|l| !l.is_empty()) {
                    if let Some(r) = line.to_lowercase().strip_prefix("range: bytes=") {
                        range = r.into();
                    }
                }
                let (a, b) = range.split_once('-').unwrap();
                let body = &data[a.parse().unwrap()..=b.parse().unwrap()];
                log.lock().unwrap().push(range.clone());
                let head = format!("HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let end = if i == 0 { body.len() / 2 } else { body.len() };
                let _ = (&s).write_all(head.as_bytes()).and_then(|_| (&s).write_all(&body[..end]));
            }
        });
        (url, asked)
    }

    fn entry(data: &[u8], sha256: Option<&'static str>) -> Entry {
        let sum: String = Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect();
        Entry { file: "m.gguf", bytes: data.len() as u64, sha256: sha256.unwrap_or(Box::leak(sum.into_boxed_str())), ..crate::catalog::MODELS[0] }
    }

    #[test]
    fn goes_on_after_a_broken_connection_and_checks_the_file() {
        let t = tempfile::tempdir().unwrap();
        let data: Vec<u8> = (0..1_000_000u32).map(|i| (i % 251) as u8).collect();
        let (url, asked) = server(data.clone());
        let m = entry(&data, None);
        let path = fetch(t.path(), &m, &url, &AtomicBool::new(false), |_| {}).unwrap().unwrap();
        assert_eq!(std::fs::read(path).unwrap(), data);
        let asked = asked.lock().unwrap();
        assert_eq!(asked[0], "0-999999");
        assert!(asked.len() == 2 && !asked[1].starts_with("0-"), "{asked:?}");
        assert_eq!(started(t.path(), &m), 0);
    }

    #[test]
    fn a_wrong_file_is_deleted() {
        let t = tempfile::tempdir().unwrap();
        let data = vec![7u8; 10_000];
        let (url, _) = server(data.clone());
        let m = entry(&data, Some("00"));
        assert!(fetch(t.path(), &m, &url, &AtomicBool::new(false), |_| {}).is_err());
        assert_eq!(std::fs::read_dir(t.path()).unwrap().count(), 0);
    }

    #[test]
    fn stop_keeps_what_is_here() {
        let t = tempfile::tempdir().unwrap();
        let data = vec![7u8; 2_000_000];
        let (url, _) = server(data.clone());
        let m = entry(&data, None);
        let stop = AtomicBool::new(false);
        let r = fetch(t.path(), &m, &url, &stop, |p| if p.got > 0 { stop.store(true, Ordering::Relaxed) }).unwrap();
        assert!(r.is_none());
        assert!(started(t.path(), &m) > 0);
    }
}
