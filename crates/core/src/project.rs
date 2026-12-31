//! What a model should know about a project before the first question.
//!
//! A large model in the cloud finds this out by itself. A small one often
//! does not look at all, or lists the files and guesses. So Kothar looks first
//! and puts a short overview in front of the conversation.

use crate::{documents, tools};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// About 3,000 tokens. Everything here is read before the first answer.
const MAX_CHARS: usize = 12_000;
const MAX_OUTLINE: usize = 70;

/// Written for agents by the people of the project. The first one found counts.
const RULES: &[&str] = &["AGENTS.md", "CLAUDE.md", ".github/copilot-instructions.md", "GEMINI.md"];
const MANIFESTS: &[&str] = &[
    "package.json", "cargo.toml", "pyproject.toml", "go.mod", "package.swift", "pubspec.yaml", "composer.json",
    "gemfile", "project.yml", "requirements.txt", "build.gradle.kts", "build.gradle", "pom.xml",
];
const LANGUAGES: &[(&str, &str)] = &[
    ("swift", "Swift"), ("rs", "Rust"), ("py", "Python"), ("ts", "TypeScript"), ("tsx", "TypeScript"),
    ("js", "JavaScript"), ("jsx", "JavaScript"), ("kt", "Kotlin"), ("java", "Java"), ("go", "Go"), ("dart", "Dart"),
    ("cs", "C#"), ("cpp", "C++"), ("cc", "C++"), ("c", "C"), ("h", "C"), ("m", "Objective-C"), ("rb", "Ruby"),
    ("php", "PHP"), ("vue", "Vue"), ("svelte", "Svelte"), ("html", "HTML"), ("css", "CSS"), ("sql", "SQL"), ("sh", "Shell"),
];

/// One of the skills that come with Kothar for getting to know a folder. They
/// are in `skills/`, so that anyone can improve them without writing Rust.
pub struct Skill {
    pub name: &'static str,
    /// What the model should mind in such a folder.
    pub advice: &'static str,
    /// What to offer the user to ask.
    pub questions: Vec<&'static str>,
}

/// Asked by the app when the user drops something on a chat.
pub const LOOK: &str = "I just added something to this chat. In two to four short sentences: what is it, and what stands out in it? \
    Use only what the app gave you above, with its numbers. Do not open files, and do not offer help.";

/// The app asks this, and not the user.
pub fn by_app(text: &str) -> bool {
    text == INTRODUCE || text == LOOK
}

/// What to offer the user to ask about what they added.
pub fn questions_about(paths: &[PathBuf]) -> Vec<&'static str> {
    let folder = paths.iter().find(|p| p.is_dir());
    let zip = |p: &PathBuf| crate::formats::is_zip(&p.to_string_lossy());
    let names: Vec<String> = match folder {
        Some(f) => tools::files(f),
        None => paths.iter().flat_map(|p| if zip(p) { crate::archive::names(p).unwrap_or_default().lines().map(str::to_owned).collect() } else { vec![p.to_string_lossy().into_owned()] }).collect(),
    };
    pick(&names).map(|s| s.questions).unwrap_or_default()
}

/// Asked by the app when a folder is opened, so that the user need not.
pub const INTRODUCE: &str = "In two short sentences: what is this folder, and what is it for? \
    Use only the overview. Do not open files, name files or folders, or offer help.";

fn skill(text: &'static str) -> Skill {
    let (head, body) = text.trim_start_matches("---").split_once("---").expect("front matter");
    let (advice, questions) = body.split_once("## Questions").expect("questions");
    Skill {
        name: head.lines().find_map(|l| l.strip_prefix("name: ")).expect("a name").trim(),
        advice: advice.trim(),
        questions: questions.lines().filter_map(|l| l.strip_prefix("- ")).map(str::trim).collect(),
    }
}

/// The skill that suits a folder, by the kinds of files in it. `None` if it is
/// empty.
pub fn skill_for(root: &Path) -> Option<Skill> {
    pick(&tools::files(root))
}

fn pick(files: &[String]) -> Option<Skill> {
    let (mut code, mut web, mut docs, mut data, mut media) = (0, 0, 0, 0, 0);
    for f in files {
        let ext = f.rsplit_once('.').map_or(String::new(), |x| x.1.to_lowercase());
        match ext.as_str() {
            "html" | "css" => web += 1,
            "md" | "txt" | "rst" | "rtf" | "doc" | "docx" | "pdf" | "odt" | "pages" | "ppt" | "pptx" | "key" => docs += 1,
            "csv" | "tsv" | "xls" | "xlsx" | "xlsm" | "ods" | "numbers" | "jsonl" | "parquet" => data += 1,
            "jpg" | "jpeg" | "png" | "heic" | "gif" | "webp" | "raw" | "mov" | "mp4" | "mp3" | "wav" | "m4a" => media += 1,
            e if LANGUAGES.iter().any(|(x, _)| *x == e) => code += 1,
            _ => {}
        }
    }
    let project = files.iter().any(|f| MANIFESTS.contains(&f.to_lowercase().as_str()) || f.contains(".xcodeproj/"));
    let half = files.len().div_ceil(2);
    let logs = files.iter().filter(|f| crate::logs::is_log(f)).count();
    Some(skill(if files.is_empty() {
        return None;
    } else if logs >= half && !project {
        include_str!("../../../skills/folder-logs/SKILL.md")
    } else if web > 0 && !project && web + code + media >= half && web >= code {
        include_str!("../../../skills/folder-website/SKILL.md")
    } else if project || code >= 5 || code * 4 >= files.len() {
        include_str!("../../../skills/folder-code/SKILL.md")
    } else if papers(files) * 5 >= files.len() * 2 {
        include_str!("../../../skills/folder-paperwork/SKILL.md")
    } else if data >= half {
        include_str!("../../../skills/folder-data/SKILL.md")
    } else if docs >= half {
        include_str!("../../../skills/folder-documents/SKILL.md")
    } else if media >= half {
        include_str!("../../../skills/folder-photos/SKILL.md")
    } else {
        include_str!("../../../skills/folder-mixed/SKILL.md")
    }))
}

