//! What Kothar remembers between starts, in one small file.

use anyhow::Result;
use std::path::{Path, PathBuf};

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The model used last.
    pub model: Option<String>,
    /// Project folders, the newest first.
    pub folders: Vec<PathBuf>,
    /// Model files the user added from other places.
    pub files: Vec<PathBuf>,
}

impl Settings {
    pub fn read(data: &Path) -> Self {
        let file = std::fs::read(data.join("settings.json")).ok();
        file.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn change(data: &Path, f: impl FnOnce(&mut Self)) -> Result<()> {
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = ONE.lock().unwrap();
        let mut s = Self::read(data);
        f(&mut s);
        // Written next to it first, so a crash cannot leave half a file.
        let new = data.join("settings.json.new");
        std::fs::write(&new, serde_json::to_vec_pretty(&s)?)?;
        Ok(std::fs::rename(new, data.join("settings.json"))?)
    }
}
