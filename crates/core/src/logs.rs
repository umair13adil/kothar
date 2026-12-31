//! Reads log files for a small model, which cannot count and has no room for a
//! whole log: which problems are in them, how often, when, and where.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

const MAX_FILE: u64 = 20_000_000;
const MAX_ALL: u64 = 100_000_000;
const MAX_ROWS: usize = 1_000;
/// Problems this close together are told as one stretch of time.
const TOGETHER: i64 = 60;

/// A model writes this into a new file, and Kothar puts every problem with its
/// time there. A small model that copies a hundred times gets some wrong.
pub const TABLE: &str = "[[log table]]";

/// What an error means, for a model that may not know it.
const MEANINGS: &[(&str, &str)] = &[
    ("unknownhost", "The name of the server could not be looked up. Most often the device had no internet at that moment. If other requests to the same server worked, its address is right."),
    ("sockettimeout", "The server did not answer in time: a slow or lost connection, or a busy server."),
    ("connectexception", "The server could not be reached, or refused the connection."),
    ("sslhandshake", "The secure connection failed: often a certificate that is not valid, or a wrong clock."),
    ("jsonexception", "A text that should be JSON is not valid JSON. The program that made the text is at fault, not the network."),
    ("jsondecodeerror", "A text that should be JSON is not valid JSON. The program that made the text is at fault, not the network."),
    ("nullpointer", "The code used something that was not there. The first line of the app's own code under it shows where."),
    ("outofmemory", "The program needed more memory than it may use."),
    ("permission denied", "The program may not open this file or do this action."),
    ("no space left", "The disk is full."),
];

pub fn is_log(name: &str) -> bool {
    let name = name.to_lowercase();
    name.ends_with(".log") || name.ends_with(".out")
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Time {
    /// Days and seconds, only to compare.
    day: i64,
    second: i64,
    date: String,
    clock: String,
}

struct Hit {
    time: Option<Time>,
    file: usize,
    line: usize,
}

struct Problem {
    /// What it says, without the times and numbers around it.
    says: String,
    /// The whole first line, and the lines of the app's own code under it.
    first: String,
    /// The lines right before the first one, if they say something else.
    before: Vec<String>,
    hits: Vec<Hit>,
}

struct Log {
    name: String,
    lines: usize,
    problems: usize,
    warnings: usize,
    from_to: Option<(Time, Time)>,
}

pub struct Found {
    logs: Vec<Log>,
    too_large: usize,
    problems: Vec<Problem>,
    /// Web requests that were answered.
    answered: Vec<Time>,
}

/// Where a line tells of a problem. Not each line with "error" in it: many
/// have a field with that name and nothing in it.
fn problem_at(line: &str) -> Option<usize> {
    if line.starts_with("\tat ") || line.trim_start().starts_with("at ") {
        return None;
    }
    if let Some(code) = line.strip_prefix("<-- ").and_then(|l| l.get(..3)).and_then(|c| c.parse::<u16>().ok()) {
        return (code >= 400).then_some(0);
    }
    let mut from = 0;
    let mut before = "";
    let (mut named, mut found) = (None, false);
    for part in line.split_inclusive(|c: char| !c.is_alphanumeric() && c != '.' && c != '_') {
        let word = part.trim_end_matches(|c: char| !c.is_alphanumeric());
        let lower = word.to_lowercase();
        let end = from + word.len();
        let kind = ["exception", "error"].iter().any(|e| lower.ends_with(e));
        let plain = ["failed", "failure", "fatal", "severe", "crash", "crashed", "panic", "panicked", "timeout"].contains(&lower.as_str());
        if kind || plain {
            let after = line[end..].trim_start_matches(['"', '\'', ' ']);
            // error='' and "error":null are fields. "Error: no route" is not.
            let field = after.starts_with('=') || (line[..from].ends_with('"') && after.starts_with(':'));
            // With "no errors" and "0 failed" all is well.
            if !field && !["no", "0", "without"].contains(&before) {
                // The name of the error says more than "failed" before it.
                // Of "RuntimeException java.net.X" the last one is the cause.
                if kind && word.len() > 9 && (named.is_none() || word.contains('.')) {
                    named = Some(from);
                }
                found = true;
            }
        }
        if !word.is_empty() {
            before = part.trim_end_matches(|c: char| !c.is_alphanumeric());
        }
        from += part.len();
    }
    named.or(found.then_some(0))
}

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// Each time in a text, as 09:12:01 with what stands around it.
fn times(text: &str) -> impl DoubleEndedIterator<Item = Time> + '_ {
    let b = text.as_bytes();
    (0..b.len().saturating_sub(7)).filter_map(move |i| {
        let two = |n: usize| (b.get(i + n)?.is_ascii_digit() && b.get(i + n + 1)?.is_ascii_digit()).then(|| i64::from(b[i + n] - b'0') * 10 + i64::from(b[i + n + 1] - b'0'));
        if b[i + 2] != b':' || b[i + 5] != b':' || i > 0 && (b[i - 1].is_ascii_digit() || b[i - 1] == b':') {
            return None;
        }
        let (mut hour, minute, second) = (two(0)?, two(3)?, two(6)?);
        let mut clock = text[i..i + 8].to_owned();
        let rest = b[i + 8..].iter().position(|c| !c.is_ascii_digit() && *c != b'.' && *c != b',').map_or(b.len(), |n| i + 8 + n);
        let half = b.get(rest..rest + 3).filter(|h| h[0] == b' ').map(|h| h[1..].to_ascii_uppercase());
        if let Some(h) = half.filter(|h| h == b"AM" || h == b"PM") {
            hour = hour % 12 + if h == b"PM" { 12 } else { 0 };
            clock += if h == b"PM" { " PM" } else { " AM" };
        }
        let mut start = i.saturating_sub(24);
        while !text.is_char_boundary(start) {
            start += 1;
        }
        let head = &text[start..i];
        let date = head.rsplit(['[', '{', '(', '"', '\t', '|']).next().unwrap_or(head).trim_matches(|c: char| !c.is_alphanumeric());
        let date = date.strip_suffix('T').unwrap_or(date);
        let parts: Vec<&str> = date.split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty()).collect();
        let number = |p: &&str| p.parse::<i64>().ok();
        let month = |p: &&str| p.get(..3).and_then(|m| MONTHS.iter().position(|x| m.eq_ignore_ascii_case(x))).map(|m| m as i64 + 1);
        let day = match &parts[..] {
            [.., d, m, y] if month(m).is_some() && number(d).is_some() => number(y).unwrap_or(0) * 400 + month(m).unwrap_or(0) * 32 + number(d).unwrap_or(0),
            [.., y, m, d] if y.len() == 4 && number(y).is_some() => number(y)? * 400 + number(m).unwrap_or(0) * 32 + number(d).unwrap_or(0),
            _ => 0,
        };
        Some(Time { day, second: hour * 3600 + minute * 60 + second, date: if day > 0 { date.into() } else { String::new() }, clock })
    })
}

