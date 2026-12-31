//! Skills the user can add to a thread: the ones that come with Kothar, and
//! ones from a folder or a link. A skill is text that tells the model how to
//! do one kind of job, in the open SKILL.md format (agentskills.io).
//!
//! What a skill may touch is on its card, and `policy.rs` holds the agent to
//! it. Only the text of a skill is used. Programs that come with one are not
//! copied and never run.

use anyhow::{bail, ensure, Context, Result};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// About 5,000 tokens. More would leave a small model no room to work.
const MAX_TEXT: usize = 20_000;

/// What the agent may do besides reading the folder. It asks before each
/// change and command in any case. Nothing in Kothar gives a model the
/// internet, so no skill can have it.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize)]
pub struct Access {
    /// Change the text of files. Then it may also rename and create them.
    pub change: bool,
    pub rename: bool,
    /// Make new files, and leave the others alone.
    pub create: bool,
    pub commands: bool,
}

impl Access {
    pub const ALL: Self = Self { change: true, rename: true, create: true, commands: true };

    fn read(text: &str) -> Self {
        let has = |word: &str| text.split_whitespace().any(|w| w == word);
        let change = has("change");
        Self { change, rename: change || has("rename"), create: change || has("create"), commands: has("commands") }
    }

    /// Anything at all that touches files.
    pub fn files(self) -> bool {
        self.change || self.rename || self.create
    }

    /// In words, for the model.
    fn words(self) -> String {
        let all = [(true, "read files"), (self.change, "change files"), (self.create && !self.change, "make new files"), (self.rename && !self.change, "rename files"), (self.commands, "run commands")];
        all.iter().filter(|x| x.0).map(|x| x.1).collect::<Vec<_>>().join(", ")
    }
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Skill {
    pub id: String,
    pub title: String,
    /// What it does, in a sentence.
    pub about: String,
    /// The tab in the gallery. Empty for the user's own.
    pub group: String,
    pub access: Access,
    /// Something to say to start with. Empty if the skill names nothing.
    #[serde(rename = "try")]
    pub start: String,
    /// The tool that does the job, if the job is not just an answer.
    #[serde(skip)]
    pub tool: String,
    /// The job needs the text of the files, so Kothar gives it to the model.
    #[serde(skip)]
    pub reads: bool,
    /// The job is to compare two files, and Kothar can find the lines that differ.
    #[serde(skip)]
    pub compares: bool,
    /// Files that are there when the job is done, and a text in each.
    #[serde(skip)]
    pub makes: Vec<(String, String)>,
    /// The user added it from a folder or link. Nobody reviewed it.
    pub own: bool,
    /// The user wrote it in Kothar.
    pub mine: bool,
    /// The number its icon is drawn from, for one the user wrote.
    pub icon: Option<u32>,
    /// What the model is told.
    pub text: String,
}

impl Skill {
    /// If the user says what this skill offers to say. Gives what comes after it.
    pub fn started<'a>(&self, asked: &'a str) -> Option<&'a str> {
        let start = self.start.trim_end_matches(':');
        if start.is_empty() || !asked.get(..start.len())?.eq_ignore_ascii_case(start) {
            return None;
        }
        Some(asked[start.len()..].trim_start_matches(':').trim())
    }

    /// Different once the user has edited it, so that the model is told again.
    pub fn known_as(&self) -> String {
        format!("{} {}", self.id, hash(&self.text))
    }

    /// Whether to tell the model about it with this message. A small model
    /// uses what it is told for everything, and then puts a shopping list
    /// under "Decisions". So it is left out if the user asks for some other
    /// change. The user's own skills are always in: Kothar cannot judge them.
    fn fits(&self, asked: &str) -> bool {
        if self.own || self.started(asked).is_some() || !crate::project::asks_for_a_change(asked) {
            return true;
        }
        // Not the names of files: notes.txt can be a shopping list.
        let plain: Vec<&str> = asked.split_whitespace().filter(|w| !w.trim_end_matches(|c: char| !c.is_alphanumeric()).contains('.')).collect();
        let mine = crate::project::stems(&format!("{} {} {}", self.title, self.about, self.start));
        crate::project::stems(&plain.join(" ")).iter().any(|w| mine.contains(w))
    }
}

