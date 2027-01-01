//! Saved threads: one folder each, with the conversation as JSON and the
//! copies for "Undo". They stay on this computer until the user deletes them.

use anyhow::{bail, Context, Result};
use kothar_core::policy::Mode;
use kothar_core::steps::{Kind, Step};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Thread {
    pub id: String,
    pub title: String,
    /// `None` for a plain chat.
    pub folder: Option<PathBuf>,
    /// The model used last.
    pub model: String,
    /// The skills that are on, by id.
    pub skills: Vec<String>,
    /// Files and folders the user added for reading. Only where they are.
    pub sources: Vec<PathBuf>,
    pub mode: Mode,
    /// Files that were made in it, the oldest first.
    pub made: Vec<PathBuf>,
    /// For a side chat: the main one it belongs to.
    pub parent: Option<String>,
    /// For a side chat: the one it was started from, and how many of its turns there were.
    pub from: Option<(String, usize)>,
    /// Seconds since 1970.
    pub updated: u64,
    pub turns: Vec<Turn>,
    /// Files that the user put back, which the model does not know yet.
    pub undone: Vec<PathBuf>,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Turn {
    /// `None` when Kothar began, to say what a folder is about.
    pub user: Option<String>,
    pub parts: Vec<Part>,
    /// For the map.
    pub steps: Vec<Step>,
}

/// What the page showed, in order.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Part {
    Text { text: String },
    Note { text: String },
    /// Files that are new after a message.
    Made { files: Vec<PathBuf> },
    /// Files the model looked at.
    Tool { name: String, args: serde_json::Value },
    /// A change or command the user decided on, or the Auto mode.
    Decided {
        what: String,
        allowed: bool,
        #[serde(default)]
        auto: bool,
    },
}

/// Shown in a turn that the user put back.
pub const UNDONE: &str = "Undone. The files are as they were.";

/// A thread in the list.
#[derive(serde::Serialize)]
pub struct Head {
    id: String,
    title: String,
    folder: Option<PathBuf>,
    updated: u64,
    /// Where the search words are, if not in the title.
    found: Option<String>,
    parent: Option<String>,
    /// Its side chats, the oldest first.
    sides: Vec<Head>,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Turn {
    pub fn add_text(&mut self, more: &str) {
        if let Some(Part::Text { text }) = self.parts.last_mut() {
            text.push_str(more);
        } else {
            self.parts.push(Part::Text { text: more.into() });
        }
    }

    /// The whole answer so far, in place of what was there.
    pub fn replace_text(&mut self, new: String) {
        self.parts.retain(|p| !matches!(p, Part::Text { .. }));
        self.parts.push(Part::Text { text: new });
    }

    /// `sources` are the names of what the user added. Their text stays out:
    /// Kothar keeps only where they are.
    pub fn set_step(&mut self, step: &Step, sources: &[String]) {
        let mut step = step.clone();
        let theirs = |n: &String| step.title.contains(n.as_str()) || step.detail.contains(n.as_str());
        if matches!(step.kind, Kind::Given | Kind::Tool) && sources.iter().any(theirs) {
            step.detail = "This has text from something you added. Kothar keeps only the path of it, so the text is not saved here.".into();
        }
        let step = &step;
        match self.steps.iter_mut().find(|s| s.id == step.id) {
            Some(s) => *s = step.clone(),
            None => self.steps.push(step.clone()),
        }
    }

    /// Whether the user put the files of this turn back.
    pub fn undone(&self) -> bool {
        self.parts.iter().any(|p| matches!(p, Part::Note { text } if text == UNDONE))
    }

    pub fn reply(&self) -> String {
        let texts = self.parts.iter().filter_map(|p| if let Part::Text { text } = p { Some(text.trim()) } else { None });
        texts.collect::<Vec<_>>().join("\n\n")
    }
}

impl Thread {
    /// Goes on from `other` in a chat of its own. There is one level only, so
    /// from a side chat this starts another one next to it.
    pub fn beside(other: &Thread) -> Self {
        Self {
            sources: other.sources.clone(),
            mode: other.mode,
            skills: other.skills.clone(),
            parent: Some(other.parent.clone().unwrap_or_else(|| other.id.clone())),
            from: Some((other.id.clone(), other.turns.len())),
            ..Self::new(other.folder.clone())
        }
    }