fn short(text: &str, max: usize) -> String {
    let out: String = text.chars().take(max).collect();
    if out.len() < text.len() { out + "…" } else { out }
}

/// All logs in one look.
pub fn find(files: &[(String, PathBuf)]) -> Option<Found> {
    let mut found = Found { logs: Vec::new(), too_large: 0, problems: Vec::new(), answered: Vec::new() };
    let mut known = HashMap::<String, usize>::new();
    let mut left = MAX_ALL;
    for (name, path) in files.iter().filter(|f| is_log(&f.0)) {
        let Some(text) = read(path, &mut left) else {
            found.too_large += 1;
            continue;
        };
        let lines: Vec<&str> = text.lines().collect();
        let (mut problems, mut warnings) = (0, 0);
        for (n, line) in lines.iter().enumerate() {
            let line = line.trim_end();
            if line.starts_with("<-- 2") {
                found.answered.extend(times(line).next_back());
            }
            let Some(at) = problem_at(line) else {
                warnings += usize::from(line.to_lowercase().contains("warn"));
                continue;
            };
            problems += 1;
            // A line without a time has it at the end of its stack of calls.
            let time = times(line).next_back().or_else(|| lines[n + 1..].iter().take(60).find_map(|l| times(l).next_back()));
            let says = message(&line[at..]);
            let key: String = says.chars().take(70).map(|c| if c.is_ascii_digit() { '#' } else { c }).collect();
            let i = *known.entry(key).or_insert_with(|| {
                let own: Vec<&str> = lines[n + 1..].iter().take_while(|l| l.trim_start().starts_with("at ")).map(|l| l.trim()).filter(|l| !["java.", "javax.", "android.", "androidx.", "kotlin", "org.json", "com.google.", "node:"].iter().any(|p| l[3..].starts_with(p))).take(3).collect();
                let mut first = short(line, 420);
                if !own.is_empty() {
                    first += &format!("\n  in the app's own code: {}", own.join(", "));
                }
                if let Some(cut) = around_character(line) {
                    first += &format!("\n  the text goes wrong at: {cut}");
                }
                let before = lines[..n].iter().rev().filter(|l| l.trim().len() > 30 && problem_at(l).is_none() && !l.trim_start().starts_with("at ")).take(3).map(|l| short(l.trim(), 220)).collect::<Vec<_>>();
                let before = before.into_iter().rev().collect();
                found.problems.push(Problem { says, first, before, hits: Vec::new() });
                found.problems.len() - 1
            });
            found.problems[i].hits.push(Hit { time, file: found.logs.len(), line: n + 1 });
        }
        let from_to = lines.iter().find_map(|l| times(l).next()).zip(lines.iter().rev().find_map(|l| times(l).next_back()));
        let last = if text.len() > 20_000 && lines.len() < 3 { times(&text).next().zip(times(&text).next_back()) } else { from_to };
        found.logs.push(Log { name: name.clone(), lines: lines.len(), problems, warnings, from_to: last });
    }
    for p in &mut found.problems {
        p.hits.sort_by(|a, b| a.time.cmp(&b.time));
    }
    found.problems.sort_by_key(|p| (p.is_note(), usize::MAX - p.hits.len()));
    found.answered.sort();
    (!found.logs.is_empty() || found.too_large > 0).then_some(found)
}