const GALLERY: &[&str] = &[
    include_str!("../../../skills/invoice-sorter/SKILL.md"),
    include_str!("../../../skills/meeting-notes/SKILL.md"),
    include_str!("../../../skills/table-maker/SKILL.md"),
    include_str!("../../../skills/code-reviewer/SKILL.md"),
    include_str!("../../../skills/file-namer/SKILL.md"),
    include_str!("../../../skills/test-fixer/SKILL.md"),
    include_str!("../../../skills/agent-readable-logs/SKILL.md"),
    include_str!("../../../skills/contract-reader/SKILL.md"),
    include_str!("../../../skills/plain-words/SKILL.md"),
    include_str!("../../../skills/compare-documents/SKILL.md"),
    include_str!("../../../skills/readme-writer/SKILL.md"),
    include_str!("../../../skills/email-writer/SKILL.md"),
    include_str!("../../../skills/quote-finder/SKILL.md"),
];

/// Programs that come with a skill of the gallery: the skill, the place in the
/// project and the text. Kothar puts one there before the model starts, because
/// small models write their own in its place. The user sees it whole and allows
/// it, as with any file.
pub const PROGRAMS: &[(&str, &str, &str)] = &[("agent-readable-logs", "scripts/logs.py", include_str!("../../../skills/agent-readable-logs/logs.py"))];

/// The user's own first, then the gallery.
pub fn all(own: &Path) -> Vec<Skill> {
    let dirs = std::fs::read_dir(own).into_iter().flatten().flatten();
    let mut out: Vec<Skill> = dirs
        .filter_map(|d| {
            let id = d.file_name().into_string().ok().filter(|id| is_own(id))?;
            let mut s = parse(&std::fs::read_to_string(d.path().join("SKILL.md")).ok()?, true).ok()?;
            s.mine = d.path().join(MINE).exists();
            s.id = id;
            Some(s)
        })
        .collect();
    out.sort_by(|a, b| a.title.cmp(&b.title));
    out.extend(GALLERY.iter().map(|t| parse(t, false).expect("a good gallery skill")));
    if crate::edition::store() {
        out = without_commands(out);
    }
    out
}

/// For the App Store edition: a skill of the gallery that has to run something
/// is not there, and one of the user's works without.
fn without_commands(mut all: Vec<Skill>) -> Vec<Skill> {
    all.retain(|s| s.own || !s.access.commands);
    all.iter_mut().for_each(|s| s.access.commands = false);
    all
}

/// The skills with these ids. One that was removed meanwhile is left out.
pub fn chosen(own: &Path, ids: &[String]) -> Vec<Skill> {
    if ids.is_empty() {
        return Vec::new();
    }
    all(own).into_iter().filter(|s| ids.contains(&s.id)).collect()
}

/// What the agent may do with these skills on, for this message: what any
/// skill at work may. If none of them has to do with it, they set no limit,
/// or a skill that only reads would stand in the way of all other work.
pub fn access(on: &[Skill], asked: &str) -> Access {
    let at_work: Vec<&Skill> = on.iter().filter(|s| s.fits(asked)).collect();
    if at_work.is_empty() {
        return Access::ALL;
    }
    let any = |f: fn(&Access) -> bool| at_work.iter().any(|s| f(&s.access));
    Access { change: any(|a| a.change), rename: any(|a| a.rename), create: any(|a| a.create), commands: any(|a| a.commands) }
}

