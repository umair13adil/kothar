//! What the user has approved, as one empty file per action in a folder only
//! the app writes to.
//!
//! The agent asks before each action, but the agent is a separate program, so
//! its word is not enough. The file tools make a change only if the app
//! recorded an approval for that exact change, and each approval works once.
//! If the file changed after the user looked, the approval no longer fits.

use crate::guard::Order;
use crate::tools::Change;
use anyhow::Result;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::PathBuf;

const WHY: &str = "why-not.txt";

#[derive(Clone)]
pub struct Approvals(pub PathBuf);

impl Approvals {
    /// Starts empty: approvals never carry over from an earlier run.
    pub fn fresh(dir: PathBuf) -> Result<Self> {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        let new = Self(dir);
        let _ = std::fs::remove_file(new.alarms_file());
        Ok(new)
    }

    pub fn record(&self, tool: &str, args: &Value, changes: &[Change]) -> Result<()> {
        std::fs::write(self.file(tool, args, changes)?, "")?;
        Ok(())
    }

    pub fn use_up(&self, tool: &str, args: &Value, changes: &[Change]) -> bool {
        self.file(tool, args, changes).is_ok_and(|f| std::fs::remove_file(f).is_ok())
    }

    /// The next change must not happen. The tools tell the model why. An
    /// approval that was not used does not count any more either.
    pub fn refuse(&self, why: &str) -> Result<()> {
        for f in std::fs::read_dir(&self.0)?.flatten() {
            std::fs::remove_file(f.path())?;
        }
        std::fs::write(self.0.join(WHY), why)?;
        Ok(())
    }

    pub fn why_not(&self) -> Option<String> {
        let file = self.0.join(WHY);
        let why = std::fs::read_to_string(&file).ok()?;
        let _ = std::fs::remove_file(file);
        Some(why)
    }

    /// Next to the folder, because a refusal empties that.
    fn alarms_file(&self) -> PathBuf {
        self.0.with_extension("orders")
    }

    /// The tools read something that gives orders to an AI. This is written
    /// before the model gets its answer, so the next question knows of it.
    pub fn alarm(&self, orders: &[Order]) -> Result<()> {
        let mut all = self.alarms();
        all.extend(orders.iter().filter(|o| !all.contains(o)).cloned().collect::<Vec<_>>());
        std::fs::write(self.alarms_file(), serde_json::to_vec(&all)?)?;
        Ok(())
    }

    pub fn alarms(&self) -> Vec<Order> {
        std::fs::read(self.alarms_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn file(&self, tool: &str, args: &Value, changes: &[Change]) -> Result<PathBuf> {
        let text = serde_json::to_vec(&(tool, args, changes))?;
        let name: String = Sha256::digest(&text).iter().map(|b| format!("{b:02x}")).collect();
        Ok(self.0.join(name))
    }
}