/// The problem itself, up to the time or the bracket that ends it.
fn message(line: &str) -> String {
    let mut end = line.len();
    for mark in ["}  {", "} {", "} [", " ["] {
        // A message at the start of a line can begin with such a part.
        end = end.min(line.match_indices(mark).map(|m| m.0).find(|m| *m > 40).unwrap_or(end));
    }
    let end = line.match_indices(" [").map(|m| m.0).find(|m| line[m + 2..].starts_with(|c: char| c.is_ascii_digit())).map_or(end, |m| m.min(end));
    let text = line[..end].trim_matches(['{', '}', ' ']);
    // The broken text itself comes with the first line in full.
    let text = text.split_once(" at character ").map_or(text, |t| t.0);
    short(&text.replace("}  {", ", ").replace("} {", ", "), 200)
}

/// "at character 147 of [{…" says where a text is broken. A person cannot
/// count to there, and a model even less.
fn around_character(line: &str) -> Option<String> {
    let (_, rest) = line.split_once("at character ")?;
    let (number, text) = rest.split_once(" of ")?;
    let at: usize = number.trim().parse().ok()?;
    let text: Vec<char> = text.chars().collect();
    let part: String = text.get(at.saturating_sub(50)..=at)?.iter().collect();
    // {"a":"{"b": the quote after the second bracket ends the text too early.
    let quotes = part.contains(":\"{\"") || part.contains(":\"[\"") || part.contains(":\"[{\"");
    let why = if quotes { "\n  the reason: JSON was put inside a quoted text, and its own quotes were not escaped as \\\"" } else { "" };
    Some(format!("…{part} <-- here{why}"))
}

fn read(path: &Path, left: &mut u64) -> Option<String> {
    let size = path.metadata().ok()?.len();
    if size > MAX_FILE || size > *left {
        return None;
    }
    *left -= size;
    Some(String::from_utf8_lossy(&std::fs::read(path).ok()?).into_owned())
}

impl Problem {
    /// The program calls it severe, and names no error.
    fn is_note(&self) -> bool {
        let lower = self.first.to_lowercase();
        lower.contains("severe") && !["exception", "error", "fail"].iter().any(|w| lower.contains(w))
    }

    /// Moments, because the same fault is often written to more than one log.
    fn moments(&self) -> Vec<&Time> {
        let mut out: Vec<&Time> = Vec::new();
        for t in self.hits.iter().filter_map(|h| h.time.as_ref()) {
            if out.last().is_none_or(|l| l.day != t.day || t.second != l.second) {
                out.push(t);
            }
        }
        out
    }