/// How many files are invoices and the like, by their names.
fn papers(files: &[String]) -> usize {
    let words = ["invoice", "receipt", "contract", "agreement", "statement", "payslip", "rechnung", "factura", "facture"];
    let is = |f: &&String| {
        let f = f.to_lowercase();
        (documents::is_document(&f) || documents::is_closed(&f)) && words.iter().any(|w| f.contains(w))
    };
    files.iter().filter(is).count()
}

/// Reads the documents of a folder in the background, so that questions about
/// them are answered from all of them.
pub fn read_ahead(root: &Path) {
    let root = root.to_owned();
    std::thread::spawn(move || {
        let all = tools::files(&root);
        let paths = all.iter().filter(|f| documents::is_document(f)).take(500).map(|f| root.join(f)).collect();
        documents::read_ahead(paths, Duration::from_secs(120));
    });
}

/// The overview, or nothing for an empty folder. `root` as from
/// [`tools::canonical_root`].
pub fn overview(root: &Path) -> String {
    let files = tools::files(root);
    if files.is_empty() {
        return String::new();
    }
    let mut out = format!("Name: {}\n", root.file_name().unwrap_or_default().to_string_lossy());
    let used = languages(&files);
    if !used.is_empty() {
        out += &format!("Languages: {used}\n");
    }
    let skill = pick(&files).expect("there are files");
    out += &format!("\nFolders and files:\n{}\n", outline(&files));

    let code = code_files(&files);
    if !code.is_empty() {
        out += &format!("\nCode files:\n{code}\n");
    }

    let read = |name: &str, max: usize| -> Option<String> {
        let path = tools::inside(root, name).ok()?;
        let text = if documents::is_document(name) { documents::known_text(&path)? } else { std::fs::read_to_string(path).ok()? };
        let text = text.trim();
        (!text.is_empty()).then(|| cut(text, max))
    };
    let mut add = |name: &str, max: usize| {
        let left = MAX_CHARS.saturating_sub(out.len());
        if left < 300 {
            return;
        }
        if let Some(text) = read(name, max.min(left)) {
            out += &format!("\n--- {name} ---\n{text}\n");
        }
    };
    if let Some(name) = RULES.iter().find(|n| files.iter().any(|f| f == *n)) {
        add(name, 3_000);
    }
    if skill.name == "folder-code" || skill.name == "folder-website" {
        for name in documents(&files) {
            add(name, 3_500);
        }
    }
    for name in files.iter().filter(|f| MANIFESTS.contains(&f.to_lowercase().as_str())).take(2) {
        add(name, 900);
    }
    if skill.name == "folder-code" {
        if let Some(name) = entry(&files) {
            add(name, 1_500);
        }
    } else {
        // The start of each file says what it is: a title, or the columns. Not
        // more: a small model that sees all of a file answers with a new text
        // instead of changing the file.
        let known = [".md", ".txt", ".rst", ".jsonl", ".html"];
        let mut some: Vec<_> = files
            .iter()
            .filter(|f| documents::is_table(f) || documents::is_document(f) || known.iter().any(|e| f.to_lowercase().ends_with(e)))
            .take(20)
            .collect();
        // The user waits for this, so only a few seconds.
        let ahead = some.iter().filter(|f| documents::is_document(f)).map(|f| root.join(f)).collect();
        documents::read_ahead(ahead, Duration::from_secs(4));
        some.sort_by_key(|f| !documents::is_table(f));
        let mut tables = String::new();
        for name in some {
            if let Some(why) = documents::known_problem(&root.join(name)) {
                tables += &format!("\n--- {name} ---\n({why})\n");
            } else if !documents::is_table(name) {
                add(name, 200);
            } else if tables.len() < 5_000 {
                if let Some(check) = tools::inside(root, name).ok().and_then(|p| documents::table_check(&p)) {
                    tables += &format!("\n--- {name}, checked by the app ---\n{}\n", cut(&check, 2_000));
                }
            }
        }
        out += &tables;
        let closed = files.iter().filter(|f| documents::is_closed(f)).count();
        if closed > 0 {
            out += &format!("\nYou cannot open {closed} of the files, because of their format. You know only their names. Say so if it matters.\n");
        }
    }
    if skill.name == "folder-logs" {
        let paths: Vec<_> = files.iter().map(|f| (f.clone(), root.join(f))).collect();
        out += &format!("\n{}", crate::logs::facts(&paths));
    }
    out += &format!("\nHow to work in a folder like this:\n{}\n", skill.advice);
    out
}

