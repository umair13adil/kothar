//! Text out of PDF, Word, Excel and PowerPoint files, and a short check of
//! tables, so that a small model explains results instead of counting itself.
//!
//! These files come from anywhere and their formats are large. So each one is
//! read by a second copy of the app, with a time limit: a broken file can end
//! that copy, but not the chat. Kothar never writes these formats.

use anyhow::{bail, Context, Result};
use calamine::{Data, Reader as _};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

const MAX_FILE: u64 = 60_000_000;
/// Of text from one document, about 100 pages.
const MAX_TEXT: usize = 400_000;
/// Of data inside a Word or PowerPoint file, which is a zip.
const MAX_UNPACKED: u64 = 40_000_000;
const MAX_ROWS: usize = 20_000;
const LIMIT: Duration = Duration::from_secs(20);

pub fn is_document(name: &str) -> bool {
    matches!(extension(name).as_str(), "pdf" | "docx" | "pptx" | "xlsx" | "xlsm" | "xls" | "ods")
}

/// Formats that people have but Kothar cannot open.
pub fn is_closed(name: &str) -> bool {
    matches!(extension(name).as_str(), "doc" | "ppt" | "pages" | "numbers" | "key" | "odt" | "rtf")
}

pub fn is_table(name: &str) -> bool {
    matches!(extension(name).as_str(), "csv" | "tsv" | "xlsx" | "xlsm" | "xls" | "ods")
}

fn extension(name: &str) -> String {
    name.rsplit_once('.').map_or(String::new(), |x| x.1.to_lowercase())
}

type Key = (PathBuf, u64, Option<SystemTime>);
/// What was read, kept while the program runs. An error is kept too.
static READ: LazyLock<Mutex<HashMap<Key, Result<String, String>>>> = LazyLock::new(Default::default);

fn key(path: &Path) -> Result<Key> {
    let m = path.metadata()?;
    Ok((path.to_owned(), m.len(), m.modified().ok()))
}

/// The text of a document. `path` must already be checked to be in the folder.
pub fn text(path: &Path) -> Result<String> {
    let key = key(path)?;
    if let Some(known) = READ.lock().unwrap().get(&key) {
        return known.clone().map_err(anyhow::Error::msg);
    }
    let result = if cfg!(test) { extract(path) } else { in_helper(path) }.map_err(|e| format!("{e:#}"));
    let mut all = READ.lock().unwrap();
    if all.len() > 2_000 {
        all.clear();
    }
    all.insert(key, result.clone());
    result.map_err(anyhow::Error::msg)
}

/// The text if it was read before, without waiting for anything.
pub fn known_text(path: &Path) -> Option<String> {
    READ.lock().unwrap().get(&key(path).ok()?)?.clone().ok()
}

/// Why a document could not be read, if that was tried.
pub fn known_problem(path: &Path) -> Option<String> {
    READ.lock().unwrap().get(&key(path).ok()?)?.clone().err()
}

/// Reads documents ahead, a few at a time, until all are read or time is up.
pub fn read_ahead(paths: Vec<PathBuf>, limit: Duration) {
    let end = Instant::now() + limit;
    let next = Mutex::new(paths.into_iter());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                while Instant::now() < end {
                    let Some(path) = next.lock().unwrap().next() else { break };
                    let _ = text(&path);
                }
            });
        }
    });
}

fn in_helper(path: &Path) -> Result<String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut cmd = Command::new(crate::edition::helper()?);
    cmd.arg("read-document").arg(path).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    crate::process::hide_console(&mut cmd);
    let mut child = cmd.spawn()?;
    let mut out = child.stdout.take().expect("piped");
    let reader = std::thread::spawn(move || {
        let mut b = Vec::new();
        out.read_to_end(&mut b).map(|_| b)
    });
    let end = Instant::now() + LIMIT;
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            bail!("{name} takes too long to read");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let said = String::from_utf8_lossy(&reader.join().expect("reader")?).into_owned();
    match status.code() {
        Some(0) => Ok(said),
        Some(3) => bail!("{said}"),
        _ => bail!("{name} could not be read. It may be damaged"),
    }
}