    /// "02:59:21 PM; 03:01:33 PM to 03:01:40 PM (4 times)"
    fn when(&self, max: usize) -> String {
        let mut spans: Vec<(&Time, &Time, usize)> = Vec::new();
        for t in self.moments() {
            match spans.last_mut() {
                Some(s) if s.1.day == t.day && t.second - s.1.second <= TOGETHER => *s = (s.0, t, s.2 + 1),
                _ => spans.push((t, t, 1)),
            }
        }
        let mut day = "";
        let mut out = Vec::new();
        let all = self.moments().len() <= max;
        if all {
            // So few that each of them can be named.
            spans = self.moments().into_iter().map(|t| (t, t, 1)).collect();
        }
        for (a, b, n) in spans.iter().take(max) {
            let date = if a.date == day { String::new() } else { format!("{}: ", a.date) };
            day = &a.date;
            out.push(if *n == 1 { format!("{date}{}", a.clock) } else { format!("{date}{} to {} ({n} times)", a.clock, b.clock) });
        }
        if spans.len() > max {
            out.push(format!("and {} more, the last at {}", spans.len() - max, spans[spans.len() - 1].1.clock));
        }
        if out.is_empty() { "no time in the log".into() } else { out.join("; ") }
    }

    fn how_often(&self) -> String {
        let (lines, moments) = (self.hits.len(), self.moments().len());
        let s = |n: usize| if n == 1 { "" } else { "s" };
        if moments == 0 || moments == lines { format!("{lines} time{}", s(lines)) } else { format!("{moments} time{}, in {lines} lines", s(moments)) }
    }
}

impl Found {
    /// One line for each log and each problem, for the overview.
    pub fn overview(&self) -> String {
        let mut logs: Vec<_> = self.logs.iter().collect();
        logs.sort_by_key(|l| l.problems == 0);
        let mut out = String::new();
        for l in logs {
            let when = l.from_to.as_ref().map_or(String::new(), |(a, b)| format!(", from {} {} to {}", a.date, a.clock, if a.date == b.date { b.clock.clone() } else { format!("{} {}", b.date, b.clock) }));
            out += &format!("- {}: {} lines, {} tell of a problem, {} a warning{when}\n", l.name, l.lines, l.problems, l.warnings);
        }
        if self.too_large > 0 {
            out += &format!("- {} more logs are too large to count\n", self.too_large);
        }
        let mut problems = String::new();
        for p in self.problems.iter().take(8) {
            problems += &format!("- {}: {}\n", p.how_often(), short(&p.says, 140));
        }
        if problems.is_empty() {
            problems = "No line tells of a problem.\n".into();
        }
        format!("Counted by the app in the logs:\n{}\n\nThe problems in them, without repeats:\n{problems}", crate::project::cut(&out, 3_000))
    }

    /// All that can be said about the problems, for a question about them.
    pub fn details(&self) -> String {
        if self.problems.is_empty() {
            return "The app looked through all lines of all logs. None tells of an error.\n".into();
        }
        let mut out = format!("The app looked through all lines of all logs and found {} different problems:\n", self.problems.len());
        let failing = |p: &Problem| ["unknownhost", "timeout", "connect", "http failed"].iter().any(|w| p.says.to_lowercase().contains(w));
        for (i, p) in self.problems.iter().enumerate().take(6) {
            let mut files = BTreeMap::<&str, usize>::new();
            p.hits.iter().for_each(|h| *files.entry(&self.logs[h.file].name).or_default() += 1);
            let files: Vec<String> = files.iter().take(6).map(|(f, n)| format!("{} ({n})", f.rsplit('/').next().unwrap_or(f))).collect();
            out += &format!("\nProblem {}: {}\n- How often: {}\n- When: {}\n- Lines in: {}\n", i + 1, p.says, p.how_often(), p.when(if i < 3 { 20 } else { 6 }), files.join(", "));
            let lower = p.first.to_lowercase();
            if let Some(m) = MEANINGS.iter().find(|m| lower.contains(m.0)) {
                out += &format!("- What it means: {}\n", m.1);
            }
            if p.is_note() {
                out += "- What it means: Only a note that the program itself marked as severe. It names no error.\n";
            }
            if p.first.len() > p.says.len() + 60 {
                out += &format!("- First one in full: {}\n", p.first);
            }
            if i < 3 && !p.is_note() {
                // Said for each problem, or a small model takes the place from the next one.
                let code: Vec<&str> = p.first.split("at ").skip(1).filter_map(|t| t.split('(').nth(1)?.split(')').next()).filter(|t| t.contains(':') && !t.contains(' ')).take(3).collect();
                out += &if code.is_empty() { "- Place in the code: the logs do not name one.\n".into() } else { format!("- Place in the code: {}\n", code.join(", called from ")) };
            }
            if i < 3 && !p.is_note() && !p.before.is_empty() {
                out += &format!("- Lines right before the first one: {}\n", p.before.join("\n    "));
            }
            if failing(p) {
                out += &self.around(p);
            }
        }
        if self.problems.len() > 6 {
            out += &format!("\n{} more problems came up less often.\n", self.problems.len() - 6);
        }
        out
    }