const MAX_PLACES: usize = 4;
const WINDOW: usize = 14;
/// To find a mistake, a model needs more of the code than to explain it.
const DEEP: &[&str] = &["bug", "bugs", "review", "mistake", "wrong", "broken", "crash", "improve", "refactor", "fails"];
const DEEP_WINDOW: usize = 150;
const LOG_WINDOW: usize = 30;
/// Two of these and the rest must fit into 16,000 tokens. Numbers and codes
/// need a token for every two or three letters.
const MAX_PART: usize = 8_000;
/// Words that say nothing about what to look for.
const COMMON: &[&str] = &[
    "about", "after", "again", "also", "and", "any", "app", "application", "are", "because", "been", "before", "being", "bug", "bugs", "but",
    "can", "change", "code", "could", "describe", "does", "doing", "each", "exactly", "explain", "file", "files", "find", "fix",
    "folder", "for", "from", "give", "has", "have", "help", "here", "how", "into", "its", "just", "know", "like", "make",
    "many", "more", "most", "much", "need", "not", "one", "only", "out", "over", "please", "project", "read", "review", "should",
    "show", "some", "suggest", "tell", "than", "that", "the", "their", "them", "then", "there", "these", "they", "thing", "this",
    "use", "used", "using", "want", "was", "were", "what", "when", "where", "which", "who", "why", "will", "with", "work",
    "works", "would", "you", "your",
];

/// The parts of what [`related`] found, each with a title, for the map.
pub fn parts(found: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in found.lines() {
        if let Some(name) = line.strip_prefix("--- ").and_then(|l| l.strip_suffix(" ---")) {
            out.push((name.into(), String::new()));
        } else if line.contains(", near line ") {
            out.push((line.into(), String::new()));
        } else if let Some(last) = out.last_mut() {
            last.1 += line;
            last.1.push('\n');
        }
    }
    out
}

/// What the words of a question say to Kothar, in one line.
pub fn understood(question: &str) -> String {
    let words = keywords(question);
    let look = if words.is_empty() { "It found no words to look for.".into() } else { format!("It looks for: {}.", words.join(", ")) };
    format!("Kothar works this out from the words you use, without the model. {look}")
}

/// The places in the project that have most to do with a question, so that the
/// model starts from the code and not from a guess. Empty if nothing stands out.
/// If it will `change` files, only where to look.
pub fn related(root: &Path, question: &str, change: bool) -> String {
    if let Some(papers) = all_papers(root, question) {
        return papers;
    }
    let files: Vec<_> = tools::files(root).into_iter().map(|f| (f.clone(), root.join(f))).collect();
    search(&files, question, Some(root), change)
}

/// The same for files from different places, each with the name that the model
/// knows it by.
pub(crate) fn places(files: &[(String, PathBuf)], question: &str) -> String {
    search(files, question, None, false)
}

/// Puts the name of a source in front of the names in what was found.
pub(crate) fn prefixed(found: &str, name: &str) -> String {
    let line = |l: &str| match l.strip_prefix("--- ") {
        Some(rest) if l.ends_with(" ---") => format!("--- {name}/{rest}\n"),
        _ => format!("{l}\n"),
    };
    found.lines().map(line).collect()
}

/// With `only_where`, it names the places and leaves out the text.
fn search(all: &[(String, PathBuf)], question: &str, root: Option<&Path>, only_where: bool) -> String {
    let words = keywords(question);
    let lower = question.to_lowercase();
    let deep = lower.split(|c: char| !c.is_alphanumeric()).any(|w| DEEP.contains(&w));
    let (window, most) = if deep { (DEEP_WINDOW, 2) } else { (WINDOW, MAX_PLACES) };
    if by_app(question) || (words.is_empty() && !deep) {
        return String::new();
    }
    if words.is_empty() {
        return root.map_or(String::new(), |r| where_it_starts(r, window));
    }
    let mut left = 30_000_000u64; // Bytes to look through at most, to stay quick.
    let mut files = Vec::new();
    for (name, path) in all {
        let lower = name.to_lowercase();
        if lower.ends_with(".lock") || lower.contains("package-lock") || lower.ends_with(".svg") || lower.contains(".min.") {
            continue;
        }
        let size = path.metadata().map_or(u64::MAX, |m| m.len());
        let text = if documents::is_document(&path.to_string_lossy()) {
            documents::known_text(path)
        } else if size > if crate::logs::is_log(name) { 5_000_000 } else { 400_000 } || size > left {
            None
        } else {
            left -= size;
            std::fs::read_to_string(path).ok()
        };
        let Some(text) = text else { continue };
        let text = tools::folded(&text).into_owned();
        files.push((name, text.to_lowercase(), text));
    }
    // A word that is in few files says more than one that is everywhere.
    let weight: Vec<f64> = words
        .iter()
        .map(|w| {
            let n = files.iter().filter(|f| f.1.contains(w.as_str()) || f.0.to_lowercase().contains(w.as_str())).count();
            if n == 0 { 0.0 } else { (1.0 + files.len() as f64 / n as f64).ln() }
        })
        .collect();
    let enough = weight.iter().cloned().fold(0.0, f64::max) * 0.9;
    let mut places = Vec::new();
    for (name, lower, text) in &files {
        let in_name = name.to_lowercase();
        let named: f64 = words.iter().zip(&weight).filter(|(w, _)| in_name.contains(w.as_str())).map(|x| x.1).sum();
        let lines: Vec<&str> = lower.lines().collect();
        // The stretch of lines with most of the words in it.
        let mut best = (0.0, 0);
        for start in (0..lines.len()).step_by(WINDOW / 2) {
            let part = &lines[start..lines.len().min(start + WINDOW)];
            let score: f64 = words
                .iter()
                .zip(&weight)
                .map(|(w, k)| k * (part.iter().filter(|l| l.contains(w.as_str())).count() as f64).min(3.0).sqrt())
                .sum();
            if score > best.0 {
                best = (score, start);
            }
        }
        let prose = [".md", ".txt", ".json", ".html", ".css", ".xcstrings", ".strings", ".pbxproj"].iter().any(|e| in_name.ends_with(e));
        let found = best.0 + named;
        let score = found * if prose { 0.6 } else { 1.0 };
        if found > enough {
            places.push((score, name, best.1, text));
        }
    }
    places.sort_by(|a, b| b.0.total_cmp(&a.0));
    let top = places.first().map_or(0.0, |p| p.0);
    let mut out = String::new();
    if only_where {
        // Only where to look. It has to read the file before it changes it.
        for (_, name, start, _) in places.iter().take_while(|p| p.0 > top * 0.5).take(MAX_PLACES) {
            out += &format!("{name}, near line {}\n", start + 1);
        }
        return out;
    }
    for (_, name, start, text) in places.iter().take_while(|p| p.0 > top * 0.5).take(most) {
        // The lines of a log are long, and too many of them fill the memory.
        let (window, wide) = if crate::logs::is_log(name) { (window.min(LOG_WINDOW), 300) } else { (window, 160) };
        let from = start.saturating_sub((window - WINDOW) / 4);
        let part: Vec<String> = text.lines().skip(from).take(window).map(|l| l.chars().take(wide).collect()).collect();
        out += &format!("--- {name}, from line {} ---\n{}\n", from + 1, cut(&part.join("\n"), MAX_PART));
    }
    out
}