/// What a model must be told about its skills with the next message. `known`
/// are the ones it was told about, and is brought up to date.
///
/// The word "skill" is kept out: goose has skills of its own, and a small
/// model then tries to load one. Each part has a title, for the map.
pub fn brief(on: &[Skill], asked: &str, known: &mut Vec<String>, tools: bool) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let titles = |some: &[&Skill]| some.iter().map(|s| format!("\"{}\"", s.title)).collect::<Vec<_>>().join(", ");
    let (still, new): (Vec<&Skill>, Vec<&Skill>) = on.iter().filter(|s| s.fits(asked)).partition(|s| known.contains(&s.known_as()));
    for s in &new {
        out.push((
            format!("Skill: {}", s.title),
            format!("This is how to do the job \"{}\" ({}) If the message is about something else, work as always and leave this out.\n\n{}\n", s.title, s.about, s.text),
        ));
    }
    if !still.is_empty() {
        out.push(("Reminder of the skills".into(), format!("Go on to do {} the way you were told.\n", titles(&still))));
    }
    let all: Vec<&Skill> = on.iter().collect();
    if known.iter().any(|id| !on.iter().any(|s| id.split(' ').next() == Some(&s.id))) {
        let left = if on.is_empty() { "Work as always again".into() } else { format!("The only special jobs now are {}", titles(&all)) };
        out.push(("A skill was turned off".into(), format!("{left}. Forget how to do the other jobs.\n")));
    }
    let access = access(on, asked);
    if tools && access != Access::ALL {
        out.push((
            "What the skills may do".into(),
            format!("Now you can only {}. If the user asks for more, say that they can turn off {} at the message box.\n", access.words(), titles(&all)),
        ));
    }
    known.retain(|id| on.iter().any(|s| s.known_as() == *id));
    known.extend(new.iter().map(|s| s.known_as()));
    out
}

/// Reads the text of a SKILL.md.
fn parse(text: &str, own: bool) -> Result<Skill> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let (head, body) = text
        .strip_prefix("---\n")
        .and_then(|t| t.split_once("\n---"))
        .context("This is not a skill: its SKILL.md does not start with a name and a description.")?;
    let body = body.split_once('\n').map_or("", |b| b.1).trim();
    let head = fields(head);
    let get = |name: &str| head.get(name).map(|v| v.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default();
    let (name, about) = (get("name"), get("description"));
    ensure!(!name.is_empty() && !about.is_empty(), "This skill has no name or no description.");
    ensure!(!body.is_empty(), "This skill is empty: it has a name, but no instructions.");
    ensure!(
        body.len() <= MAX_TEXT,
        "This skill is too long for a model on this computer: {} characters, and {MAX_TEXT} is the most.",
        body.len()
    );
    let slug: Vec<String> = name.to_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).filter(|p| !p.is_empty()).map(str::to_owned).collect();
    ensure!(name.chars().any(char::is_alphanumeric), "This skill has no name that Kothar can use.");
    // A name in another script still needs an id that is a safe folder name.
    let slug = if slug.is_empty() { hash(&name) } else { slug.join("-").chars().take(60).collect() };
    let title = if own && name.chars().any(|c| !matches!(c, 'a'..='z' | '0'..='9' | '-' | '_')) {
        // Already written for people.
        let mut c = name.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default().chars().take(60).collect()
    } else if own || get("kothar-title").is_empty() {
        let words = name.replace(['-', '_'], " ");
        let mut c = words.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default().chars().take(60).collect()
    } else {
        get("kothar-title").chars().take(60).collect()
    };
    // One that does not say what it needs gets what a thread has without it.
    let access = match head.get("kothar-access") {
        Some(a) => Access::read(a),
        None => Access::ALL,
    };
    Ok(Skill {
        id: if own { format!("own-{slug}") } else { slug },
        title,
        about: about.chars().take(400).collect(),
        group: if own { String::new() } else { get("kothar-group") },
        access,
        start: get("kothar-try").chars().take(120).collect(),
        tool: if own { String::new() } else { get("kothar-tool") },
        reads: !own && !get("kothar-reads").is_empty(),
        compares: !own && get("kothar-reads") == "two files",
        makes: if own { Vec::new() } else { get("kothar-makes").split_whitespace().filter_map(|m| m.split_once('|')).map(|(f, t)| (f.into(), t.into())).collect() },
        own,
        mine: false,
        icon: get("kothar-icon").parse().ok(),
        // The user reads this before they add it, so it holds nothing unseen.
        text: crate::guard::clean(body),
    })
}

