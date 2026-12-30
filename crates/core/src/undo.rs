//! Copies of files taken just before an approved change, so a turn can be
//! reversed. Kept in memory for now: closing the app forgets them.

use anyhow::Result;
use std::path::PathBuf;

#[derive(Default)]
pub struct Undo {
    saved: Vec<(PathBuf, Option<Vec<u8>>)>,
}

impl Undo {
    pub fn save(&mut self, path: PathBuf) -> Result<()> {
        if self.saved.iter().any(|(p, _)| *p == path) {
            return Ok(()); // The first copy is the state before the turn.
        }
        let before = match std::fs::read(&path) {
            Ok(b) => Some(b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        self.saved.push((path, before));
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.saved.len()
    }

    pub fn is_empty(&self) -> bool {
        self.saved.is_empty()
    }

    /// Puts every saved file back. Files that did not exist are removed.
    pub fn restore(&mut self) -> Result<usize> {
        let n = self.saved.len();
        // Forget a copy only once its file is back, so a failure can be retried.
        while let Some((path, before)) = self.saved.last() {
            match before {
                Some(bytes) => {
                    if let Some(dir) = path.parent() {
                        std::fs::create_dir_all(dir)?;
                    }
                    std::fs::write(path, bytes)?;
                }
                None if path.is_file() => std::fs::remove_file(path)?,
                None => {}
            }
            self.saved.pop();
        }
        Ok(n)
    }
}