const MAX_PAPERS: usize = 9_000;

/// For a question about a folder of invoices and the like: every one of them.
/// A search by words misses the invoice that is in another language, and the
/// user pays too late. `None` if the question is about something else.
pub(crate) fn all_papers(root: &Path, question: &str) -> Option<String> {
    let files = tools::files(root);
    let words = keywords(question);
    let polite = ["thank", "thanks", "hello", "okay", "great", "good", "nice", "yes"];
    let empty = words.iter().all(|w| polite.contains(&w.as_str()));
    if by_app(question) || empty && question.split_whitespace().count() < 5 {
        return None;
    }
    if pick(&files)?.name != "folder-paperwork" || asks_for_a_change(question) {
        return None;
    }
    // "What is in the Northgate invoice?" is about one file.
    let one = |w: &String| {
        let n = files.iter().filter(|f| f.to_lowercase().contains(w.as_str())).count();
        w.len() > 3 && n > 0 && n * 3 <= files.len()
    };
    if words.iter().any(one) {
        return None;
    }
    let texts = [".txt", ".md"];
    let papers: Vec<&String> =
        files.iter().filter(|f| documents::is_document(f) || documents::is_table(f) || texts.iter().any(|e| f.to_lowercase().ends_with(e))).collect();
    let ahead = papers.iter().filter(|f| documents::is_document(f)).take(60).map(|f| root.join(f)).collect();
    documents::read_ahead(ahead, Duration::from_secs(15)); // Most are read already.
    let share = (MAX_PAPERS / papers.len().max(1)).clamp(250, 1_500);
    let (mut read, mut paid, mut unread, mut left) = (String::new(), String::new(), String::new(), Vec::new());
    let mut count = 0;
    for name in papers {
        let path = root.join(name);
        if let Some(why) = documents::known_problem(&path) {
            unread += &format!("- {name}: {why}\n");
        } else if read.len() + paid.len() > MAX_PAPERS {
            left.push(name.as_str());
        } else if documents::is_table(name) {
            match documents::table_check(&path) {
                Some(check) => read += &format!("--- {name}, a table and not an invoice, checked by the app ---\n{}\n", cut(&check, share)),
                None => left.push(name),
            }
        } else {
            let text = if documents::is_document(name) { documents::known_text(&path) } else { std::fs::read_to_string(&path).ok() };
            match text {
                Some(t) => {
                    count += 1;
                    let part = format!("--- {name} ---\n{}\n", gist(&t, share));
                    if says_paid(&t) { paid += &part } else { read += &part }
                }
                None => left.push(name),
            }
        }
    }
    unread.extend(files.iter().filter(|f| documents::is_closed(f)).map(|f| format!("- {f}: Kothar cannot open this format\n")));
    let mut out = format!("These are the papers in the folder, {count} in all. Go through every one, in any language, before you answer.\n{read}");
    if !paid.is_empty() {
        out += &format!("\nALREADY PAID, so nothing is left to pay for these:\n{paid}");
    }
    if !unread.is_empty() {
        out += &format!("\n{UNREAD} The app shows this list to the user under your answer, so do not repeat it. Never write \"the other invoices\": name each paid one.\n{unread}");
    }
    if !left.is_empty() {
        out += &format!("There was no room for these. Say that you did not look at them: {}\n", left.join(", "));
    }
    Some(out)
}

