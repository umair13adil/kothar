//! What the user has approved, as one empty file per action in a folder only
//! the app writes to.
//!
//! The agent asks before each action, but the agent is a separate program, so
//! its word is not enough. The file tools make a change only if the app
//! recorded an approval for that exact change, and each approval works once.
//! If the file changed after the user looked, the approval no longer fits.

use crate::tools::Change;
use anyhow::Result;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::PathBuf;

#[derive(Clone)]
pub struct Approvals(pub PathBuf);

impl Approvals {
    /// Starts empty: approvals never carry over from an earlier run.
    pub fn fresh(dir: PathBuf) -> Result<Self> {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }

    pub fn record(&self, tool: &str, args: &Value, changes: &[Change]) -> Result<()> {
        std::fs::write(self.file(tool, args, changes)?, "")?;
        Ok(())
    }

    pub fn use_up(&self, tool: &str, args: &Value, changes: &[Change]) -> bool {
        self.file(tool, args, changes).is_ok_and(|f| std::fs::remove_file(f).is_ok())
    }

    fn file(&self, tool: &str, args: &Value, changes: &[Change]) -> Result<PathBuf> {
        let text = serde_json::to_vec(&(tool, args, changes))?;
        let name: String = Sha256::digest(&text).iter().map(|b| format!("{b:02x}")).collect();
        Ok(self.0.join(name))
    }
}