/// The `read-document` helper.
pub fn helper_main(path: &Path) -> i32 {
    match extract(path) {
        Ok(text) => {
            print!("{text}");
            0
        }
        Err(e) => {
            print!("{e:#}");
            3
        }
    }
}

fn extract(path: &Path) -> Result<String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    if path.metadata()?.len() > MAX_FILE {
        bail!("{name} is too large to read");
    }
    let mut text = match extension(&name).as_str() {
        "pdf" => pdf(path, &name)?,
        "docx" => word(path)?,
        "pptx" => slides(path)?,
        "xlsx" | "xlsm" | "xls" | "ods" => sheets(path)?,
        _ => bail!("{name} is not a document Kothar can read"),
    };
    if text.trim().is_empty() {
        bail!("{name} has no text");
    }
    if text.len() > MAX_TEXT {
        let mut end = MAX_TEXT;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text += "\n(the document goes on, but Kothar reads only this much)";
    }
    Ok(text)
}

fn pdf(path: &Path, name: &str) -> Result<String> {
    let pages = pdf_extract::extract_text_by_pages(path).map_err(|e| match e {
        pdf_extract::OutputError::PdfError(e) if e.to_string().to_lowercase().contains("crypt") => {
            anyhow::anyhow!("{name} is protected with a password")
        }
        _ => anyhow::anyhow!("{name} could not be read. It may be damaged or protected"),
    })?;
    if pages.iter().all(|p| p.trim().is_empty()) {
        bail!("{name} has only pictures of its pages, probably from a scanner. Kothar cannot read those yet");
    }
    // The PDF reader mixes up the letters of these scripts. A model would make
    // up a meaning for them, which is worse than no answer.
    let letters = || pages.iter().flat_map(|p| p.chars()).filter(|c| c.is_alphabetic());
    let from_right = letters().filter(|c| matches!(*c as u32, 0x590..=0x8ff | 0xfb1d..=0xfdff | 0xfe70..=0xfefc)).count();
    if from_right * 4 > letters().count() {
        bail!("{name} is in a right-to-left script such as Urdu, Arabic or Hebrew. Kothar cannot read those in a PDF yet, only in Word files");
    }
    let mut out = String::new();
    for (i, page) in pages.iter().enumerate() {
        if pages.len() > 1 {
            out += &format!("[Page {}]\n", i + 1);
        }
        let mut empty = true;
        for line in page.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")) {
            if !line.is_empty() {
                out += &line;
                out.push('\n');
            } else if !empty {
                out.push('\n');
            }
            empty = line.is_empty();
        }
    }
    Ok(out)
}

fn word(path: &Path) -> Result<String> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path)?).context("not a Word file")?;
    xml_text(&unpack(&mut zip, "word/document.xml")?)
}

fn slides(path: &Path) -> Result<String> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path)?).context("not a PowerPoint file")?;
    let number = |n: &str| n.strip_prefix("ppt/slides/slide")?.strip_suffix(".xml")?.parse::<u32>().ok();
    let mut all: Vec<_> = zip.file_names().filter_map(|n| number(&n.ok()?)).collect();
    all.sort();
    let mut out = String::new();
    for n in all {
        out += &format!("[Slide {n}]\n{}\n", xml_text(&unpack(&mut zip, &format!("ppt/slides/slide{n}.xml"))?)?);
    }
    Ok(out)
}

fn unpack(zip: &mut zip::ZipArchive<std::fs::File>, name: &str) -> Result<String> {
    let mut text = String::new();
    let part = zip.by_name(name).with_context(|| format!("{name} is missing in the file"))?;
    part.take(MAX_UNPACKED).read_to_string(&mut text)?;
    Ok(text)
}