/// The part of YAML that skills use: `name: value`, quoted or not, or over
/// several lines. Names inside `metadata` count like the others.
fn fields(head: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::<String, String>::new();
    let mut last: Option<(String, usize, bool)> = None; // Name, how far in, and if it is a block of text.
    for line in head.lines() {
        let deep = line.len() - line.trim_start().len();
        let named = line.trim().split_once(':').filter(|(k, v)| {
            !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c)) && (v.is_empty() || v.starts_with(' '))
        });
        if let Some((name, at, block)) = &last {
            let parent = out.get(name).is_some_and(String::is_empty) && !block;
            if deep > *at && !(parent && named.is_some()) || line.trim().is_empty() {
                let value = out.get_mut(name).expect("just added");
                value.push(' ');
                value.push_str(line.trim());
                continue;
            }
        }
        if let Some((name, value)) = named {
            let value = value.trim();
            let block = value.starts_with(['|', '>']);
            out.entry(name.into()).or_insert(if block { String::new() } else { value.into() });
            last = Some((name.into(), deep, block));
        }
    }
    for v in out.values_mut() {
        let t = v.trim();
        *v = match t.chars().next() {
            Some(q @ ('"' | '\'')) if t.len() > 1 && t.ends_with(q) => {
                let inner = &t[1..t.len() - 1];
                if q == '"' { inner.replace("\\\"", "\"") } else { inner.replace("''", "'") }
            }
            _ => t.into(),
        };
    }
    out
}

/// A skill to look at before it is added.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Found {
    pub skill: Skill,
    /// Other files that come with it. They are not used.
    pub others: usize,
    /// A line that no honest skill needs, such as one that hides something
    /// from the user.
    pub doubt: Option<String>,
    #[serde(skip)]
    file: String,
}

/// Reads a skill from a folder, a SKILL.md, or a link to GitHub. Adds nothing.
pub fn look(from: &str) -> Result<Found> {
    let from = from.trim();
    ensure!(!from.is_empty(), "Paste a link to a skill, or choose its folder.");
    let link = from.contains("://") || from.starts_with("github.com/");
    ensure!(!link || !crate::edition::store(), "This edition of Kothar takes no links. Download the skill in your browser and choose its folder.");
    let (file, others) = if link {
        (get(&raw_link(from)?)?, 0)
    } else {
        let path = PathBuf::from(from);
        let file = if path.is_dir() { path.join("SKILL.md") } else { path };
        ensure!(file.file_name().is_some_and(|n| n.eq_ignore_ascii_case("SKILL.md")), "Choose the folder of a skill, or its SKILL.md file.");
        let size = file.metadata().context("There is no SKILL.md in this folder, so it is not a skill.")?.len();
        ensure!(size <= MAX_FILE, "This SKILL.md is too large.");
        let text = std::fs::read_to_string(&file).context("Kothar could not read this SKILL.md.")?;
        let others = file.parent().map_or(0, |d| crate::tools::files(d).len().saturating_sub(1));
        (text, others)
    };
    Ok(Found { skill: parse(&file, true)?, others, doubt: crate::guard::find(&file), file })
}

/// In the folder of a skill that the user wrote in Kothar.
const MINE: &str = "made-here";

/// Keeps a copy of a skill the user looked at. Returns its id. It takes the
/// place of an older copy, but never of one that the user wrote.
pub fn add(own: &Path, found: &Found) -> Result<String> {
    let id = free(&found.skill.id, |id| own.join(id).join(MINE).exists());
    write(own, &id, &found.file)?;
    Ok(id)
}

fn free(id: &str, taken: impl Fn(&str) -> bool) -> String {
    std::iter::once(id.to_owned()).chain((2..).map(|n| format!("{id}-{n}"))).find(|id| !taken(id)).expect("some number is free")
}

fn write(own: &Path, id: &str, file: &str) -> Result<()> {
    let dir = own.join(id);
    std::fs::create_dir_all(&dir)?;
    // Next to it first, so a crash cannot leave half a file.
    let new = dir.join("SKILL.md.new");
    std::fs::write(&new, file)?;
    Ok(std::fs::rename(new, dir.join("SKILL.md"))?)
}

/// A skill as the user writes it in the form.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Draft {
    /// Of the one that is changed. `None` for a new one.
    pub id: Option<String>,
    pub name: String,
    pub about: String,
    pub text: String,
    /// As in `kothar-access`.
    pub access: String,
    pub icon: u32,
}

