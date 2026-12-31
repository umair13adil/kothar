//! What a chat can reach: its project folder, and the files and folders the
//! user added for reading. Only their paths are kept. The text is read from
//! where it is each time, so a model always gets the newest version, and
//! nothing is left behind when one is taken away.

use crate::tools::{self, Change};
use crate::{archive, documents, formats, guard, logs, project};
use anyhow::{bail, ensure, Context, Result};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// More would leave no room in a small model for the chat itself.
pub const MAX_SOURCES: usize = 20;

/// Something the user added. The model may read it, never change it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Source {
    /// How the model calls it: "@notes.pdf", or "@handbook" for a folder.
    pub name: String,
    pub path: PathBuf,
    pub folder: bool,
    /// The zip that `path` was unpacked from.
    #[serde(default)]
    pub zip: Option<PathBuf>,
}

impl Source {
    /// Where the user has it.
    pub fn place(&self) -> &Path {
        self.zip.as_ref().unwrap_or(&self.path)
    }
}

/// Everything the file tools can open.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Reach {
    /// The project folder.
    pub root: PathBuf,
    /// Whether there is a project folder. Without one, `root` is an empty
    /// folder of Kothar's own, and nothing may be written.
    pub works: bool,
    pub sources: Vec<Source>,
}

const READ_ONLY: &str = "is only for reading, because the user added it as a source. Changes are possible in the project folder";
pub const NO_FOLDER: &str = "This chat has no project folder, so no file can be changed and no command can run. Give your answer in the chat instead.";

impl Reach {
    pub fn project(root: PathBuf) -> Self {
        Self { root, works: true, sources: Vec::new() }
    }

    /// The source that a path from the model is in, and what comes after it.
    pub(crate) fn source<'a>(&self, given: &'a str) -> Option<(&Source, &'a str)> {
        let given = given.trim_start_matches("./");
        let by_name = self.sources.iter().find_map(|s| {
            let rest = given.strip_prefix(s.name.as_str())?;
            (rest.is_empty() || rest.starts_with(['/', '\\'])).then(|| (s, rest.trim_start_matches(['/', '\\'])))
        });
        // A model likes to leave out the @. Without this it would make a new
        // file next to the one that the user means.
        let bare = || self.sources.iter().find(|s| s.name.get(1..) == Some(given) && self.root.join(given).symlink_metadata().is_err()).map(|s| (s, ""));
        by_name.or_else(bare).or_else(|| {
            let path = Path::new(given);
            let s = self.sources.iter().find(|s| path.is_absolute() && path.starts_with(&s.path))?;
            Some((s, given.get(s.path.to_string_lossy().len()..)?.trim_start_matches(['/', '\\'])))
        })
    }

    /// Turns what the model wrote into a real path that it may read.
    pub fn find(&self, given: &str) -> Result<PathBuf> {
        let Some((s, rest)) = self.source(given) else { return tools::inside(&self.root, given) };
        // It may have become a link to something else since it was added.
        let now = std::fs::canonicalize(&s.path).map(tools::plain).with_context(|| format!("{} is not there any more", s.name))?;
        ensure!(now == s.path, "{} now leads somewhere else. The user has to add it again", s.name);
        if s.folder {
            return tools::inside(&s.path, rest);
        }
        ensure!(rest.is_empty(), "{} is a file, not a folder", s.name);
        Ok(now)
    }

    /// Works out a change. Only the project folder can change.
    /// Each log this chat can read, with the name the model knows.
    pub fn logs(&self) -> Vec<(String, PathBuf)> {
        let mut out = Vec::new();
        if self.works {
            out.extend(tools::files(&self.root).into_iter().map(|f| (f.clone(), self.root.join(f))));
        }
        for s in &self.sources {
            if s.folder {
                out.extend(tools::files(&s.path).into_iter().map(|f| (format!("{}/{f}", s.name), s.path.join(f))));
            } else {
                out.push((s.name.clone(), s.path.clone()));
            }
        }
        out.retain(|f| logs::is_log(&f.0));
        out
    }

    pub fn plan(&self, tool: &str, args: &Value) -> Result<Vec<Change>> {
        for name in ["path", "from", "to"] {
            if let Some((s, _)) = args[name].as_str().and_then(|p| self.source(p)) {
                bail!("{} {READ_ONLY}", s.name);
            }
        }
        ensure!(self.works, NO_FOLDER);
        // The user sees and allows the file with the table in it.
        if let Some(text) = args["content"].as_str().filter(|t| tool == "write_file" && t.contains(logs::TABLE)) {
            let name = args["path"].as_str().unwrap_or_default().to_lowercase();
            let rows = [".csv", ".xlsx"].iter().any(|e| name.ends_with(e));
            let table = logs::find(&self.logs()).map_or(String::new(), |f| f.table(rows));
            let mut args = args.clone();
            // A table with other columns above it would not fit.
            args["content"] = if rows { table.into() } else { text.replace(logs::TABLE, &table).into() };
            return tools::plan(&self.root, tool, &args);
        }
        tools::plan(&self.root, tool, args)
    }
}