/// The text of the documents in the folder, for a job that needs it: the ones
/// the user names, or all. A small model likes to search for a word or two
/// instead, and misses the rest. Code is left out. Empty if there is nothing.
pub fn contents(root: &Path, question: &str) -> String {
    let asked = question.to_lowercase();
    let texts = [".txt", ".md", ".rst", ".csv", ".tsv"];
    let mut files: Vec<String> = tools::files(root)
        .into_iter()
        .filter(|f| documents::is_document(f) || texts.iter().any(|e| f.to_lowercase().ends_with(e)))
        .collect();
    let named = |f: &String| asked.contains(f.to_lowercase().rsplit('/').next().unwrap_or_default());
    if files.iter().any(named) {
        files.retain(named);
    }
    let ahead = files.iter().filter(|f| documents::is_document(f)).take(60).map(|f| root.join(f)).collect();
    documents::read_ahead(ahead, Duration::from_secs(15));
    let share = (MAX_PAPERS / files.len().max(1)).max(400);
    let (mut out, mut left) = (String::new(), Vec::new());
    for name in &files {
        let path = root.join(name);
        let small = path.metadata().is_ok_and(|m| m.len() < 2_000_000);
        let text = if documents::is_document(name) { documents::known_text(&path) } else if small { std::fs::read_to_string(&path).ok() } else { None };
        match text {
            Some(t) if out.len() < MAX_PAPERS => out += &format!("--- {name} ---\n{}\n", gist(&t, share)),
            _ => left.push(name.as_str()),
        }
    }
    if !out.is_empty() && !left.is_empty() {
        let more = left.len().saturating_sub(30);
        left.truncate(30);
        out += &format!("Not shown here: {}{}\n", left.join(", "), if more > 0 { format!(" and {more} more") } else { String::new() });
    }
    out
}

/// For two files, the lines that are only in one of them. A small model reads
/// over a line that is missing. Empty if they have little in common.
pub fn only_in_one(files: &[(String, String)]) -> String {
    let [a, b] = files else { return String::new() };
    let lines = |t: &str| t.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect::<Vec<_>>();
    let (one, two) = (lines(&a.1), lines(&b.1));
    let only = |x: &[String], y: &[String]| x.iter().filter(|l| !y.contains(l)).map(|l| format!("- {l}\n")).collect::<String>();
    if !one.iter().any(|l| two.contains(l)) {
        return String::new();
    }
    let (left, right) = (only(&one, &two), only(&two, &one));
    let show = |t: String| if t.is_empty() { "- none\n".into() } else { cut(&t, 3_000) };
    format!(
        "The app compared the two files. All other lines are the same. Mention each of these lines, also one that is gone without a new one.\nOnly in {}:\n{}\nOnly in {}:\n{}\n",
        a.0, show(left), b.0, show(right)
    )
}

/// The paper itself says that it was paid. Small models read over it.
fn says_paid(text: &str) -> bool {
    let marks = ["paid on ", "paid in full", "payment received", "bezahlt am ", "betrag dankend erhalten", "payé le ", "pagado el "];
    let not = ["not paid", "unpaid", "be paid", "if paid", "when paid", "nicht bezahlt"];
    text.lines().map(|l| l.trim().to_lowercase()).any(|l| (l == "paid" || marks.iter().any(|m| l.contains(m))) && !not.iter().any(|n| l.contains(n)))
}

const UNREAD: &str = "These could not be read, so nobody knows what is in them.";

/// What the user must know about papers that no answer can cover. It comes
/// from the app: a small model likes to say that all the rest is paid.
pub fn unread_note(found: &str) -> Option<String> {
    let (_, list) = found.split_once(UNREAD)?;
    let names: Vec<&str> = list.lines().filter_map(|l| Some(l.strip_prefix("- ")?.split_once(": ")?.0)).collect();
    (!names.is_empty()).then(|| format!("Not checked, because Kothar could not read them: {}. They may still need your attention.", names.join(", ")))
}

/// A paper in few words: all of it, or how it starts and the lines with
/// numbers, which hold the amounts and dates.
fn gist(text: &str, max: usize) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    if lines.iter().map(|l| l.len() + 1).sum::<usize>() <= max {
        return lines.join("\n");
    }
    let mut out = String::new();
    for (i, l) in lines.iter().enumerate() {
        if (i < 3 || l.chars().any(|c| c.is_ascii_digit())) && out.len() + l.len() < max {
            out += l;
            out.push('\n');
        }
    }
    out + "(only the main lines)"
}

/// For "find a bug" without a hint where: the file where the program starts,
/// and the largest one of a size that a small model can still take in.
fn where_it_starts(root: &Path, window: usize) -> String {
    let files = tools::files(root);
    let size = |f: &str| root.join(f).metadata().map_or(0, |m| m.len());
    let first = entry(&files);
    let mut count = BTreeMap::<&str, usize>::new();
    for ext in files.iter().filter_map(|f| Some(f.rsplit_once('.')?.1)) {
        if LANGUAGES.iter().any(|(e, _)| *e == ext) {
            *count.entry(ext).or_default() += 1;
        }
    }
    let ext = count.into_iter().max_by_key(|x| x.1).map_or("", |x| x.0);
    let largest = files
        .iter()
        .filter(|f| Some(f.as_str()) != first && !ext.is_empty() && f.ends_with(&format!(".{ext}")) && size(f) < 8_000)
        .max_by_key(|f| size(f));
    let mut out = String::new();
    for name in first.into_iter().chain(largest.map(String::as_str)) {
        let Ok(text) = std::fs::read_to_string(root.join(name)) else { continue };
        let part: Vec<String> = text.lines().take(window).map(|l| l.chars().take(160).collect()).collect();
        out += &format!("--- {name}, from line 1 ---\n{}\n", part.join("\n"));
    }
    out
}