/// The text in Word and PowerPoint XML: `t` is text and `p` a paragraph.
fn xml_text(xml: &str) -> Result<String> {
    use quick_xml::events::Event::*;
    let mut r = quick_xml::Reader::from_str(xml);
    let mut out = String::new();
    let (mut in_text, mut cell) = (false, 0);
    loop {
        match r.read_event()? {
            Start(e) if e.local_name().as_ref() == "t" => in_text = true,
            End(e) => match e.local_name().as_ref() {
                "t" => in_text = false,
                // Cells of a table stay on one line.
                "p" if cell > 0 => out.push(' '),
                "p" => out.push('\n'),
                "tc" => {
                    cell -= 1;
                    out.push_str("| ");
                }
                "tr" => out.push('\n'),
                _ => {}
            },
            Start(e) if e.local_name().as_ref() == "tc" => cell += 1,
            Empty(e) if matches!(e.local_name().as_ref(), "ta" | "br") => out.push(' '),
            Text(t) if in_text => out += &t,
            GeneralRef(e) if in_text => {
                let known = match e.as_ref() {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ => e.resolve_char_ref()?,
                };
                out.extend(known);
            }
            Eof => return Ok(out),
            _ => {}
        }
    }
}

type Rows = Vec<Vec<String>>;

fn sheets(path: &Path) -> Result<String> {
    let mut book = calamine::open_workbook_auto(path).context("not a spreadsheet Kothar can read")?;
    let mut out = String::new();
    for name in book.sheet_names() {
        let Ok(range) = book.worksheet_range(&name) else { continue };
        let rows: Rows = range.rows().take(MAX_ROWS).map(|r| r.iter().map(cell).collect()).collect();
        if rows.iter().flatten().all(String::is_empty) {
            continue;
        }
        out += &format!("[Sheet {name}]\n{}\nRows:\n", check(&rows, range.start().map_or(0, |s| s.0 as usize), range.height() > MAX_ROWS));
        for r in rows {
            out += r.join(" | ").trim_end();
            out.push('\n');
        }
    }
    Ok(out)
}

fn cell(d: &Data) -> String {
    match d {
        Data::Empty => String::new(),
        Data::DateTime(t) => match t.as_datetime() {
            Some(t) if t.time() == Default::default() => t.date().to_string(),
            Some(t) => t.to_string(),
            None => d.to_string(),
        },
        _ => d.to_string().split_whitespace().collect::<Vec<_>>().join(" "),
    }
}

/// The check of a table for the overview of a folder, or `None` if it is not
/// one. For spreadsheets it is the part before the rows.
pub fn table_check(path: &Path) -> Option<String> {
    if is_document(path.to_str()?) {
        let text = text(path).ok()?;
        let parts = text.split("[Sheet ").skip(1).map(|s| format!("Sheet {}", s.split("\nRows:\n").next().unwrap_or(s)));
        return Some(parts.take(5).collect::<Vec<_>>().join("\n").replacen(']', "", 1));
    }
    let size = path.metadata().ok()?.len();
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(MAX_UNPACKED / 2).read_to_end(&mut bytes).ok()?;
    let first = bytes.split(|b| *b == b'\n').next()?;
    let mark = [b',', b';', b'\t'].into_iter().max_by_key(|m| first.iter().filter(|b| *b == m).count())?;
    let mut csv = csv::ReaderBuilder::new().has_headers(false).flexible(true).delimiter(mark).from_reader(&bytes[..]);
    let mut rows = Rows::new();
    let mut more = size > bytes.len() as u64;
    for r in csv.byte_records().map_while(|r| r.ok()) {
        if rows.len() >= MAX_ROWS {
            more = true;
            break;
        }
        rows.push(r.iter().map(|c| String::from_utf8_lossy(c).trim().to_owned()).collect());
    }
    (rows.len() > 1).then(|| check(&rows, 0, more) + &all_rows(&rows, more))
}