    pub fn new(folder: Option<PathBuf>) -> Self {
        static LAST: std::sync::Mutex<u128> = std::sync::Mutex::new(0);
        let mut last = LAST.lock().unwrap();
        let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
        *last = time.max(*last + 1);
        Self { id: format!("t{last}"), folder, updated: now(), ..Default::default() }
    }

    /// Nothing worth keeping happens before the user writes something.
    pub fn save(&mut self, all: &Path) -> Result<()> {
        let Some(first) = self.turns.iter().find_map(|t| t.user.as_ref()) else { return Ok(()) };
        if self.title.is_empty() {
            self.title = title(first);
        }
        let dir = place(all, &self.id)?;
        std::fs::create_dir_all(&dir)?;
        // Next to it first, so a crash cannot leave half a file.
        let new = dir.join("thread.json.new");
        std::fs::write(&new, serde_json::to_vec(self)?)?;
        Ok(std::fs::rename(new, dir.join("thread.json"))?)
    }

    /// Keeps where the new files are, and follows the ones that were renamed.
    pub fn note_made(&mut self, files: &[PathBuf], moved: &[(PathBuf, PathBuf)]) {
        for (from, to) in moved {
            for m in self.made.iter_mut().filter(|m| *m == from) {
                *m = to.clone();
            }
        }
        for f in files {
            self.made.retain(|m| m != f);
            self.made.push(f.clone());
        }
    }