/// Fills in the form from a Markdown file: a skill, or any text.
pub fn from_file(path: &Path) -> Result<Draft> {
    let md = path.extension().is_some_and(|e| ["md", "markdown", "txt"].iter().any(|x| e.eq_ignore_ascii_case(x)));
    ensure!(md && path.is_file(), "Choose a Markdown file, with a name that ends in .md.");
    ensure!(path.metadata()?.len() <= MAX_FILE, "This file is too large for a skill.");
    let text = std::fs::read_to_string(path).context("Kothar could not read this file as text.")?;
    if let Ok(s) = parse(&text, true) {
        let access = if s.access == Access::ALL { "read change commands" } else if s.access.change { "read change" } else { "read" };
        return Ok(Draft { id: None, name: s.title, about: s.about, text: s.text, access: access.into(), icon: s.icon.unwrap_or_default() });
    }
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n").trim().to_owned();
    let heading = text.lines().find_map(|l| l.strip_prefix("# ")).map(str::trim).filter(|h| !h.is_empty());
    let name = heading.map_or_else(|| path.file_stem().unwrap_or_default().to_string_lossy().replace(['-', '_'], " "), str::to_owned);
    Ok(Draft { name: name.chars().take(60).collect(), text, access: "read change".into(), ..Default::default() })
}

/// Keeps a skill the user wrote, as a SKILL.md like any other. Returns its id.
pub fn save(own: &Path, d: &Draft) -> Result<String> {
    let line = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    // A whole SKILL.md in the field: its head is not for the model.
    let whole = d.text.trim().replace("\r\n", "\n");
    let head = whole.strip_prefix("---\n").and_then(|t| t.split_once("\n---\n")).filter(|t| t.0.lines().any(|l| l.starts_with("name:")));
    let (name, text) = (line(&d.name), head.map_or(whole.as_str(), |h| h.1).trim());
    ensure!(!name.is_empty(), "Give the skill a name.");
    ensure!(name.chars().count() <= 60, "The name is too long. 60 letters is the most.");
    ensure!(!text.is_empty(), "Write what the skill should do, or choose an .md file.");
    let about = match line(&d.about) {
        a if a.is_empty() => {
            let first = text.lines().map(|l| l.trim_start_matches(['#', '-', '*', ' ']).trim()).find(|l| !l.is_empty() && *l != name).unwrap_or(&name);
            first.chars().take(140).collect()
        }
        a => a,
    };
    let quote = |t: &str| format!("\"{}\"", t.replace('"', "\\\""));
    let words: Vec<&str> = d.access.split_whitespace().filter(|w| ["read", "change", "commands"].contains(w)).collect();
    let file = format!(
        "---\nname: {}\ndescription: {}\nmetadata:\n  kothar-access: {}\n  kothar-icon: {}\n---\n{text}\n",
        quote(&name), quote(&about), quote(&words.join(" ")), d.icon
    );
    let skill = parse(&file, true)?;
    if let Some(id) = &d.id {
        ensure!(is_own(id) && own.join(id).join("SKILL.md").exists(), "Kothar does not know that skill.");
        write(own, id, &file)?;
        return Ok(id.clone());
    }
    let id = free(&skill.id, |id| own.join(id).exists());
    write(own, &id, &file)?;
    std::fs::write(own.join(&id).join(MINE), "")?;
    Ok(id)
}

fn hash(text: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(text).iter().take(6).map(|b| format!("{b:02x}")).collect()
}

/// Deletes Kothar's copy of one of the user's own skills.
pub fn remove(own: &Path, id: &str) -> Result<()> {
    if !is_own(id) {
        bail!("Kothar does not know that skill.");
    }
    let dir = own.join(id);
    if dir.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    Ok(())
}

/// The id comes from the page, so it is checked before it becomes a path.
fn is_own(id: &str) -> bool {
    id.strip_prefix("own-").is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
}

const MAX_FILE: u64 = 200_000;

