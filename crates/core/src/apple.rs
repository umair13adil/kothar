//! Apple Intelligence, on Macs that have it. It can chat but not work in a
//! folder: its memory is too small for an agent.
//!
//! Only Swift programs can use it, so `apple/kothar-apple.swift` does, and
//! this talks to that program, one JSON message a line.

use crate::agent::{with_skills, Chat, Event};
use crate::skills::{self, Skill};
use crate::sources::{Source, Sources};
use crate::steps::Steps;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Characters of the user's files. Its whole memory is about 12,000.
const SOURCES: usize = 3_000;

/// Not a file name a model could have.
pub const ID: &str = "apple-intelligence";

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Ready,
    /// The Mac has it, but it is turned off in System Settings.
    Off,
    /// macOS is still downloading it.
    Preparing,
    Unsupported,
}

pub fn state(program: &Path) -> State {
    if !program.exists() {
        return State::Unsupported; // Not a Mac.
    }
    // macOS can hold a program back while it asks the user something. The app
    // must not wait for that, so after a while it counts as not ready yet.
    let (tx, rx) = channel();
    let mut check = Command::new(program);
    check.arg("check").stdin(Stdio::null()).stderr(Stdio::null());
    std::thread::spawn(move || tx.send(check.output().ok()));
    let Ok(out) = rx.recv_timeout(Duration::from_secs(8)) else { return State::Preparing };
    let said = out.and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()).unwrap_or_default();
    match said["state"].as_str() {
        Some("ready") => State::Ready,
        Some("off") => State::Off,
        Some("preparing") => State::Preparing,
        _ => State::Unsupported,
    }
}

pub struct Apple {
    child: Mutex<Child>,
    stdin: Mutex<Option<ChildStdin>>,
    /// One message each time an answer ends.
    ends: Mutex<Receiver<Result<(), String>>>,
    steps: Steps,
    sources: Vec<Source>,
    on_event: Arc<dyn Fn(Event) + Send + Sync>,
}

impl Apple {
    pub fn start(program: &Path, sources: Vec<Source>, on_event: impl Fn(Event) + Send + Sync + 'static) -> Result<Self> {
        let on_event: Arc<dyn Fn(Event) + Send + Sync> = Arc::new(on_event);
        let steps = Steps::new(on_event.clone(), None);
        let (map, tell) = (steps.clone(), on_event.clone());
        let mut child = Command::new(program)
            .arg("chat")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("could not start Apple Intelligence")?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().expect("piped");
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let mut error = None;
            for line in BufReader::new(stdout).lines().map_while(|l| l.ok()) {
                let Ok(m) = serde_json::from_str::<Value>(&line) else { continue };
                if let Some(text) = m["text"].as_str() {
                    map.writes();
                    on_event(Event::Text { text: text.into() });
                } else if let Some(text) = m["replace"].as_str() {
                    map.writes();
                    on_event(Event::Replace { text: text.into() });
                } else if let Some(text) = m["note"].as_str() {
                    on_event(Event::Note { text: text.into() });
                } else if let Some(text) = m["error"].as_str() {
                    error = Some(text.to_owned());
                } else if m["done"] == true && tx.send(error.take().map_or(Ok(()), Err)).is_err() {
                    break;
                }
            }
        });
        Ok(Self { child: Mutex::new(child), stdin: Mutex::new(stdin), ends: Mutex::new(rx), steps, sources, on_event: tell })
    }

    fn send(&self, message: Value) -> Result<()> {
        let mut stdin = self.stdin.lock().unwrap();
        let out = stdin.as_mut().context("Apple Intelligence stopped")?;
        writeln!(out, "{message}")?;
        Ok(out.flush()?)
    }
}

impl Chat for Apple {
    fn prompt(&self, earlier: &str, skills: &[Skill], text: &str) -> Result<()> {
        let ends = self.ends.lock().unwrap();
        let mut given: Vec<_> = (!earlier.is_empty()).then(|| ("Earlier in this thread".into(), earlier.into())).into_iter().collect();
        // Its memory is short, so it is told each time, and long skills are cut.
        let mut brief = skills::brief(skills, text, &mut Vec::new(), false);
        for b in &mut brief {
            b.1 = b.1.chars().take(4_000).collect();
        }
        let mut sources = Sources::new(self.sources.clone(), SOURCES);
        brief.splice(0..0, sources.news());
        (self.on_event)(Event::Context { held: sources.held() });
        let places = sources.related(text);
        if !places.is_empty() {
            brief.push(("Parts of what you added".into(), places.chars().take(SOURCES).collect()));
        }
        for o in sources.orders() {
            let text = format!("{} {} has text that gives orders to the AI, and Kothar left it out: \"{}\".", crate::guard::NOTE, o.from, o.line);
            (self.on_event)(Event::Note { text });
        }
        let prompt = with_skills(earlier, &brief, text);
        given.extend(brief);
        self.steps.message(text, None, &given);
        self.steps.model();
        let end = self.send(json!({ "prompt": prompt, "asked": text })).map(|_| ends.recv());
        if matches!(end, Ok(Ok(Ok(())))) {
            self.steps.model_ended();
        }
        self.steps.end();
        match end? {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => bail!(e),
            Err(_) => bail!("Apple Intelligence stopped"),
        }
    }

    fn cancel(&self) -> Result<()> {
        self.send(json!({ "cancel": true }))
    }

    fn close(&self) {
        self.stdin.lock().unwrap().take(); // It ends when its input closes.
        let mut child = self.child.lock().unwrap();
        for _ in 0..10 {
            if !matches!(child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl Drop for Apple {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// Stands in for the Swift program, which only builds on a Mac.
    const FAKE: &str = r#"#!/bin/sh
[ "$1" = check ] && { echo '{"state":"off"}'; exit; }
while read -r line; do
  case "$line" in
    *bad*) echo '{"error":"no"}';;
    *) echo '{"text":"Hel"}'; echo '{"text":"lo"}';;
  esac
  echo '{"done":true}'
done
"#;

    #[test]
    fn talks_to_the_helper() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("fake");
        assert_eq!(state(&p), State::Unsupported);
        std::fs::write(&p, FAKE).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(state(&p), State::Off);

        let said = Arc::new(Mutex::new(String::new()));
        let log = said.clone();
        let a = Apple::start(&p, Vec::new(), move |e| {
            if let Event::Text { text } = e {
                log.lock().unwrap().push_str(&text);
            }
        })
        .unwrap();
        a.prompt("", &[], "hi").unwrap();
        assert_eq!(*said.lock().unwrap(), "Hello");
        assert!(a.prompt("", &[], "bad").is_err());
        a.prompt("", &[], "hi").unwrap();
        a.close();
        assert!(a.prompt("", &[], "hi").is_err());
    }
}