/// Names for the things the user added, no two the same and none that the
/// project folder has already.
pub fn named(root: Option<&Path>, paths: &[PathBuf]) -> Vec<Source> {
    let mut out: Vec<Source> = Vec::new();
    for path in paths {
        let base = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let folder = path.is_dir();
        let name = (1..)
            .map(|n| match base.rsplit_once('.') {
                _ if n == 1 => format!("@{base}"),
                Some((stem, ext)) if !folder && !stem.is_empty() => format!("@{stem}-{n}.{ext}"),
                _ => format!("@{base}-{n}"),
            })
            .find(|n| !out.iter().any(|s| s.name.eq_ignore_ascii_case(n)) && !root.is_some_and(|r| r.join(n).exists()))
            .expect("some number is free");
        out.push(Source { name, path: path.clone(), folder, zip: None });
    }
    out
}

/// Checks something the user wants to add. Returns its real path. The error
/// is for the user.
pub fn check(path: &Path) -> Result<PathBuf> {
    let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    let real = tools::plain(std::fs::canonicalize(path).with_context(|| format!("{name} is not there."))?);
    if real.is_dir() {
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).and_then(|h| std::fs::canonicalize(h).ok()).map(tools::plain);
        let whole = real.parent().is_none() || home.is_some_and(|h| h.starts_with(&real));
        ensure!(!whole, "{name} holds everything of yours. Choose a folder inside it.");
        std::fs::read_dir(&real).with_context(|| format!("Kothar may not open {name}."))?;
        return Ok(real);
    }
    ensure!(real.is_file(), "{name} is not a file or a folder.");
    if formats::is_zip(&real.to_string_lossy()) {
        archive::check(&real)?;
        return Ok(real);
    }
    let opens = formats::opens(&real).with_context(|| format!("Kothar may not open {name}."))?;
    ensure!(opens, "Kothar can't read this kind of file yet: {name}.");
    Ok(real)
}

/// What the model has of a source in its memory.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Held {
    pub path: PathBuf,
    /// About how much of the model's memory it takes.
    pub tokens: usize,
    /// All of its text, and not only a part or a list of files.
    pub whole: bool,
    /// Why there is nothing, for the user.
    pub problem: Option<String>,
}

/// The sources, and which of them the model has seen.
pub struct Sources {
    pub list: Vec<Source>,
    /// Characters of the model's memory for all of them together.
    room: usize,
    seen: HashMap<String, Option<(SystemTime, u64)>>,
    held: Vec<Held>,
    /// Lines in them that give orders to an AI, since the last look.
    orders: Vec<guard::Order>,
}

/// The title of a part, for the map. The page looks for it too.
pub const TITLE: &str = "Context: ";

impl Sources {
    pub fn new(list: Vec<Source>, room: usize) -> Self {
        Self { list, room, seen: HashMap::new(), held: Vec::new(), orders: Vec::new() }
    }

    /// Orders to an AI that were found and left out.
    pub fn orders(&mut self) -> Vec<guard::Order> {
        std::mem::take(&mut self.orders)
    }

    /// The model has forgotten them, so they are given again.
    pub fn forget(&mut self) {
        self.seen.clear();
    }

    pub fn held(&self) -> Vec<Held> {
        self.held.clone()
    }