    pub fn as_markdown(&self) -> String {
        let mut out = format!("# {}\n", self.title);
        if let Some(f) = &self.folder {
            out += &format!("\nFolder: {}\n", f.display());
        }
        for t in &self.turns {
            if let Some(user) = &t.user {
                out += &format!("\n## You\n\n{user}\n");
            }
            out += "\n## Kothar\n";
            for p in &t.parts {
                out += &match p {
                    Part::Text { text } => format!("\n{}\n", text.trim()),
                    Part::Note { text } => format!("\n_{text}_\n"),
                    Part::Made { files } => format!("\n_Made: {}_\n", files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join(", ")),
                    Part::Tool { .. } => String::new(),
                    Part::Decided { what, auto: true, .. } => format!("\n_Changed in Auto mode: {what}_\n"),
                    Part::Decided { what, allowed, .. } => format!("\n_{}: {what}_\n", if *allowed { "You allowed" } else { "You did not allow" }),
                };
            }
        }
        out
    }
}

/// The folder of one thread. The id comes from the page, so it is checked.
pub fn place(all: &Path, id: &str) -> Result<PathBuf> {
    if !id.starts_with('t') || !id[1..].bytes().all(|b| b.is_ascii_digit()) || id.len() < 2 {
        bail!("Kothar does not know that thread.");
    }
    Ok(all.join(id))
}

pub fn read(all: &Path, id: &str) -> Result<Thread> {
    let text = std::fs::read(place(all, id)?.join("thread.json")).context("That thread is no longer there.")?;
    serde_json::from_slice(&text).context("That thread is damaged and cannot be opened.")
}

/// Also deletes its side chats.
pub fn delete(all: &Path, id: &str) -> Result<()> {
    let dir = place(all, id)?;
    for side in every(all).filter(|t| t.parent.as_deref() == Some(id)) {
        std::fs::remove_dir_all(place(all, &side.id)?)?;
    }
    if dir.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    Ok(())
}

/// A file that a chat made.
#[derive(serde::Serialize)]
pub struct Made {
    pub path: PathBuf,
    /// The chat.
    id: String,
    title: String,
    /// Seconds since 1970, when the file last changed.
    changed: u64,
    /// `None` if it is not there any more.
    size: Option<u64>,
    /// Whether "Open" makes sense for it.
    opens: bool,
}

impl Made {
    pub fn of(t: &Thread) -> Vec<Made> {
        let one = |path: &PathBuf| {
            let m = path.symlink_metadata().ok().filter(|m| m.is_file());
            let changed = m.as_ref().and_then(|m| m.modified().ok()?.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
            Made { path: path.clone(), id: t.id.clone(), title: t.title.clone(), changed, size: m.map(|m| m.len()), opens: opens(path) }
        };
        t.made.iter().rev().map(one).collect()
    }
}

/// Programs and scripts would run when they are opened, so those are only
/// shown in their folder.
pub fn opens(path: &Path) -> bool {
    let e = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    ["pdf", "docx", "xlsx", "csv", "tsv", "txt", "md", "html", "svg", "json", "png", "jpg", "jpeg", "gif", "webp"].contains(&e.as_str())
}

/// All files that chats made, the newest first.
pub fn made(all: &Path) -> Vec<Made> {
    let mut out: Vec<Made> = every(all).flat_map(|t| Made::of(&t)).collect();
    out.sort_by(|a, b| b.changed.cmp(&a.changed).then_with(|| a.path.cmp(&b.path)));
    let mut seen = std::collections::HashSet::new();
    out.retain(|m| seen.insert(m.path.clone()));
    out
}

fn every(all: &Path) -> impl Iterator<Item = Thread> + '_ {
    let dirs = std::fs::read_dir(all).into_iter().flatten().flatten();
    dirs.filter_map(|d| read(all, d.file_name().to_str()?).ok())
}

/// The threads that have all the words, the newest first. Side chats come with
/// the one they belong to, which is also there if only a side chat has the words.
pub fn list(all: &Path, search: &str) -> Vec<Head> {
    let words: Vec<String> = search.to_lowercase().split_whitespace().map(str::to_owned).collect();
    let (mut sides, mut main): (Vec<Thread>, Vec<Thread>) = every(all).partition(|t| t.parent.is_some());
    // One whose main chat is gone stands for itself.
    main.extend(sides.extract_if(.., |s| !all.join(s.parent.as_deref().unwrap_or_default()).join("thread.json").exists()));
    let mut with = HashMap::<String, Vec<Head>>::new();
    for t in sides {
        let parent = t.parent.clone().unwrap_or_default();
        if let Some(h) = head(t, &words) {
            with.entry(parent).or_default().push(h);
        }
    }
    let mut found: Vec<Head> = main
        .into_iter()
        .filter_map(|t| {
            let mut sides = with.remove(&t.id).unwrap_or_default();
            sides.sort_by(|a, b| a.id.cmp(&b.id));
            let mut h = if sides.is_empty() { head(t, &words)? } else { head(t.clone(), &words).or_else(|| head(t, &[]))? };
            h.updated = sides.iter().map(|s| s.updated).fold(h.updated, u64::max);
            h.sides = sides;
            Some(h)
        })
        .collect();
    found.sort_by(|a, b| (b.updated, &b.id).cmp(&(a.updated, &a.id)));
    found
}

/// The main chat of a thread with all its side chats, for the tabs.
pub fn family(all: &Path, id: &str) -> Option<Head> {
    list(all, "").into_iter().find(|h| h.id == id)
}

fn head(t: Thread, words: &[String]) -> Option<Head> {
    let mut found = None;
    if !words.is_empty() {
        let name = format!("{} {}", t.title, t.folder.as_ref().map_or(String::new(), |f| f.display().to_string())).to_lowercase();
        let mut said = String::new();
        for turn in &t.turns {
            said += &format!("{}\n{}\n", turn.user.as_deref().unwrap_or(""), turn.reply());
        }
        let lower = said.to_lowercase();
        if !words.iter().all(|w| name.contains(w) || lower.contains(w)) {
            return None;
        }
        if let Some(w) = words.iter().find(|w| !name.contains(*w)) {
            found = said.lines().find(|l| l.to_lowercase().contains(w)).map(|l| around(l, w));
        }
    }
    Some(Head { id: t.id, title: t.title, folder: t.folder, updated: t.updated, found, parent: t.parent, sides: Vec::new() })
}

/// A part of a line with the word in it.
fn around(line: &str, word: &str) -> String {
    let at = line.to_lowercase().find(word).map_or(0, |i| line.to_lowercase()[..i].chars().count());
    let start = at.saturating_sub(40);
    let part: String = line.chars().skip(start).take(120).collect();
    format!("{}{}", if start > 0 { "…" } else { "" }, part.trim())
}

fn title(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("Chat").trim();
    if line.chars().count() <= 60 {
        return line.into();
    }
    let cut: String = line.chars().take(60).collect();
    format!("{}…", cut.rsplit_once(' ').map_or(cut.as_str(), |x| x.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_finds_and_deletes_threads() {
        let dir = std::env::temp_dir().join(format!("kothar-threads-{}", std::process::id()));
        let mut t = Thread::new(Some("/tmp/ledger".into()));
        let mut turn = Turn::default();
        turn.add_text("A ledger.");
        t.turns.push(turn);
        t.save(&dir).unwrap();
        assert!(list(&dir, "").is_empty(), "nothing was asked yet");

        let mut turn = Turn { user: Some("Which bill is due?\nPlease".into()), ..Default::default() };
        turn.add_text("The one ");
        turn.add_text("from Müller.");
        turn.parts.push(Part::Decided { what: "a.txt".into(), allowed: true, auto: false });
        t.turns.push(turn);
        t.save(&dir).unwrap();
        let mut other = Thread::new(None);
        assert_ne!(other.id, t.id);
        other.turns.push(Turn { user: Some("Hello".into()), ..Default::default() });
        other.updated += 5;
        other.save(&dir).unwrap();

        let titles = |s: &str| list(&dir, s).into_iter().map(|h| h.title).collect::<Vec<_>>();
        assert_eq!(titles(""), ["Hello", "Which bill is due?"]);
        assert_eq!(titles("müller LEDGER"), ["Which bill is due?"]);
        assert_eq!(list(&dir, "müller")[0].found.as_deref(), Some("The one from Müller."));
        assert!(titles("nothing").is_empty());
        let back = read(&dir, &t.id).unwrap();
        assert_eq!(back.turns[1].reply(), "The one from Müller.");
        assert!(back.as_markdown().contains("## You\n\nWhich bill is due?") && back.as_markdown().contains("You allowed: a.txt"));

        for bad in ["", "t", "../x", "t1/../..", "x12"] {
            assert!(delete(&dir, bad).is_err() && read(&dir, bad).is_err(), "{bad}");
        }
        delete(&dir, &t.id).unwrap();
        assert_eq!(titles(""), ["Hello"]);
        std::fs::remove_dir_all(dir).unwrap();
        assert!(title(&"word ".repeat(40)).chars().count() <= 61);
    }

    #[test]
    fn side_chats_stay_with_the_main_one() {
        let dir = std::env::temp_dir().join(format!("kothar-sides-{}", std::process::id()));
        let said = |mut t: Thread, what: &str| {
            t.turns.push(Turn { user: Some(what.into()), ..Default::default() });
            t.save(&dir).unwrap();
            t
        };
        let mut main = Thread::new(Some("/tmp/ledger".into()));
        main.sources = vec!["/tmp/brief.pdf".into()];
        let main = said(main, "Plan the launch");
        let one = said(Thread::beside(&main), "What about the budget?");
        let two = said(Thread::beside(&one), "And the venue?");
        assert_eq!((two.parent.as_ref(), two.from.as_ref()), (Some(&main.id), Some(&(one.id.clone(), 1))));
        assert!(two.sources == main.sources && two.folder == main.folder);

        let all = list(&dir, "");
        assert_eq!((all.len(), all[0].title.as_str(), all[0].sides.len()), (1, "Plan the launch", 2));
        let some = list(&dir, "venue");
        assert_eq!((some.len(), some[0].id.as_str(), some[0].sides[0].title.as_str()), (1, main.id.as_str(), "And the venue?"));
        assert_eq!(family(&dir, &main.id).unwrap().sides.len(), 2);
        delete(&dir, &one.id).unwrap();
        assert_eq!(list(&dir, "")[0].sides.len(), 1);
        delete(&dir, &main.id).unwrap();
        assert!(read(&dir, &two.id).is_err() && list(&dir, "").is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn text_of_sources_is_not_saved() {
        let step = |title: &str, detail: &str| Step { id: 1, parent: None, kind: Kind::Given, state: kothar_core::steps::State::Done, title: title.into(), detail: detail.into(), tokens: 9 };
        let mut t = Turn::default();
        let names = ["@brief.pdf".to_owned()];
        t.set_step(&step("Context: @brief.pdf", "secret"), &names);
        assert!(!t.steps[0].detail.contains("secret") && t.steps[0].tokens == 9);
        t.set_step(&step("main.rs", "fn main"), &names);
        assert_eq!(t.steps[0].detail, "fn main");
    }
}
