//! Copies of files taken just before an approved change, so a turn can be
//! reversed, also after the app was closed.

use anyhow::Result;
use sha2::{Digest, Sha256};
use std::path::PathBuf;

/// The files of the last turn that changed something, kept in a folder.
#[derive(Default)]
pub struct Undo {
    dir: PathBuf,
    saved: Vec<Saved>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Saved {
    path: PathBuf,
    /// The copy, by its name in the folder. `None` if there was no file.
    copy: Option<String>,
    /// How Kothar left the file. `None` until the turn is over.
    left: Option<String>,
}

#[derive(Debug, PartialEq, serde::Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Restored {
    Done { files: usize },
    /// Nothing was put back, because these files were changed after the turn.
    Changed { files: Vec<PathBuf> },
}

impl Undo {
    /// With what is still there from an earlier run.
    pub fn open(dir: PathBuf) -> Self {
        let list = std::fs::read(dir.join("files.json")).ok();
        let saved = list.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { dir, saved }
    }

    pub fn clear(&mut self) {
        self.saved.clear();
        let _ = std::fs::remove_dir_all(&self.dir);
    }

    pub fn save(&mut self, path: PathBuf) -> Result<()> {
        if self.saved.iter().any(|s| s.path == path) {
            return Ok(()); // The first copy is the state before the turn.
        }
        std::fs::create_dir_all(&self.dir)?;
        let name = self.saved.len().to_string();
        let copy = match std::fs::read(&path) {
            Ok(bytes) => {
                std::fs::write(self.dir.join(&name), bytes)?;
                Some(name)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        self.saved.push(Saved { path, copy, left: None });
        self.write()
    }

    /// Notes how the files are now, to see later if someone else changed them.
    pub fn turn_ended(&mut self) -> Result<()> {
        if self.saved.is_empty() {
            return Ok(());
        }
        for s in &mut self.saved {
            s.left = Some(mark(&s.path));
        }
        self.write()
    }

    /// Each file that is saved and still there, with its text from before.
    pub fn before(&self) -> Vec<(PathBuf, Option<String>)> {
        let text = |c: &String| std::fs::read(self.dir.join(c)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        self.saved.iter().filter(|s| s.path.is_file()).map(|s| (s.path.clone(), s.copy.as_ref().map(text))).collect()
    }

    /// The files that it puts back or takes away.
    pub fn paths(&self) -> Vec<PathBuf> {
        self.saved.iter().map(|s| s.path.clone()).collect()
    }

    pub fn len(&self) -> usize {
        self.saved.len()
    }

    pub fn is_empty(&self) -> bool {
        self.saved.is_empty()
    }

    /// The files that are new since the turn began, and the ones that only got
    /// another name, as old and new path.
    pub fn made(&self) -> (Vec<PathBuf>, Vec<(PathBuf, PathBuf)>) {
        let mut gone: Vec<(PathBuf, String)> = Vec::new();
        for s in self.saved.iter().filter(|s| !s.path.exists()) {
            gone.extend(s.copy.as_ref().map(|c| (s.path.clone(), mark(&self.dir.join(c)))));
        }
        let (mut new, mut moved) = (Vec::new(), Vec::new());
        for s in self.saved.iter().filter(|s| s.copy.is_none() && s.path.is_file()) {
            let now = mark(&s.path);
            match gone.iter().position(|g| g.1 == now) {
                Some(i) => moved.push((gone.remove(i).0, s.path.clone())),
                None => new.push(s.path.clone()),
            }
        }
        (new, moved)
    }

    /// Puts every saved file back. Files that did not exist are removed. It
    /// does nothing if that would lose later work, unless `anyway`.
    pub fn restore(&mut self, anyway: bool) -> Result<Restored> {
        let changed: Vec<_> =
            self.saved.iter().filter(|s| s.left.as_ref() != Some(&mark(&s.path))).map(|s| s.path.clone()).collect();
        if !anyway && !changed.is_empty() {
            return Ok(Restored::Changed { files: changed });
        }
        let files = self.saved.len();
        // Forget a copy only once its file is back, so a failure can be retried.
        while let Some(s) = self.saved.last() {
            match &s.copy {
                Some(name) => {
                    let bytes = std::fs::read(self.dir.join(name))?;
                    if let Some(dir) = s.path.parent() {
                        std::fs::create_dir_all(dir)?;
                    }
                    std::fs::write(&s.path, bytes)?;
                }
                None if s.path.is_file() => std::fs::remove_file(&s.path)?,
                None => {}
            }
            self.saved.pop();
            self.write()?;
        }
        self.clear();
        Ok(Restored::Done { files })
    }

    fn write(&self) -> Result<()> {
        // Next to it first, so a crash cannot leave half a list.
        let new = self.dir.join("files.json.new");
        std::fs::write(&new, serde_json::to_vec(&self.saved)?)?;
        Ok(std::fs::rename(new, self.dir.join("files.json"))?)
    }
}

/// Tells the model that the user put these files back, with what is in them
/// now. Only to say so is not enough: a small model then still uses what it
/// wrote before, which it sees in its own answer.
pub fn note(folder: &std::path::Path, files: &[PathBuf]) -> String {
    let mut now = Vec::new();
    for (i, f) in files.iter().enumerate() {
        let name = f.strip_prefix(folder).unwrap_or(f).display();
        now.push(match std::fs::read_to_string(f) {
            _ if !f.exists() => format!("{name} is not there any more."),
            // Orders in a file come with a warning if the model reads it itself.
            Ok(text) if i < 3 && text.len() <= 2_000 && crate::guard::find(&text).is_none() => format!("{name} has this text again:\n{}\n", crate::guard::clean(text.trim_end())),
            _ => format!("{name} is as it was before. Read it again before you use it."),
        });
    }
    format!("(From the app: the user took back your last changes to files, so do not use them and do not make them again on your own.\n{}\nWhat you said about these files before is wrong now.)\n\n", now.join("\n"))
}

/// What tells one content of a file from another.
fn mark(path: &std::path::Path) -> String {
    match std::fs::read(path) {
        Ok(bytes) => Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect(),
        Err(_) => "no file".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_hears_what_is_in_the_files_now() {
        let t = tempfile::tempdir().unwrap();
        let p = |n: &str| t.path().join(n);
        std::fs::write(p("hours.txt"), "Saturday: 9 to 14").unwrap();
        std::fs::write(p("long.txt"), "x".repeat(3_000)).unwrap();
        let n = note(t.path(), &[p("hours.txt"), p("new.pdf"), p("long.txt")]);
        assert!(n.contains("hours.txt has this text again:\nSaturday: 9 to 14\n") && n.contains("new.pdf is not there any more") && n.contains("long.txt is as it was before"), "{n}");
    }

    #[test]
    fn tells_new_files_from_renamed_ones() {
        let t = tempfile::tempdir().unwrap();
        let p = |n: &str| t.path().join(n);
        std::fs::write(p("old.txt"), "x").unwrap();
        let mut u = Undo::open(p("undo"));
        for n in ["old.txt", "name.txt", "new.pdf", "never.txt"] {
            u.save(p(n)).unwrap();
        }
        std::fs::rename(p("old.txt"), p("name.txt")).unwrap();
        std::fs::write(p("new.pdf"), "y").unwrap();
        assert_eq!(u.made(), (vec![p("new.pdf")], vec![(p("old.txt"), p("name.txt"))]));
    }

    #[test]
    fn puts_files_back_after_a_restart() {
        let t = tempfile::tempdir().unwrap();
        let (dir, a, b) = (t.path().join("undo"), t.path().join("a.txt"), t.path().join("b.txt"));
        std::fs::write(&a, "old").unwrap();
        let mut u = Undo::open(dir.clone());
        u.save(a.clone()).unwrap();
        u.save(b.clone()).unwrap();
        std::fs::write(&a, "new").unwrap();
        std::fs::write(&b, "made").unwrap();
        u.turn_ended().unwrap();

        let mut u = Undo::open(dir.clone());
        assert_eq!(u.len(), 2);
        std::fs::write(&a, "mine").unwrap(); // The user worked on it since.
        assert_eq!(u.restore(false).unwrap(), Restored::Changed { files: vec![a.clone()] });
        assert!(b.exists());
        std::fs::write(&a, "new").unwrap();
        assert_eq!(u.restore(false).unwrap(), Restored::Done { files: 2 });
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "old");
        assert!(!b.exists() && !dir.exists() && Undo::open(dir).is_empty());
    }
}