pub fn asks_for_a_change(question: &str) -> bool {
    let verbs = [
        "add", "build", "change", "collect", "convert", "correct", "create", "delete", "edit", "export", "fix", "generate", "implement", "insert", "make", "repair", "move", "produce", "put",
        "refactor", "remove", "rename", "replace", "rewrite", "save", "set", "sort", "translate", "update", "write",
    ];
    let lower = question.to_lowercase();
    let start = lower.split_whitespace().next().unwrap_or_default();
    let asks = ["how", "what", "why", "where", "which", "who", "when", "does", "is", "are", "explain"];
    // "How many are there? Write the number in count.txt."
    let then = lower.split(['.', '?', '!', '\n']).skip(1).any(|s| s.split_whitespace().find(|w| !["please", "then", "and", "now"].contains(w)).is_some_and(|w| verbs.contains(&w)));
    // "Summarize meeting.md in summary.md."
    let files: Vec<&str> = lower.split_whitespace().filter(|w| w.trim_end_matches(['.', ',', '!']).rsplit_once('.').is_some_and(|(a, e)| !a.is_empty() && crate::formats::known(e).is_some())).collect();
    let into = files.len() > 1 && ["summarize", "summarise", "extract", "list", "collect", "copy"].contains(&start) && [" in ", " into ", " to ", " as "].iter().any(|w| lower.contains(&format!("{w}{}", files[files.len() - 1])));
    !by_app(question) && (then || into) || !by_app(question) && !lower.contains("suggest") && !asks.contains(&start) && lower.split(|c: char| !c.is_alphanumeric()).any(|w| verbs.contains(&w)) || asks_for_a_file(question)
}

/// Whether the user only asks something.
pub fn is_question(text: &str) -> bool {
    let first = text.split(|c: char| !c.is_alphanumeric()).find(|w| !w.is_empty()).unwrap_or_default().to_lowercase();
    text.trim_end().ends_with(['?', '؟']) || ["how", "what", "why", "where", "which", "who", "when", "does", "is", "are", "explain"].contains(&first.as_str())
}

/// Whether the user wants a new file, also in words such as "provide a PDF".
pub fn asks_for_a_file(question: &str) -> bool {
    let lower = question.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let makes = [
        "build", "convert", "create", "do", "export", "generate", "get", "give", "make", "need", "prepare", "produce", "provide", "put", "save", "send", "turn",
        "want", "write",
    ];
    let kinds = ["file", "files", "pdf", "docx", "word", "xlsx", "excel", "spreadsheet", "csv", "md", "markdown", "html", "svg", "txt", "json", "report"];
    let asks = ["how", "what", "why", "where", "which", "who", "when", "does", "is", "are", "explain"];
    if by_app(question) || asks.contains(words.first().unwrap_or(&"")) || !words.iter().any(|w| makes.contains(w)) {
        return false;
    }
    // "a new PDF file" and "as csv", but not "the title in the file".
    (1..words.len()).filter(|i| kinds.contains(&words[*i])).any(|i| {
        let near = words[i.saturating_sub(4)..i].iter().rev().find(|w| ["a", "an", "new", "as", "into", "the", "this", "that", "my", "your", "each", "all", "in", "of", "from"].contains(w));
        near.map_or(makes.contains(&words[i - 1]), |w| ["a", "an", "new", "as", "into"].contains(w))
    })
}

/// The words that say what a text is about, without their endings.
pub fn stems(text: &str) -> Vec<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.chunks(8).flat_map(|c| keywords(&c.join(" "))).collect()
}

fn keywords(question: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in question.split(|c: char| !c.is_alphanumeric() && c != '_') {
        let mut w = w.to_lowercase();
        if w.chars().count() < 3 || COMMON.contains(&w.as_str()) {
            continue;
        }
        // "decides" and "deciding" should find "decide" and "decision" lines.
        for end in ["ing", "ies", "ed", "es", "s", "e"] {
            if w.len() > end.len() + 3 && w.is_ascii() && w.ends_with(end) {
                w.truncate(w.len() - end.len());
                break;
            }
        }
        if !out.contains(&w) {
            out.push(w);
        }
    }
    out.truncate(12);
    out
}

/// The README, or without one the documents that most likely say what this is.
fn documents(files: &[String]) -> Vec<&str> {
    let depth = |f: &str| f.matches('/').count();
    let mut found: Vec<_> = files
        .iter()
        .filter_map(|f| {
            let lower = f.to_lowercase();
            let name = lower.rsplit('/').next()?;
            if !(name.ends_with(".md") || name.ends_with(".txt") || name.ends_with(".rst") || name == "readme") {
                return None;
            }
            let words = ["readme", "overview", "about", "prd", "spec", "product", "architecture", "design", "plan"];
            let rank = words.iter().position(|w| name.contains(w))?;
            (depth(f) <= 1).then_some((depth(f), rank, f.as_str()))
        })
        .collect();
    found.sort();
    let one = found.first().is_some_and(|f| f.0 == 0 && f.1 == 0);
    found.into_iter().map(|f| f.2).take(if one { 1 } else { 2 }).collect()
}

/// Where the program starts.
fn entry(files: &[String]) -> Option<&str> {
    let is = |f: &str| {
        let name = f.rsplit('/').next().unwrap_or(f);
        let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
        let code = LANGUAGES.iter().any(|(e, _)| *e == ext) && !["html", "css", "sql", "sh", "h"].contains(&ext);
        code && (["main", "index", "app", "server", "cli", "lib", "manage"].contains(&stem.to_lowercase().as_str())
            || (ext == "swift" && stem.ends_with("App")))
    };
    files.iter().filter(|f| is(f)).min_by_key(|f| f.matches('/').count()).map(String::as_str)
}