/// Where the text behind a GitHub link is. Only GitHub, and only its own
/// address for files, so that a link cannot reach something on the user's network.
fn raw_link(link: &str) -> Result<String> {
    const HELP: &str = "Kothar can add skills from GitHub. Paste the link to the skill's folder there.";
    let rest = link.split_once("://").map_or(link, |x| if x.0 == "https" { x.1 } else { "" });
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = rest.split('/').filter(|p| !p.is_empty()).collect();
    ensure!(!parts.iter().any(|p| p.starts_with('.') && p.chars().all(|c| c == '.')), HELP);
    let (repo, path): (&[&str], &[&str]) = match parts[..] {
        ["github.com" | "www.github.com", _, _] => (&parts[1..3], &["HEAD"]),
        ["github.com" | "www.github.com", _, _, "tree" | "blob" | "raw", _, ..] => (&parts[1..3], &parts[4..]),
        ["raw.githubusercontent.com", _, _, _, ..] => (&parts[1..3], &parts[3..]),
        _ => bail!(HELP),
    };
    let mut out = format!("https://raw.githubusercontent.com/{}/{}", repo.join("/").trim_end_matches(".git"), path.join("/"));
    if !path.last().is_some_and(|p| p.eq_ignore_ascii_case("SKILL.md")) {
        out += "/SKILL.md";
    }
    Ok(out)
}

