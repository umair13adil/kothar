//! Talks to the model server through a file instead of the network. In the App
//! Store edition nothing listens on a port, not even one that only this
//! computer can reach, so the app needs no permission for incoming connections.
#![cfg(unix)]

use anyhow::{bail, ensure, Context, Result};
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

/// The answer to a request, read as it comes.
pub struct Answer {
    from: BufReader<UnixStream>,
    left: Left,
}

enum Left {
    /// In parts, each with its length before it. This many bytes of one are left.
    Parts(usize),
    Bytes(usize),
    UntilClosed,
}

/// Sends a request. `None` as `limit` waits as long as it takes.
pub fn request(socket: &Path, key: &str, path: &str, body: Option<&Value>, limit: Option<Duration>) -> Result<Answer> {
    let mut to = UnixStream::connect(socket).context("the model server is not there")?;
    to.set_read_timeout(limit)?;
    let text = body.map(Value::to_string).unwrap_or_default();
    let method = if body.is_some() { "POST" } else { "GET" };
    // In one piece: `write!` on a socket sends each part of the text alone.
    let ask = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {key}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
    to.write_all(ask.as_bytes())?;
    let mut from = BufReader::new(to);
    let mut line = String::new();
    from.read_line(&mut line)?;
    let status: u16 = line.split(' ').nth(1).and_then(|s| s.parse().ok()).context("the model server gave no answer")?;
    let mut left = Left::UntilClosed;
    loop {
        line.clear();
        ensure!(from.read_line(&mut line)? > 0, "the model server stopped in the middle of an answer");
        let Some((name, value)) = line.trim_end().split_once(':') else { break };
        if name.eq_ignore_ascii_case("content-length") {
            left = Left::Bytes(value.trim().parse()?);
        } else if name.eq_ignore_ascii_case("transfer-encoding") && value.trim().eq_ignore_ascii_case("chunked") {
            left = Left::Parts(0);
        }
    }
    let mut answer = Answer { from, left };
    if status >= 300 {
        let mut text = String::new();
        let _ = answer.read_to_string(&mut text);
        let why = serde_json::from_str::<Value>(&text).ok().and_then(|v| Some(v["error"]["message"].as_str()?.to_owned()));
        bail!("the model server answered {status}: {}", why.unwrap_or(text));
    }
    Ok(answer)
}

impl Answer {
    /// Ends the answer from another thread: `shutdown` on this wakes a read.
    pub fn stream(&self) -> Result<UnixStream> {
        Ok(self.from.get_ref().try_clone()?)
    }

    pub fn json(self) -> Result<Value> {
        Ok(serde_json::from_reader(self)?)
    }
}

impl Read for Answer {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let broken = |what: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, what.to_owned());
        if let Left::Parts(0) = self.left {
            let mut line = String::new();
            self.from.read_line(&mut line)?;
            let size = usize::from_str_radix(line.trim().split(';').next().unwrap_or(""), 16).map_err(|_| broken("the answer was cut off"))?;
            // After the last part comes an empty line, and then nothing.
            self.left = if size == 0 { Left::Bytes(0) } else { Left::Parts(size) };
        }
        let most = match self.left {
            Left::Parts(n) | Left::Bytes(n) => n.min(buf.len()),
            Left::UntilClosed => buf.len(),
        };
        if most == 0 {
            return Ok(0);
        }
        let got = self.from.read(&mut buf[..most])?;
        match &mut self.left {
            Left::Parts(_) | Left::Bytes(_) if got == 0 => return Err(broken("the answer was cut off")),
            Left::Parts(n) => {
                *n -= got;
                if *n == 0 {
                    self.from.read_line(&mut String::new())?;
                }
            }
            Left::Bytes(n) => *n -= got,
            Left::UntilClosed => {}
        }
        Ok(got)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    #[test]
    fn reads_every_kind_of_answer() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("a.sock");
        let server = UnixListener::bind(&socket).unwrap();
        let answers = [
            "HTTP/1.1 200 OK\r\nContent-Length: 7\r\n\r\n{\"a\":1}",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\n{\"a\r\n4\r\n\":1}\r\n0\r\n\r\n",
            "HTTP/1.1 200 OK\r\n\r\n{\"a\":1}",
            "HTTP/1.1 400 Bad\r\nContent-Length: 29\r\n\r\n{\"error\":{\"message\":\"no way\"}}",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n9\r\n{\"a",
        ];
        let t = std::thread::spawn(move || {
            for a in answers {
                let (mut s, _) = server.accept().unwrap();
                let mut got = [0; 4096];
                let n = s.read(&mut got).unwrap();
                assert!(std::str::from_utf8(&got[..n]).unwrap().contains("Bearer k\r\n"));
                s.write_all(a.as_bytes()).unwrap();
            }
        });
        let ask = || request(&socket, "k", "/x", Some(&serde_json::json!({})), Some(Duration::from_secs(5)));
        for _ in 0..3 {
            assert_eq!(ask().unwrap().json().unwrap()["a"], 1);
        }
        assert!(ask().err().unwrap().to_string().contains("400"));
        assert!(ask().unwrap().json().is_err());
        t.join().unwrap();
    }
}
