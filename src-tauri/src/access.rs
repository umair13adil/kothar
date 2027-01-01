//! Keeps access to what the user picked, for the App Store edition.
//!
//! The App Sandbox opens a picked file or folder only until the app quits. A
//! bookmark that macOS signs for this app opens it again at the next start.
//! The programs that the app starts get the same access as the app.

use anyhow::Result;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Path to bookmark, in hex.
type Kept = BTreeMap<PathBuf, String>;

fn file(data: &Path) -> PathBuf {
    data.join("access.json")
}

fn read(data: &Path) -> Kept {
    std::fs::read(file(data)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write(data: &Path, kept: &Kept) -> Result<()> {
    let new = data.join("access.json.new");
    std::fs::write(&new, serde_json::to_vec(kept)?)?;
    Ok(std::fs::rename(new, file(data))?)
}

/// Makes a bookmark for each path that has none. Does nothing in the full
/// edition. What fails is only open until the app quits.
pub fn keep<'a>(data: &Path, paths: impl IntoIterator<Item = &'a PathBuf>) {
    if !kothar_core::edition::store() {
        return;
    }
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap();
    let mut kept = read(data);
    let before = kept.len();
    for p in paths {
        if kept.keys().any(|k| p.starts_with(k)) || p.starts_with(data) {
            continue;
        }
        match mac::bookmark(p) {
            Ok(b) => drop(kept.insert(p.clone(), b)),
            Err(e) => eprintln!("no lasting access to {}: {e}", p.display()),
        }
    }
    if kept.len() != before {
        if let Err(e) = write(data, &kept) {
            eprintln!("access was not saved: {e:#}");
        }
    }
}

/// Opens everything again, once at the start of the app.
pub fn reopen(data: &Path) {
    if !kothar_core::edition::store() {
        return;
    }
    let mut kept = read(data);
    let mut changed = false;
    for (path, bookmark) in &mut kept {
        match mac::open(bookmark) {
            // macOS asks for a new one, such as after an update.
            Ok(true) => {
                if let Ok(new) = mac::bookmark(path) {
                    *bookmark = new;
                    changed = true;
                }
            }
            Ok(false) => {}
            // It may be on a disk that is not connected now, so it stays.
            Err(e) => eprintln!("no access to {}: {e}", path.display()),
        }
    }
    if changed {
        let _ = write(data, &kept);
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok()).collect()
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{hex, unhex};
    use objc2::runtime::Bool;
    use objc2_foundation::{NSData, NSString, NSURLBookmarkCreationOptions, NSURLBookmarkResolutionOptions, NSURL};
    use std::path::Path;

    pub fn bookmark(path: &Path) -> Result<String, String> {
        let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str().ok_or("unusual characters")?));
        url.bookmarkDataWithOptions_includingResourceValuesForKeys_relativeToURL_error(NSURLBookmarkCreationOptions::WithSecurityScope, None, None)
            .map(|d| hex(&d.to_vec()))
            .map_err(|e| e.localizedDescription().to_string())
    }

    /// True if the bookmark is out of date. The access lasts until the app quits.
    pub fn open(bookmark: &str) -> Result<bool, String> {
        let data = NSData::with_bytes(&unhex(bookmark).ok_or("a damaged bookmark")?);
        let mut stale = Bool::NO;
        let how = NSURLBookmarkResolutionOptions::WithSecurityScope | NSURLBookmarkResolutionOptions::WithoutUI | NSURLBookmarkResolutionOptions::WithoutMounting;
        // SAFETY: `stale` lives longer than the call.
        let url = unsafe { NSURL::URLByResolvingBookmarkData_options_relativeToURL_bookmarkDataIsStale_error(&data, how, None, &mut stale) }
            .map_err(|e| e.localizedDescription().to_string())?;
        // SAFETY: has no conditions. It is not stopped, so that children keep it.
        if !unsafe { url.startAccessingSecurityScopedResource() } {
            return Err("macOS did not open it".into());
        }
        Ok(stale.as_bool())
    }
}

#[cfg(not(target_os = "macos"))]
mod mac {
    use super::unhex;

    pub fn bookmark(_: &std::path::Path) -> Result<String, String> {
        Err("only on a Mac".into())
    }

    pub fn open(bookmark: &str) -> Result<bool, String> {
        unhex(bookmark).map(|_| false).ok_or("a damaged bookmark".into())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn bookmarks_survive_the_file() {
        let bytes = [0, 7, 255, 16];
        assert_eq!(super::unhex(&super::hex(&bytes)).unwrap(), bytes);
        assert!(super::unhex("0g").is_none() && super::unhex("0").is_none() && super::unhex("é").is_none());
    }
}
