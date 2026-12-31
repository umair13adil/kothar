//! Counts what is in log files: lines, errors, times. A small model cannot
//! count, and a log is too long for its memory.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

const MAX_FILE: u64 = 20_000_000;
const MAX_ALL: u64 = 100_000_000;

pub fn is_log(name: &str) -> bool {
    let name = name.to_lowercase();
    name.ends_with(".log") || name.ends_with(".out")
}

fn bad(line: &str) -> bool {
    ["error", "exception", "fatal", "failed", "failure", "crash", "panic"].iter().any(|w| line.contains(w))
}

/// One line for each log, and the errors that come up most. Empty without logs.
pub fn facts(files: &[(String, PathBuf)]) -> String {
    let mut out = String::new();
    let mut same = HashMap::<String, (usize, String)>::new();
    let (mut left, mut more, mut clean) = (MAX_ALL, 0, Vec::new());
    for (name, path) in files.iter().filter(|f| is_log(&f.0)) {
        let Some(text) = read(path, &mut left) else {
            more += 1;
            continue;
        };
        let (mut errors, mut warnings) = (0, 0);
        for line in text.lines() {
            let lower = line.to_lowercase();
            if bad(&lower) {
                errors += 1;
                let shape: String = line.trim().chars().take(180).map(|c| if c.is_ascii_digit() { '#' } else { c }).collect();
                same.entry(shape).or_insert_with(|| (0, format!("{name}: {}", line.trim().chars().take(180).collect::<String>()))).0 += 1;
            } else if lower.contains("warn") {
                warnings += 1;
            }
        }
        let when = times(&text).map_or(String::new(), |(a, b)| format!(", from {a} to {b}"));
        let line = format!("- {name}: {} lines, {errors} mention an error, {warnings} a warning{when}\n", text.lines().count());
        if errors > 0 { out += &line } else { clean.push(line) }
    }
    out.extend(clean);
    if out.is_empty() {
        return out;
    }
    if more > 0 {
        out += &format!("- {more} more logs are too large to count\n");
    }
    let mut most: Vec<_> = same.into_values().collect();
    most.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let lines: String = most.iter().take(8).map(|(n, l)| format!("- {n} times: {l}\n")).collect();
    let errors = if lines.is_empty() { "No line mentions an error.\n".into() } else { format!("The lines with errors that come up most, numbers aside:\n{lines}") };
    format!("Counted by the app in the logs:\n{}\n{errors}", crate::project::cut(&out, 4_000))
}

fn read(path: &Path, left: &mut u64) -> Option<String> {
    let size = path.metadata().ok()?.len();
    if size > MAX_FILE || size > *left {
        return None;
    }
    *left -= size;
    Some(String::from_utf8_lossy(&std::fs::read(path).ok()?).into_owned())
}

/// The first and the last time in a log, as they are written there.
fn times(text: &str) -> Option<(String, String)> {
    let b = text.as_bytes();
    let is = |i: usize| {
        let d = |n: usize| b.get(i + n).is_some_and(u8::is_ascii_digit);
        d(0) && d(1) && b.get(i + 2) == Some(&b':') && d(3) && d(4) && !(i > 0 && (b[i - 1].is_ascii_digit() || b[i - 1] == b':'))
    };
    let around = |i: usize| {
        let part = |c: &u8| c.is_ascii_alphanumeric() || b" ,.:/-+".contains(c);
        let from = (i.saturating_sub(20)..i).rev().take_while(|n| part(&b[*n])).last().unwrap_or(i);
        let to = (i..b.len().min(i + 15)).take_while(|n| part(&b[*n])).last().unwrap_or(i);
        String::from_utf8_lossy(&b[from..=to]).trim().to_owned()
    };
    let first = (0..b.len()).find(|i| is(*i))?;
    let last = (0..b.len()).rev().find(|i| is(*i))?;
    Some((around(first), around(last)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_errors_and_finds_the_times() {
        let t = tempfile::tempdir().unwrap();
        let path = t.path().join("a.log");
        std::fs::write(&path, "{Start} {31 December 2026 09:12:01.5 AM}\nError 12: no route\nwarning: slow\nError 99: no route\nEnd [31 December 2026 11:00:07 PM]").unwrap();
        let f = facts(&[("a.log".into(), path), ("b.txt".into(), "x".into())]);
        assert!(f.contains("a.log: 5 lines, 2 mention an error, 1 a warning, from 31 December 2026 09:12:01.5 AM to 31 December 2026 11:00:07 PM"), "{f}");
        assert!(f.contains("- 2 times: a.log: Error 12: no route"), "{f}");
        assert_eq!(facts(&[("b.txt".into(), "x".into())]), "");
    }
}