fn languages(files: &[String]) -> String {
    let mut count = BTreeMap::<&str, usize>::new();
    for f in files {
        let ext = f.rsplit_once('.').map_or("", |x| x.1);
        if let Some((_, name)) = LANGUAGES.iter().find(|(e, _)| *e == ext) {
            *count.entry(name).or_default() += 1;
        }
    }
    let mut all: Vec<_> = count.into_iter().collect();
    all.sort_by_key(|x| std::cmp::Reverse(x.1));
    let top: Vec<_> = all.iter().take(4).map(|(n, c)| format!("{n} ({c} files)")).collect();
    top.join(", ")
}

/// Files at the top, and folders two levels down with how many files they hold.
pub(crate) fn outline(files: &[String]) -> String {
    let mut lines = BTreeMap::<String, usize>::new();
    for f in files {
        let parts: Vec<_> = f.split('/').collect();
        if parts.len() == 1 {
            lines.insert(f.clone(), 0);
        }
        for n in 1..parts.len().min(3) {
            *lines.entry(parts[..n].join("/") + "/").or_default() += 1;
        }
    }
    let more = lines.len().saturating_sub(MAX_OUTLINE);
    let mut out: Vec<_> = lines
        .into_iter()
        .take(MAX_OUTLINE)
        .map(|(name, n)| if n == 0 { name } else { format!("{name} ({n} files)") })
        .collect();
    if more > 0 {
        out.push(format!("(and {more} more)"));
    }
    out.join("\n")
}

/// The names of the code files, by folder. Without them, a small model makes up
/// names that sound right.
fn code_files(files: &[String]) -> String {
    let skip = ["html", "css", "sql", "sh"];
    let mut folders = BTreeMap::<&str, Vec<&str>>::new();
    for f in files {
        let ext = f.rsplit_once('.').map_or("", |x| x.1);
        if LANGUAGES.iter().any(|(e, _)| *e == ext) && !skip.contains(&ext) && !f.to_lowercase().contains("test") {
            let (folder, name) = f.rsplit_once('/').unwrap_or((".", f));
            folders.entry(folder).or_default().push(name);
        }
    }
    let lines: Vec<_> = folders.iter().map(|(folder, names)| format!("{folder}: {}", names.join(", "))).collect();
    cut(&lines.join("\n"), 3_000)
}