/// A model that sees only the sums puts those into rows. So it gets every row
/// of a small table, and for others the hint that it has not seen them.
fn all_rows(rows: &[Vec<String>], more: bool) -> String {
    let text: Vec<String> = rows.iter().map(|r| r.join(" | ")).collect();
    let text = text.join("\n");
    if more || rows.len() > 25 || text.len() > 1_200 {
        return "\nThe rows are not shown here. Read the file before you use one.".into();
    }
    format!("\nAll rows:\n{text}")
}

/// Counts what a small model cannot: rows, empty cells, sums and odd values.
/// `above` is how many empty rows the file has before these.
fn check(rows: &[Vec<String>], above: usize, more: bool) -> String {
    // People put a title over a table. The headings are the first row that is
    // about as full as the rows after it.
    let full = |r: &Vec<String>| r.iter().filter(|c| !c.is_empty()).count();
    let most = rows.iter().take(50).map(full).max().unwrap_or(0);
    let top = rows.iter().position(|r| full(r) * 3 >= most * 2).unwrap_or(0);
    let (head, body) = rows[top..].split_first().expect("a table has rows");
    let mut out = String::new();
    let title: Vec<_> = rows[..top].iter().flatten().filter(|c| !c.is_empty()).map(String::as_str).collect();
    if !title.is_empty() {
        out += &format!("Above the table: {}\n", title.join(" ").chars().take(200).collect::<String>());
    }
    // As a spreadsheet program counts them.
    let number = above + top + 2;
    out += &format!("{} rows under the headings, {} columns", body.len(), head.len());
    if more {
        out += &format!(". Only the first {} rows were checked", rows.len());
    }
    let mut seen = HashSet::new();
    let twice = body.iter().filter(|r| r.iter().any(|c| !c.is_empty()) && !seen.insert(*r)).count();
    if twice > 0 {
        out += &format!(". {twice} rows are exact copies of others");
    }
    for (i, name) in head.iter().enumerate().take(25) {
        let cells: Vec<(usize, &str)> =
            body.iter().enumerate().map(|(n, r)| (n + number, r.get(i).map_or("", String::as_str))).filter(|c| !c.1.is_empty()).collect();
        let name: String = if name.is_empty() { format!("column {}", i + 1) } else { name.chars().take(40).collect() };
        out += &format!("\n- {name}: ");
        let numbers: Vec<(usize, f64)> = cells.iter().filter_map(|(n, c)| Some((*n, c.parse().ok()?))).collect();
        if cells.is_empty() {
            out += "empty";
            continue;
        }
        if numbers.len() * 10 >= cells.len() * 9 {
            let mut sorted: Vec<f64> = numbers.iter().map(|x| x.1).collect();
            sorted.sort_by(f64::total_cmp);
            let sum: f64 = sorted.iter().sum();
            let at = |part: usize| sorted[(sorted.len() - 1) * part / 4];
            out += &format!(
                "numbers from {} to {}, sum {}, average {}",
                short(sorted[0]), short(sorted[sorted.len() - 1]), short(sum), short(sum / sorted.len() as f64)
            );
            let far = 3.0 * (at(3) - at(1));
            let odd: Vec<_> = numbers.iter().filter(|x| far > 0.0 && (x.1 > at(3) + far || x.1 < at(1) - far)).collect();
            if sorted.len() >= 8 && !odd.is_empty() {
                let some: Vec<_> = odd.iter().take(3).map(|x| format!("{} in row {}", short(x.1), x.0)).collect();
                out += &format!(", unusual: {}", some.join(", "));
            }
        } else {
            let mut count = HashMap::<&str, usize>::new();
            for (_, c) in &cells {
                *count.entry(c).or_default() += 1;
            }
            let date = |c: &str| c.len() >= 10 && c.as_bytes()[4] == b'-' && c.as_bytes()[7] == b'-';
            if cells.iter().all(|c| date(c.1)) {
                let (first, last) = (cells.iter().map(|c| c.1).min(), cells.iter().map(|c| c.1).max());
                out += &format!("dates from {} to {}", first.unwrap_or(""), last.unwrap_or(""));
            } else {
                let mut top: Vec<_> = count.iter().collect();
                top.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
                let some: Vec<_> = top.iter().take(4).map(|(c, n)| format!("{} ({n})", c.chars().take(30).collect::<String>())).collect();
                out += &format!("text, {} different: {}", count.len(), some.join(", "));
            }
        }
        if cells.len() < body.len() {
            let gap = body.iter().position(|r| r.get(i).is_none_or(String::is_empty)).unwrap_or(0) + number;
            let empty = body.len() - cells.len();
            out += &if empty == 1 { format!(", 1 empty cell, in row {gap}") } else { format!(", {empty} empty cells, the first in row {gap}") };
        }
    }
    out
}