    /// Did the same connection work before and after?
    fn around(&self, p: &Problem) -> String {
        let all = p.moments();
        let (Some(a), Some(b), false) = (all.first(), all.last(), self.answered.is_empty()) else { return String::new() };
        let before = self.answered.iter().rfind(|t| t < a).map_or("none before it".into(), |t| format!("the last one before it at {}", t.clock));
        let after = self.answered.iter().find(|t| t > b).map_or("none after it".into(), |t| format!("the next one after it at {}, so the connection was back", t.clock));
        let during = self.answered.iter().filter(|t| t >= a && t <= b).count();
        let during = if a == b { String::new() } else { format!(", {during} between its first and last time") };
        format!("- Other web requests: {} in all logs got an answer, {before}{during}, and {after}.\n", self.answered.len())
    }

    /// Every line with a problem, for a file. `rows` is for a spreadsheet.
    pub fn table(&self, rows: bool) -> String {
        let mut out = String::new();
        let mut left = MAX_ROWS;
        let cell = |t: &Option<Time>| t.as_ref().map_or(("".into(), "".into()), |t| (t.date.clone(), t.clock.clone()));
        if rows {
            out += "Date,Time,Problem,Where\n";
        }
        for (i, p) in self.problems.iter().enumerate() {
            if !rows {
                let says = p.says.replace(['`', '|', '*', '<', '['], " ");
                out += &format!("\n### Problem {}: {}\n\n{}. {}\n\n| Date | Time | Where |\n| --- | --- | --- |\n", i + 1, short(&says, 160), p.how_often(), MEANINGS.iter().find(|m| p.says.to_lowercase().contains(m.0)).map_or("", |m| m.1));
            }
            // One row for each moment, with all the places it was written to.
            let mut shown: Vec<(&Hit, Vec<String>)> = Vec::new();
            for h in p.hits.iter().take(left) {
                let file = &self.logs[h.file].name;
                let place = format!("{} line {}", file.rsplit('/').next().unwrap_or(file), h.line);
                match shown.last_mut().filter(|l| h.time.is_some() && l.0.time == h.time) {
                    Some(l) => l.1.push(place),
                    None => shown.push((h, vec![place])),
                }
            }
            for (h, places) in shown {
                let (date, clock) = cell(&h.time);
                let places = places.join("; ");
                out += &if rows { format!("{date},{clock},\"{}\",{places}\n", p.says.replace('"', "\"\"")) } else { format!("| {date} | {clock} | {places} |\n") };
            }
            left = left.saturating_sub(p.hits.len());
        }
        if left == 0 && !rows {
            out += &format!("\nOnly the first {MAX_ROWS} lines are listed.\n");
        }
        out
    }
}

/// One line for each log, and each problem in them. Empty without logs.
pub fn facts(files: &[(String, PathBuf)]) -> String {
    find(files).map_or(String::new(), |f| f.overview())
}

/// Whether a question about logs is about what happened in them, and not
/// about another file. `before` is the answer for the last question.
pub fn asked(question: &str, others: &[String], before: bool) -> bool {
    let lower = question.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).collect();
    let about = [
        "log", "logs", "error", "errors", "issue", "issues", "problem", "problems", "wrong", "cause", "root", "occurrence", "occurrences", "occurances", "occurence", "occurences", "crash",
        "fail", "failed", "fails", "failure", "failures", "timestamp", "timestamps", "stamps", "exception", "exceptions", "happened", "bug", "bugs", "faults", "fault",
    ];
    let file = others.iter().any(|o| {
        let name = o.rsplit('/').next().unwrap_or(o).to_lowercase();
        lower.contains(&name) || name.split(|c: char| !c.is_alphanumeric()).any(|w| w.len() > 4 && words.contains(&w))
    });
    if words.iter().any(|w| about.contains(w)) {
        return true;
    }
    // "More detail, please" is still about the same.
    let on = ["more", "detail", "details", "detailed", "explain", "explore", "why", "when", "report", "summary", "summarize", "list", "times", "again", "answer", "answers", "mean", "means", "fix", "solve", "solution", "often"];
    before && !file && (words.len() <= 3 || words.iter().any(|w| on.contains(w)))
}