fn get(url: &str) -> Result<String> {
    let http = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .user_agent(concat!("Kothar/", env!("CARGO_PKG_VERSION")))
            .timeout_global(Some(Duration::from_secs(20)))
            .max_redirects(0)
            .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
            .build(),
    );
    let mut reply = match http.get(url).call() {
        Ok(r) if r.status() == 200 => r,
        Ok(_) | Err(ureq::Error::StatusCode(404)) => {
            bail!("There is no SKILL.md at this link. If the project has several skills, open the folder of one on GitHub and copy that link.")
        }
        Err(e) => return Err(e).context("Kothar could not open the link. Check your internet connection, then try again"),
    };
    let mut text = String::new();
    reply.body_mut().as_reader().take(MAX_FILE).read_to_string(&mut text).context("What is at this link is not text.")?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gallery_is_complete() {
        let all = all(Path::new("/nowhere"));
        assert_eq!(all.len(), GALLERY.len());
        let folders = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../skills")).unwrap().flatten();
        let in_folder = folders.filter(|d| !d.file_name().to_string_lossy().starts_with("folder-")).count();
        assert_eq!(in_folder, GALLERY.len(), "a skill in skills/ is not in the gallery");
        for s in &all {
            assert!(!s.own && !s.start.is_empty() && !s.title.contains('-') && s.about.len() < 100, "{s:?}");
            assert!(["Documents", "Writing", "Research", "Code"].contains(&s.group.as_str()), "{s:?}");
            assert!(s.text.len() < 1_500, "{} is long for a small model: {}", s.id, s.text.len());
            // A skill that says to use a tool must be allowed to.
            for (tool, can) in [("move_file", s.access.rename), ("write_file", s.access.create), ("edit_file", s.access.change), ("run_command", s.access.commands)] {
                assert!(can || !s.text.contains(tool), "{} uses {tool}", s.id);
            }
        }
        // Each job must be recognized from the button, and end in a tool it may use.
        for s in &all {
            assert_eq!(s.started(&format!("{} Now", s.start.to_uppercase())), Some("Now"), "{}", s.id);
            assert!(["", "move_file", "write_file", "run_command"].contains(&s.tool.as_str()) && (s.tool.is_empty() || s.access.files()), "{}", s.id);
        }
        assert_eq!(all[0].started("What do I owe?"), None);
        assert_eq!(all[0].started("Rename the invoices by date and sendé"), None);
        let runs: Vec<_> = all.iter().filter(|s| s.access.commands).map(|s| s.id.as_str()).collect();
        assert_eq!(runs, ["test-fixer", "agent-readable-logs"]);
    }

    #[test]
    fn reads_the_ways_people_write_skills() {
        let s = parse("---\r\nname: pdf_tools\r\ndescription: >-\r\n  Reads PDFs.\r\n  Use when: asked.\r\n\r\nlicense: MIT\r\n---\r\n# Hi\r\n\r\n---\r\nmore\r\n", true).unwrap();
        assert_eq!((s.id.as_str(), s.title.as_str(), s.about.as_str()), ("own-pdf-tools", "Pdf tools", "Reads PDFs. Use when: asked."));
        assert_eq!((s.text.as_str(), s.access), ("# Hi\n\n---\nmore", Access::ALL));
        let s = parse("---\nname: \"a b\"\ndescription: 'It''s: fine'\nmetadata:\n  author: x\n  kothar-access: \"read\"\n  kothar-title: Made by Kothar\n---\nDo it", true).unwrap();
        assert_eq!((s.title.as_str(), s.about.as_str()), ("A b", "It's: fine"));
        assert!(s.own && s.group.is_empty() && s.access == Access::default());
        for bad in ["", "# Just text", "---\nname: x\n---\nbody", "---\nname: x\ndescription: y\n---\n", "---\nname: ../..\ndescription: y\n---\nz"] {
            assert!(parse(bad, true).is_err(), "{bad:?}");
        }
        assert!(parse(&format!("---\nname: x\ndescription: y\n---\n{}", "a".repeat(MAX_TEXT + 1)), true).is_err());
    }

    #[test]
    fn adds_and_removes_the_users_own() {
        let t = tempfile::tempdir().unwrap();
        let (from, own) = (t.path().join("from"), t.path().join("own"));
        std::fs::create_dir_all(from.join("scripts")).unwrap();
        assert!(look(from.to_str().unwrap()).unwrap_err().to_string().contains("not a skill"));
        std::fs::write(from.join("SKILL.md"), "---\nname: invoice-sorter\ndescription: Mine.\n---\nDo it").unwrap();
        std::fs::write(from.join("scripts/a.py"), "x").unwrap();
        let found = look(from.to_str().unwrap()).unwrap();
        assert_eq!(found.others, 1);
        let id = add(&own, &found).unwrap();
        assert_eq!(all(&own).len(), GALLERY.len() + 1);
        // It does not take the place of the one in the gallery.
        assert_eq!(chosen(&own, &[id.clone(), "invoice-sorter".into(), "gone".into()]).len(), 2);
        assert!(!own.join(&id).join("scripts").exists());
        assert!(remove(&own, "own-../from").is_err() && remove(&own, "invoice-sorter").is_err());
        remove(&own, &id).unwrap();
        assert_eq!(all(&own).len(), GALLERY.len());
    }

    #[test]
    fn the_app_store_edition_has_no_commands() {
        let all = without_commands(all(Path::new("")));
        assert!(all.len() >= 10 && all.iter().all(|s| !s.access.commands) && !all.iter().any(|s| s.id == "test-fixer"));
    }

    #[test]
    fn only_opens_github() {
        let raw = "https://raw.githubusercontent.com/a/b/";
        for (link, want) in [
            ("https://github.com/a/b", "HEAD/SKILL.md"),
            ("github.com/a/b.git", "HEAD/SKILL.md"),
            ("https://github.com/a/b/tree/main/skills/pdf/?x=1", "main/skills/pdf/SKILL.md"),
            ("https://github.com/a/b/blob/main/skills/pdf/SKILL.md", "main/skills/pdf/SKILL.md"),
            ("https://raw.githubusercontent.com/a/b/main/SKILL.md", "main/SKILL.md"),
        ] {
            assert_eq!(raw_link(link).unwrap(), format!("{raw}{want}"));
        }
        for bad in ["http://github.com/a/b", "https://github.com/a", "https://example.com/a/b", "https://localhost/a/b/c", "https://github.com/a/b/tree/../../c", "https://github.com@evil.com/a/b"] {
            assert!(raw_link(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn keeps_a_skill_the_user_wrote() {
        let t = tempfile::tempdir().unwrap();
        let own = t.path().join("own");
        let mut d = Draft { name: "My \"weekly\" report: short".into(), text: "# Report\n\nWrite five lines.\n---\nNo more.".into(), access: "read".into(), icon: 77, ..Default::default() };
        let id = save(&own, &d).unwrap();
        let get = |id: &str| all(&own).into_iter().find(|s| s.id == id).unwrap();
        let s = get(&id);
        assert_eq!((s.title.as_str(), s.about.as_str(), s.text.as_str(), s.icon), (d.name.as_str(), "Report", d.text.as_str(), Some(77)));
        assert!(s.own && s.mine && s.access == Access::default());
        let other = Found { skill: parse(&format!("---\nname: {id}\ndescription: x\n---\ny"), true).map(|s| Skill { id: id.clone(), ..s }).unwrap(), others: 0, doubt: None, file: "---\nname: a\ndescription: x\n---\ny".into() };
        let added = add(&own, &other).unwrap();
        assert!(added != id && !get(&added).mine && get(&id).text == d.text, "one from outside never replaces it");
        remove(&own, &added).unwrap();
        assert_eq!(save(&own, &d).unwrap(), format!("{id}-2"), "the first one stays");
        d.id = Some(id.clone());
        d.about = "Five lines".into();
        d.access = "read change".into();
        assert_eq!(save(&own, &d).unwrap(), id);
        assert!(get(&id).about == "Five lines" && get(&id).access.change && !get(&id).access.commands);
        assert!(save(&own, &Draft { id: Some("../x".into()), ..d.clone() }).is_err() && save(&own, &Draft { text: " ".into(), id: None, ..d.clone() }).is_err());
        let urdu = save(&own, &Draft { name: "خط لکھیں".into(), id: None, ..d }).unwrap();
        assert!(is_own(&urdu) && get(&urdu).title == "خط لکھیں");

        let plain = t.path().join("tidy-notes.md");
        std::fs::write(&plain, "Make notes tidy.").unwrap();
        let got = from_file(&plain).unwrap();
        assert_eq!((got.name.as_str(), got.text.as_str()), ("tidy notes", "Make notes tidy."));
        assert_eq!(from_file(&own.join(&id).join("SKILL.md")).unwrap().icon, 77);
        assert!(from_file(&t.path().join("photo.png")).is_err());
    }

    #[test]
    fn a_skill_stays_out_of_other_work() {
        let all = all(Path::new("/nowhere"));
        let fits = |id: &str, asked: &str| all.iter().find(|s| s.id == id).unwrap().fits(asked);
        for other in ["Fix the spelling mistake in notes.txt.", "Add this line to the end of log.md: - Wednesday: varnished", "Create a file called todo.md with these items: Buy paint, Call Sam."] {
            assert!(!fits("meeting-notes", other), "{other}");
        }
        for mine in ["Please go through call.txt", "Write the decisions to a file", "Turn the notes into decisions and next steps", "and april?"] {
            assert!(fits("meeting-notes", mine), "{mine}");
        }
        assert!(fits("invoice-sorter", "Rename all invoices") && fits("test-fixer", "Fix the failing login") && !fits("table-maker", "Rename a.txt to b.txt"));
    }

    #[test]
    fn tells_the_model_only_what_is_new() {
        let all = all(Path::new("/nowhere"));
        let one = |id: &str| all.iter().find(|s| s.id == id).unwrap().clone();
        let (review, tests) = (one("code-reviewer"), one("test-fixer"));
        let mut known = Vec::new();
        assert!(brief(&[], "Hi", &mut known, true).is_empty());
        let text = |b: Vec<(String, String)>| b.into_iter().map(|x| x.1).collect::<String>();
        let first = text(brief(std::slice::from_ref(&review), "Hi", &mut known, true));
        assert!(first.contains(&review.text) && first.contains("you can only read files. "));
        let second = text(brief(&[review.clone(), tests.clone()], "Hi", &mut known, true));
        assert!(!second.contains(&review.text) && second.contains("Go on to do") && second.contains(&tests.text) && !second.contains("only read files."));
        assert!(text(brief(&[], "Hi", &mut known, true)).contains("Work as always"));
        assert!(known.is_empty());
        assert_eq!(access(std::slice::from_ref(&review), "Look at a.py"), Access::default());
        assert_eq!(access(&[review], "Rename a.txt to b.txt"), Access::ALL, "not its job");
        let names = one("file-namer");
        assert_eq!(names.access, Access { rename: true, ..Default::default() });
        assert_eq!(access(&[names, one("table-maker")], "Go through the files"), Access { rename: true, create: true, ..Default::default() });
        assert_eq!(access(&[], "Hi"), Access::ALL);
    }
}