/// The start of a text, up to a whole line.
pub(crate) fn cut(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.into();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let end = text[..end].rfind('\n').filter(|n| *n > max / 2).unwrap_or(end);
    format!("{}\n(the file goes on)", &text[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(files: &[(&str, &str)]) -> (tempfile::TempDir, String) {
        let t = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let p = t.path().join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        let o = overview(&tools::canonical_root(t.path()).unwrap());
        (t, o)
    }

    #[test]
    fn tells_what_a_project_is() {
        let long = "word ".repeat(4_000);
        let (_t, o) = project(&[
            ("README.md", "# Ledger\nAdds up invoices."),
            ("AGENTS.md", "Use tabs."),
            ("docs/plan.md", "Not needed next to a README."),
            ("App/LedgerApp.swift", "@main struct LedgerApp {}"),
            ("App/Views/Home.swift", &long),
            (".gitignore", "secret.txt"),
            ("secret.txt", "do not show"),
        ]);
        for want in ["Swift (2 files)", "App/Views/ (1 files)", "App/Views: Home.swift", "Adds up invoices.", "Use tabs.", "struct LedgerApp"] {
            assert!(o.contains(want), "{want} is missing in {o}");
        }
        assert!(!o.contains("do not show") && !o.contains("Not needed") && o.len() < MAX_CHARS + 500);
    }

    #[test]
    fn gives_the_whole_text_for_a_job() {
        let long = "word 7\n".repeat(5_000);
        let (t, _) = project(&[("a.txt", "Transport is included."), ("b.md", "Warranty"), ("long.txt", &long), ("main.py", "code")]);
        let root = tools::canonical_root(t.path()).unwrap();
        let all = contents(&root, "What is different?");
        assert!(all.contains("Transport is") && all.contains("--- b.md ---") && !all.contains("code") && all.len() < MAX_PAPERS * 2);
        let two = |b: &str| only_in_one(&[("a".into(), "Offer\nPrice: 4\nTransport\n".into()), ("b".into(), b.into())]);
        assert!(two("Offer\nPrice: 5\n").contains("Only in a:\n- Price: 4\n- Transport\n") && two("Something else").is_empty());
        assert_eq!(contents(&root, "Look at A.txt please"), "--- a.txt ---\nTransport is included.\n");
        assert_eq!(parts(&all).len(), 3);
    }

    #[test]
    fn picks_a_skill_for_the_folder() {
        let name = |files: &[&str]| pick(&files.iter().map(|f| f.to_string()).collect::<Vec<_>>()).map(|s| s.name);
        assert_eq!(name(&["A.xcodeproj/x", "a.png", "b.png", "c.png", "d.swift"]), Some("folder-code"));
        assert_eq!(name(&["index.html", "style.css", "main.js", "a.jpg"]), Some("folder-website"));
        assert_eq!(name(&["package.json", "index.html", "style.css"]), Some("folder-code"));
        assert_eq!(name(&["a.md", "b.txt", "c.pdf"]), Some("folder-documents"));
        assert_eq!(name(&["a.csv", "b.xlsx", "notes.txt"]), Some("folder-data"));
        assert_eq!(name(&["a.jpg", "b.heic"]), Some("folder-photos"));
        assert_eq!(name(&["invoice-1.pdf", "Contract.docx", "scan.pdf"]), Some("folder-paperwork"));
        assert_eq!(name(&["a.zip", "b.dmg", "c.pdf"]), Some("folder-mixed"));
        assert_eq!(name(&[]), None);
        assert_eq!(pick(&["a.jpg".into()]).unwrap().questions.len(), 3);
        let (_t, o) = project(&[("sales.csv", "day,amount\nMon,3\n"), ("b.numbers", "x"), ("bad.pdf", "x")]);
        assert!(o.contains("amount: numbers from 3 to 3") && o.contains("cannot open 1") && o.contains("bad.pdf could not be read") && o.contains("one row stands for"));
    }

    #[test]
    fn finds_places_for_a_question() {
        let (t, _) = project(&[
            ("src/dates.py", "import x\n\ndef month_end(d):\n    return d\n"),
            ("src/tax.py", "RATE = 3\n\ndef invoice_tax(total):\n    return total * RATE\n"),
            ("src/other.py", "print('hello')\n"),
        ]);
        let root = tools::canonical_root(t.path()).unwrap();
        let r = related(&root, "Where is the tax on an invoice calculated?", false);
        assert!(r.starts_with("--- src/tax.py, from line 1 ---") && !r.contains("dates.py"), "{r}");
        assert_eq!(related(&root, "What is this project about?", false), "");
        assert_eq!(related(&root, "Thanks!", false), "");
        assert_eq!(related(&root, INTRODUCE, false), "");
        assert!(asks_for_a_change("Please rename a.txt to b.txt") && !asks_for_a_change("How do I add a page?"));
        assert!(asks_for_a_change("How many are there? Write the number in count.txt.") && asks_for_a_change("It should divide by 100. Repair it"));
        assert!(asks_for_a_change("Set LIMIT to 20 in bot.py"));
        assert!(asks_for_a_change("Summarize meeting.md in summary.md.") && !asks_for_a_change("Summarize meeting.md."));
        assert!(!asks_for_a_change("Why does it fail? I tried to add a page."));
        let (t, _) = project(&[("tests.txt", "x"), ("util.py", "def add(a, b):\n    return a - b\n")]);
        let r = related(&tools::canonical_root(t.path()).unwrap(), "Find a bug and suggest a fix", false);
        assert!(r.contains("return a - b"), "{r}");
    }

    #[test]
    fn knows_when_a_file_is_wanted() {
        for yes in ["Provide a new PDF file", "give me this as csv", "I need an Excel sheet of it", "Create pdf from the notes", "Turn the notes into a Word document"] {
            assert!(asks_for_a_file(yes) && asks_for_a_change(yes), "{yes}");
        }
        for no in ["Make the title in the file bigger", "What is a PDF file?", "Give me the main points of this file", "Provide a summary", LOOK] {
            assert!(!asks_for_a_file(no), "{no}");
        }
        assert!(asks_for_a_change("Generate tests") && !asks_for_a_change("Provide a summary"));
        assert_eq!(pick(&["a.log".into(), "b.log".into(), "c.txt".into()]).unwrap().name, "folder-logs");
    }

    #[test]
    fn gives_every_paper_for_a_question_about_them() {
        let long = format!("Miete GmbH\n{}Zu zahlen: 318,20 EUR bis 8. Januar 2027\n", "Vielen Dank.\n".repeat(900));
        let (t, _) = project(&[
            ("notes.txt", "Invoice Northgate\nDue 89.00 GBP, to be paid on time"),
            ("lindholm.txt", "Invoice Lindholm\nPAID on 20 November 2026"),
            ("rechnung-17.txt", &long),
            ("invoice-bad.pdf", "x"),
            ("invoice-old.pages", "x"),
            ("receipt-b.pages", "x"),
            ("costs.csv", "day,amount\nMon,3\n"),
        ]);
        let root = tools::canonical_root(t.path()).unwrap();
        let r = related(&root, "What do I still have to pay, and by when?", false);
        for want in ["89.00 GBP", "318,20 EUR", "- invoice-bad.pdf: ", "- invoice-old.pages: ", "3 in all", "for these:\n--- lindholm.txt", "a table and not an invoice"] {
            assert!(r.contains(want), "{want} is missing in {r}");
        }
        assert!(r.len() < 4_000);
        let note = unread_note(&r).unwrap();
        assert!(note.contains(": invoice-bad.pdf, invoice-old.pages, receipt-b.pages. They"), "{note}");
        assert_eq!(unread_note("nothing"), None);
        assert!(!related(&root, "What does rechnung-17 say?", false).contains("in all"));
        assert_eq!(related(&root, "Thanks!", false), "");
    }

    #[test]
    fn finds_other_documents_and_stays_short() {
        let long = "ä".repeat(30_000);
        let (_t, o) = project(&[("Docs/PRD.md", &long), ("Docs/notes.md", "x"), ("a.py", "1")]);
        assert!(o.contains("--- Docs/PRD.md ---") && !o.contains("notes.md ---") && o.len() < 5_000);
        assert_eq!(project(&[]).1, "");
    }
}