    /// What to give the model with the next message: everything at first, and
    /// later what is new in the files. Each part has a title, for the map.
    pub fn news(&mut self) -> Vec<(String, String)> {
        let stamp = |s: &Source| {
            // For a folder, the names in it. What is in its files is looked up for each question.
            if s.folder {
                let names = tools::files(&s.path);
                let sum = names.iter().flat_map(|n| n.bytes()).fold(names.len() as u64, |a, b| a.wrapping_mul(31).wrapping_add(b.into()));
                return s.path.is_dir().then_some((SystemTime::UNIX_EPOCH, sum));
            }
            let m = s.path.metadata().ok()?;
            Some((m.modified().ok()?, m.len()))
        };
        let now: Vec<_> = self.list.iter().map(stamp).collect();
        let first = self.seen.is_empty();
        if !first && self.list.iter().zip(&now).all(|(s, n)| self.seen.get(&s.name) == Some(n)) {
            return Vec::new();
        }
        let ahead = self.list.iter().filter(|s| documents::is_document(&s.path.to_string_lossy())).map(|s| s.path.clone()).collect();
        documents::read_ahead(ahead, Duration::from_secs(20));
        let texts: Vec<Result<String, String>> = self.list.iter().map(text).collect();
        // The short ones go in whole. The long ones share what is left.
        let mut order: Vec<usize> = (0..texts.len()).collect();
        order.sort_by_key(|i| texts[*i].as_ref().map_or(0, String::len));
        let (mut left, mut most) = (self.room, vec![0; texts.len()]);
        for (n, i) in order.iter().enumerate() {
            let size = texts[*i].as_ref().map_or(0, String::len);
            most[*i] = size.min(left / (order.len() - n));
            left -= most[*i];
        }
        let mut out = Vec::new();
        self.held.clear();
        for (i, s) in self.list.iter().enumerate() {
            let (body, whole, problem) = match &texts[i] {
                Err(why) => (format!("({why})"), false, Some(why.clone())),
                Ok(t) if t.len() <= most[i] => (t.clone(), !s.folder, None),
                Ok(t) => {
                    let more = "(This is only the start. Read the rest with read_file or search_files.)";
                    (format!("{}\n{more}", project::cut(t, most[i])), false, None)
                }
            };
            let (body, orders) = guard::keep_out(&body, &s.name);
            self.held.push(Held { path: s.place().to_owned(), tokens: crate::steps::tokens(&body), whole, problem });
            if self.seen.get(&s.name) == Some(&now[i]) {
                continue;
            }
            self.orders.extend(orders);
            let what = if s.zip.is_some() { "a zip file the user added for reading. These are the files in it" } else if s.folder { "a folder the user added for reading. These are its files" } else { "a file the user added for reading" };
            let again = if first { "" } else { ", as it is now. It changed since you saw it" };
            out.push((format!("{TITLE}{}", s.name), format!("--- {} ({what}{again}) ---\n{body}\n", s.name)));
        }
        self.seen = self.list.iter().map(|s| s.name.clone()).zip(now).collect();
        out
    }

    /// The places in the sources that fit a question, from folders and from
    /// files that are too long to be in memory.
    pub fn related(&mut self, question: &str) -> String {
        let mut out = String::new();
        let mut files = Vec::new();
        for s in &self.list {
            if s.folder {
                if let Some(papers) = project::all_papers(&s.path, question) {
                    out += &project::prefixed(&papers, &s.name);
                    continue;
                }
                files.extend(tools::files(&s.path).into_iter().map(|f| (format!("{}/{f}", s.name), s.path.join(f))));
            } else if !self.held.iter().any(|h| h.path == s.place() && h.whole) {
                files.push((s.name.clone(), s.path.clone()));
            }
        }
        if out.is_empty() && !files.is_empty() {
            out = project::places(&files, question);
        }
        let (out, orders) = guard::keep_out(&out, "what you added");
        self.orders.extend(orders);
        out
    }
}

