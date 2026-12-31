//! Zip files. While a chat has one, its files are unpacked into a folder of
//! Kothar's own, which goes away with the chat. Only the path of the zip is
//! kept. A zip can come from anywhere, so names, sizes and links are checked.

use crate::sources::Source;
use anyhow::{bail, ensure, Context, Result};
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_FILES: usize = 10_000;
const MAX_BYTES: u64 = 500_000_000;

type Zip = zip::ZipArchive<std::io::BufReader<std::fs::File>>;

/// Opens a zip and makes sure that Kothar can unpack it. The error is for the user.
pub fn check(path: &Path) -> Result<Zip> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let file = std::fs::File::open(path).with_context(|| format!("Kothar may not open {name}."))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|_| anyhow::anyhow!("{name} is damaged, or not a real zip file."))?;
    ensure!(zip.len() <= MAX_FILES, "{name} has more than {MAX_FILES} files. Unpack it and add the part you need.");
    let mut size = 0u64;
    for i in 0..zip.len() {
        let f = zip.by_index_raw(i).map_err(|_| anyhow::anyhow!("{name} is damaged."))?;
        ensure!(!f.encrypted(), "{name} is protected with a password. Unpack it and add the folder.");
        size = size.saturating_add(f.size());
    }
    ensure!(size <= MAX_BYTES, "{name} is too large to open here. Unpack it and add the part you need.");
    Ok(zip)
}

/// What is in it, for the model.
pub fn names(path: &Path) -> Result<String> {
    let mut zip = check(path)?;
    let mut out = String::new();
    for i in 0..zip.len().min(100) {
        out += &format!("{}\n", zip.by_index_raw(i)?.name()?);
    }
    if zip.len() > 100 {
        out += &format!("and {} more\n", zip.len() - 100);
    }
    Ok(out)
}

fn unpack(from: &Path, to: &Path) -> Result<()> {
    let mut zip = check(from)?;
    // The sizes in a zip can be wrong on purpose, so the real bytes count.
    let mut left = MAX_BYTES;
    std::fs::create_dir_all(to)?;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        // Leaves out "..", full paths and links.
        let Some(name) = f.enclosed_name() else { continue };
        if f.is_symlink() || name.components().any(|c| c.as_os_str() == "__MACOSX") {
            continue;
        }
        let path = to.join(name);
        if f.is_dir() {
            std::fs::create_dir_all(path)?;
            continue;
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Never over a file that is there: two names can differ only in case.
        let Ok(mut out) = std::fs::File::create_new(path) else { continue };
        left = left.saturating_sub(std::io::copy(&mut (&mut f).take(left), &mut out)?);
        if left == 0 {
            bail!("too much data");
        }
    }
    Ok(())
}

/// Unpacked zips. They are removed when this goes away.
pub struct Unpacked(PathBuf);

impl Drop for Unpacked {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Puts a folder in the place of each zip. `dir` is only for this, and is
/// emptied first, in case the app ended without cleaning up.
pub fn open(sources: Vec<Source>, dir: &Path) -> Result<(Vec<Source>, Unpacked)> {
    let _ = std::fs::remove_dir_all(dir);
    let mut out = Vec::new();
    for (i, s) in sources.into_iter().enumerate() {
        if s.folder || !crate::formats::is_zip(&s.name) {
            out.push(s);
            continue;
        }
        let to = dir.join(i.to_string());
        out.push(match unpack(&s.path, &to) {
            Ok(()) => Source { path: crate::tools::canonical_root(&to)?, folder: true, zip: Some(s.path), name: s.name },
            Err(_) => s, // It stays a file, and the user is told that it does not open.
        });
    }
    Ok((out, Unpacked(dir.into())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn unpacks_only_what_is_safe_and_cleans_up() {
        let t = tempfile::tempdir().unwrap();
        let path = t.path().join("logs.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        for (name, text) in [("day/a.log", "one"), ("../out.txt", "bad"), ("/abs.txt", "bad"), ("__MACOSX/x", "")] {
            z.start_file(name, o).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.add_symlink("link", "/etc", o).unwrap();
        z.finish().unwrap();
        let dir = t.path().join("un/packed");
        let source = Source { name: "@logs.zip".into(), path: path.clone(), folder: false, zip: None };
        let (sources, held) = open(vec![source.clone()], &dir).unwrap();
        assert!(sources[0].folder && sources[0].zip.as_ref() == Some(&path));
        assert_eq!(std::fs::read_to_string(sources[0].path.join("day/a.log")).unwrap(), "one");
        assert!(!sources[0].path.join("link").exists() && !t.path().join("un/out.txt").exists() && !t.path().join("out.txt").exists());
        assert!(names(&path).unwrap().contains("day/a.log"));
        drop(held);
        assert!(!dir.exists());
        std::fs::write(&path, "no zip").unwrap();
        assert!(check(&path).unwrap_err().to_string().contains("damaged"));
        assert!(!open(vec![source], &dir).unwrap().0[0].folder);
    }
}