/// The last answer was not enough.
pub fn wants_more(question: &str) -> bool {
    let lower = question.to_lowercase();
    lower.split(|c: char| !c.is_alphanumeric()).any(|w| ["more", "detail", "details", "detailed", "deeper", "elaborate"].contains(&w))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log(text: &str) -> Found {
        let t = tempfile::tempdir().unwrap();
        let path = t.path().join("a.log");
        std::fs::write(&path, text).unwrap();
        find(&[("a.log".into(), path), ("b.txt".into(), "x".into())]).unwrap()
    }

    #[test]
    fn tells_problems_from_fields() {
        for yes in ["Error 12: no route", "x java.net.UnknownHostException: no", "3 tests failed", "<-- 500 https://a.example", "2026-01-01 ERROR db"] {
            assert!(problem_at(yes).is_some(), "{yes}");
        }
        for no in ["Swiped(errorMessage='', error='')", "{\"error\":null}", "0 errors", "\tat a.ErrorHandler.run", "<-- 200 https://a.example/error", "all well"] {
            assert!(problem_at(no).is_none(), "{no}");
        }
    }

    #[test]
    fn groups_by_cause_and_finds_the_times() {
        let f = log("{Start} {31 December 2026 09:12:01.5 AM}\n\
            <-- 200 https://a.example (5ms) [31 December 2026 09:13:00 AM]\n\
            <-- HTTP FAILED: java.net.UnknownHostException: Unable to resolve \"a\" [31 December 2026 02:59:21 PM]\n\
            {Sync} {failed. java.net.UnknownHostException: Unable to resolve \"a\"} {31 December 2026 02:59:21.090 PM}\n\
            {Sync} {failed. java.net.UnknownHostException: Unable to resolve \"a\"} {31 December 2026 03:01:21.090 PM}\n\
            warning: slow\n\
            org.json.JSONException: Unterminated object at character 7 of {\"a\":\"\"b\"}\n\tat org.json.X.y(X.java:1)\n\tat com.shop.Push.read(Push.kt:4)\n\n[31 December 2026 11:19:53 AM]\n\
            <-- 200 https://a.example (5ms) [31 December 2026 03:05:00 PM]\n");
        let o = f.overview();
        assert!(o.contains("a.log: 12 lines, 4 tell of a problem, 1 a warning, from 31 December 2026 09:12:01 AM to 03:05:00 PM"), "{o}");
        let d = f.details();
        for has in [
            "Problem 1: java.net.UnknownHostException: Unable to resolve \"a\"\n- How often: 2 times, in 3 lines\n- When: 31 December 2026: 02:59:21 PM; 03:01:21 PM\n",
            "31 December 2026: 11:19:53 AM", "com.shop.Push.read(Push.kt:4)", "{\"a\":\"\"b <-- here",
            "the last one before it at 09:13:00 AM, 0 between its first and last time, and the next one after it at 03:05:00 PM",
        ] {
            assert!(d.contains(has), "{has}\n---\n{d}");
        }
        assert_eq!(f.table(true).lines().count(), 4);
        assert!(f.table(false).contains("| 31 December 2026 | 03:01:21 PM | a.log line 5 |"));
        assert_eq!(facts(&[("b.txt".into(), "x".into())]), "");
    }

    #[test]
    fn reads_other_ways_to_write_a_time() {
        let t = |s: &str| times(s).next_back().map(|t| (t.date, t.clock, t.second));
        assert_eq!(t("2026-12-31T14:00:05.123Z ERROR"), Some(("2026-12-31".into(), "14:00:05".into(), 50_405)));
        assert_eq!(t("[2026-12-31 14:00:05,123] x"), Some(("2026-12-31".into(), "14:00:05".into(), 50_405)));
        assert_eq!(t("é 12:00:01 AM"), Some(("".into(), "12:00:01 AM".into(), 1)));
        assert_eq!(t("ratio 1:2:3"), None);
    }

    #[test]
    fn stays_with_the_logs_in_a_follow_up() {
        let files = ["Steps for Setting Up new Device v3.pdf".to_owned()];
        for yes in ["Explore this issues and provide the summary of occurances", "But what is the root cause?????", "Provide list of time stamps as report"] {
            assert!(asked(yes, &files, false), "{yes}");
        }
        assert!(asked("Provide more detailed answers to my query", &files, true) && !asked("Provide more detailed answers to my query", &files, false));
        assert!(!asked("Give me a summary of the device steps", &files, true));
    }
}