fn text(s: &Source) -> Result<String, String> {
    if s.folder {
        let files = tools::files(&s.path);
        if !s.path.is_dir() {
            return Err("This folder is not there any more.".into());
        }
        if files.is_empty() {
            return Ok("The folder is empty.".into());
        }
        let paths: Vec<_> = files.iter().map(|f| (format!("{}/{f}", s.name), s.path.join(f))).collect();
        return Ok(format!("{}\n{}", project::cut(&project::outline(&files), 1_500), logs::facts(&paths)));
    }
    let name = s.path.to_string_lossy();
    if !s.path.is_file() {
        return Err("This file is not there any more.".into());
    }
    if documents::is_document(&name) {
        return documents::known_text(&s.path)
            .ok_or_else(|| documents::known_problem(&s.path).unwrap_or_else(|| "Kothar is still reading this file.".into()));
    }
    if s.path.metadata().is_ok_and(|m| m.len() > 5_000_000) {
        return Err("This file is too large to keep in memory. Look for words in it with search_files.".into());
    }
    let text = std::fs::read_to_string(&s.path).map_err(|_| "Kothar can't read this file as text.".to_owned())?;
    Ok(format!("{}{}", logs::facts(&[(s.name.clone(), s.path.clone())]), tools::folded(&text)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn folder() -> (tempfile::TempDir, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let base = tools::canonical_root(t.path()).unwrap();
        for d in ["work", "a/book", "b/book"] {
            std::fs::create_dir_all(base.join(d)).unwrap();
        }
        for (f, text) in [("a/book/one.md", "The fee is 40 EUR."), ("a/notes.txt", "Call Ana"), ("b/notes.txt", "Call Bo"), ("private.txt", "secret")] {
            std::fs::write(base.join(f), text).unwrap();
        }
        (t, base)
    }

    #[test]
    fn opens_what_was_added_and_nothing_else() {
        let (_t, base) = folder();
        let paths = [base.join("a/book"), base.join("a/notes.txt"), base.join("b/notes.txt"), base.join("b/book")];
        let sources = named(Some(&base.join("work")), &paths);
        assert_eq!(sources.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["@book", "@notes.txt", "@notes-2.txt", "@book-2"]);
        let reach = Reach { root: base.join("work"), works: true, sources };
        assert_eq!(reach.find("@book/one.md").unwrap(), base.join("a/book/one.md"));
        assert_eq!(reach.find("@notes-2.txt").unwrap(), base.join("b/notes.txt"));
        assert_eq!(reach.find(base.join("a/notes.txt").to_str().unwrap()).unwrap(), base.join("a/notes.txt"));
        assert_eq!(reach.find("notes.txt").unwrap(), base.join("a/notes.txt"));
        assert_eq!(reach.find("mine.txt").unwrap(), base.join("work/mine.txt"));
        let private = base.join("private.txt");
        for bad in ["@book/../../private.txt", "@notes.txt/x", private.to_str().unwrap(), "../private.txt"] {
            assert!(reach.find(bad).is_err(), "{bad}");
        }
        for (tool, args) in [
            ("write_file", json!({ "path": "@book/one.md", "content": "x" })),
            ("write_file", json!({ "path": base.join("a/notes.txt"), "content": "x" })),
            ("write_file", json!({ "path": "notes.txt", "content": "x" })),
            ("move_file", json!({ "from": "mine.txt", "to": "@book/mine.txt" })),
        ] {
            assert!(reach.plan(tool, &args).unwrap_err().to_string().contains("only for reading"), "{args}");
        }
        assert!(reach.plan("write_file", &json!({ "path": "x.txt", "content": "x" })).is_ok());
        let none = Reach { works: false, ..reach };
        assert!(none.plan("write_file", &json!({ "path": "x.txt", "content": "x" })).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_source_cannot_turn_into_a_link() {
        let (_t, base) = folder();
        let reach = Reach { root: base.join("work"), works: true, sources: named(None, &[base.join("a/notes.txt")]) };
        std::fs::remove_file(base.join("a/notes.txt")).unwrap();
        assert!(reach.find("@notes.txt").is_err());
        std::os::unix::fs::symlink(base.join("private.txt"), base.join("a/notes.txt")).unwrap();
        assert!(reach.find("@notes.txt").is_err());
    }

    #[test]
    fn gives_each_text_once_until_it_changes() {
        let (_t, base) = folder();
        std::fs::write(base.join("long.txt"), format!("Start.\n{}The deposit is 900 EUR.\n", "Nothing here.\n".repeat(500))).unwrap();
        let list = named(None, &[base.join("a/notes.txt"), base.join("a/book"), base.join("long.txt")]);
        let mut s = Sources::new(list, 2_000);
        let all = s.news();
        assert_eq!(all.iter().map(|p| p.0.as_str()).collect::<Vec<_>>(), ["Context: @notes.txt", "Context: @book", "Context: @long.txt"]);
        assert!(all[0].1.contains("Call Ana") && all[1].1.contains("one.md") && all[2].1.contains("only the start"));
        assert!(all.iter().map(|p| p.1.len()).sum::<usize>() < 2_600);
        assert_eq!(s.held().iter().map(|h| h.whole).collect::<Vec<_>>(), [true, false, false]);
        assert!(s.news().is_empty());
        assert!(s.related("How much is the deposit?").contains("900 EUR") && s.related("What is the fee?").contains("--- @book/one.md, from line 1 ---"));

        std::fs::write(base.join("a/notes.txt"), "Call Ana and Bo").unwrap();
        let new = s.news();
        assert!(new.len() == 1 && new[0].1.contains("Ana and Bo") && new[0].1.contains("changed since"));
        std::fs::remove_file(base.join("a/notes.txt")).unwrap();
        assert!(s.news()[0].1.contains("not there any more") && s.held()[0].problem.is_some());
        s.forget();
        assert_eq!(s.news().len(), 3);
    }

    #[test]
    fn refuses_what_it_cannot_read() {
        let (_t, base) = folder();
        std::fs::write(base.join("photo.jpg"), [0xff, 0xd8, 0, 1]).unwrap();
        assert!(check(&base.join("photo.jpg")).is_err() && check(&base.join("gone")).is_err() && check(Path::new("/")).is_err());
        assert_eq!(check(&base.join("a/notes.txt")).unwrap(), base.join("a/notes.txt"));
        assert!(check(&base.join("a")).is_ok());
    }
}