fn short(n: f64) -> String {
    let s = format!("{n:.2}");
    s.trim_end_matches('0').trim_end_matches('.').into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zipped(path: &Path, parts: &[(&str, &str)]) {
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, text) in parts {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn reads_word_and_powerpoint() {
        let t = tempfile::tempdir().unwrap();
        let doc = t.path().join("a.docx");
        let body = "<w:p><w:r><w:t>Tom &amp; </w:t></w:r><w:r><w:t>Li</w:t></w:r></w:p><w:tbl><w:tr><w:tc><w:p><w:r><w:t>Rent</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>850</w:t></w:r></w:p></w:tc></w:tr></w:tbl>";
        zipped(&doc, &[("word/document.xml", &format!("<w:document>{body}</w:document>"))]);
        assert_eq!(text(&doc).unwrap(), "Tom & Li\nRent | 850 | \n");
        let show = t.path().join("a.pptx");
        let slide = |s: &str| format!("<p:sld><a:p><a:t>{s}</a:t></a:p></p:sld>");
        zipped(&show, &[("ppt/slides/slide10.xml", &slide("end")), ("ppt/slides/slide2.xml", &slide("start"))]);
        assert_eq!(text(&show).unwrap(), "[Slide 2]\nstart\n\n[Slide 10]\nend\n\n");
    }

    #[test]
    fn broken_files_give_an_error() {
        let t = tempfile::tempdir().unwrap();
        for name in ["a.pdf", "a.docx", "a.xlsx", "a.pptx"] {
            let p = t.path().join(name);
            std::fs::write(&p, b"%PDF-1.7 not really").unwrap();
            assert!(text(&p).is_err(), "{name}");
            assert!(known_text(&p).is_none());
        }
    }

    #[test]
    fn checks_a_table() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.csv");
        let mut s = String::from("day;shop;units\n");
        for i in 1..=20 {
            s += &format!("2026-01-{i:02};\"No; {}\";{}\n", i % 2, if i == 7 { "900".into() } else if i == 9 { String::new() } else { i.to_string() });
        }
        s += "2026-01-20;\"No; 0\";20\n";
        std::fs::write(&p, s).unwrap();
        let c = table_check(&p).unwrap();
        for want in [
            "21 rows under the headings, 3 columns. 1 rows are exact copies", "day: dates from 2026-01-01 to 2026-01-20",
            "shop: text, 2 different: No; 0 (11)", "numbers from 1 to 900, sum 1114", "unusual: 900 in row 8", "1 empty cell, in row 10",
        ] {
            assert!(c.contains(want), "{want} is missing in {c}");
        }
    }

    #[test]
    fn finds_the_headings_under_a_title() {
        let row = |cells: &[&str]| cells.iter().map(|c| c.to_string()).collect::<Vec<_>>();
        let c = check(&[row(&["Expenses 2026", "", ""]), row(&["", "", ""]), row(&["day", "shop", "sum"]), row(&["Mon", "", "3"])], 1, false);
        assert!(c.starts_with("Above the table: Expenses 2026\n1 rows under the headings"), "{c}");
        assert!(c.contains("shop: empty") && c.contains("sum: numbers from 3 to 3"), "{c}");
        let c = check(&[row(&["day", "shop"]), row(&["Mon", "a"]), row(&["Tue", ""])], 1, false);
        assert!(c.contains("1 empty cell, in row 4"), "{c}");
    }
}
