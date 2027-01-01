//! Makes PDF, Word and Excel files from the text a model writes: Markdown for
//! the first two, rows with commas for the third. The user sees that text
//! before the file is made, and the same text always gives the same file.

use anyhow::{bail, Context, Result};
use krilla::geom::{PathBuilder, Point};
use krilla::page::PageSettings;
use krilla::paint::Stroke;
use krilla::text::{Font, TextDirection};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::io::Write;
use std::path::Path;

/// The kinds of file that this makes.
pub fn is_made(name: &str) -> bool {
    matches!(extension(name).as_str(), "pdf" | "docx" | "xlsx")
}

/// Pictures, sound, video and packed files. A language model cannot make them,
/// and its text under such a name would be a broken file.
pub fn is_media(name: &str) -> bool {
    matches!(
        extension(name).as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "bmp" | "tif" | "tiff" | "ico" | "mp4" | "mov" | "avi" | "mkv" | "webm"
            | "mp3" | "wav" | "m4a" | "aac" | "flac" | "ogg" | "zip" | "gz" | "7z" | "rar" | "dmg" | "exe" | "epub"
    )
}

fn extension(name: &str) -> String {
    name.rsplit_once('.').map_or(String::new(), |x| x.1.to_lowercase())
}

/// The bytes of the file that `text` becomes at `path`.
pub fn bytes(path: &Path, text: &str) -> Result<Vec<u8>> {
    let name = path.to_string_lossy();
    match extension(&name).as_str() {
        "pdf" => pdf(&blocks(text)),
        "docx" => docx(&blocks(text)),
        "xlsx" => xlsx(text),
        _ => Ok(text.as_bytes().to_vec()),
    }
}

/* The Markdown */

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Style {
    bold: bool,
    italic: bool,
    code: bool,
}

type Runs = Vec<(Style, String)>;

#[derive(Debug, PartialEq)]
enum Block {
    Heading(u8, Runs),
    /// With how far it is moved in.
    Text(usize, Runs),
    Item(usize, String, Runs),
    Code(String),
    Table(Vec<Vec<Runs>>),
    Rule,
}

/// Small models at times put the whole document in a code block.
fn unfenced(text: &str) -> &str {
    let t = text.trim();
    let inner = t.strip_prefix("```markdown").or_else(|| t.strip_prefix("```md")).and_then(|r| r.strip_suffix("```"));
    inner.unwrap_or(text)
}

fn blocks(text: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut style = Style::default();
    let mut runs: Runs = Vec::new();
    let mut lists: Vec<Option<u64>> = Vec::new();
    let mut marker: Option<String> = None;
    let (mut quote, mut code, mut link) = (0, None::<String>, String::new());
    let mut table: Vec<Vec<Runs>> = Vec::new();
    // What was collected becomes a paragraph, or the text of a list item.
    fn flush(out: &mut Vec<Block>, runs: &mut Runs, marker: &mut Option<String>, depth: usize) {
        if runs.iter().all(|r| r.1.trim().is_empty()) && marker.is_none() {
            return runs.clear();
        }
        let runs = std::mem::take(runs);
        out.push(match marker.take() {
            Some(m) => Block::Item(depth, m, runs),
            None => Block::Text(depth, runs),
        });
    }
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    for event in Parser::new_ext(unfenced(text), options) {
        let depth = lists.len() + quote;
        match event {
            Event::Start(Tag::Strong) => style.bold = true,
            Event::End(TagEnd::Strong) => style.bold = false,
            Event::Start(Tag::Emphasis) => style.italic = true,
            Event::End(TagEnd::Emphasis) => style.italic = false,
            Event::Start(Tag::Link { dest_url, .. }) => link = dest_url.into_string(),
            Event::End(TagEnd::Link) => {
                // On paper nobody can click, so the address is there to read.
                let shown: String = runs.iter().map(|r| r.1.as_str()).collect();
                if !shown.ends_with(link.trim_start_matches("mailto:")) {
                    runs.push((style, format!(" ({link})")));
                }
            }
            Event::Start(Tag::List(first)) => {
                flush(&mut out, &mut runs, &mut marker, depth);
                lists.push(first);
            }
            Event::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Event::Start(Tag::Item) => {
                marker = Some(match lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        format!("{}.", *n - 1)
                    }
                    _ => "•".into(),
                });
            }
            Event::End(TagEnd::Item) => flush(&mut out, &mut runs, &mut marker, depth),
            Event::TaskListMarker(done) => marker = Some(if done { "[x]" } else { "[ ]" }.into()),
            Event::Start(Tag::BlockQuote(_)) => quote += 1,
            Event::End(TagEnd::BlockQuote(_)) => quote -= 1,
            Event::Start(Tag::CodeBlock(_)) => {
                flush(&mut out, &mut runs, &mut marker, depth);
                code = Some(String::new());
            }
            Event::End(TagEnd::CodeBlock) => out.push(Block::Code(code.take().unwrap_or_default().trim_end().into())),
            Event::End(TagEnd::Paragraph) => flush(&mut out, &mut runs, &mut marker, depth),
            Event::Start(Tag::Heading { .. }) => flush(&mut out, &mut runs, &mut marker, depth),
            Event::End(TagEnd::Heading(level)) => {
                let n = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    _ => 3,
                };
                out.push(Block::Heading(n, std::mem::take(&mut runs)));
            }
            Event::Start(Tag::Table(_)) => flush(&mut out, &mut runs, &mut marker, depth),
            Event::Start(Tag::TableHead | Tag::TableRow) => table.push(Vec::new()),
            Event::End(TagEnd::TableCell) => {
                if let Some(row) = table.last_mut() {
                    row.push(std::mem::take(&mut runs));
                }
            }
            Event::End(TagEnd::Table) => out.push(Block::Table(std::mem::take(&mut table))),
            Event::Rule => out.push(Block::Rule),
            Event::Text(t) => match &mut code {
                Some(c) => c.push_str(&t),
                None => runs.push((style, t.into_string())),
            },
            Event::Code(t) => runs.push((Style { code: true, ..style }, t.into_string())),
            // Models write short lines under each other and mean them so. Only a
            // long line is one that was cut to fit.
            Event::SoftBreak => {
                let line = runs.iter().rev().map(|(_, t)| t.as_str()).take_while(|t| *t != "\n").map(|t| t.chars().count()).sum::<usize>();
                runs.push((style, if line < SHORT { "\n" } else { " " }.into()));
            }
            Event::HardBreak => runs.push((style, "\n".into())),
            Event::InlineHtml(t) | Event::Html(t) if t.trim_start().to_lowercase().starts_with("<br") => runs.push((style, "\n".into())),
            // Not markup here, so it is text that happens to look like it.
            Event::InlineHtml(t) | Event::Html(t) => runs.push((style, t.into_string())),
            Event::End(TagEnd::HtmlBlock) => flush(&mut out, &mut runs, &mut marker, depth),
            _ => {}
        }
    }
    flush(&mut out, &mut runs, &mut marker, 0);
    out
}

/* PDF */

/// Characters. A shorter line ends where it was meant to end.
const SHORT: usize = 55;

const PAGE: (f32, f32) = (595.0, 842.0); // A4
const MARGIN: f32 = 60.0;
const WIDTH: f32 = PAGE.0 - 2.0 * MARGIN;
const BODY: f32 = 11.0;
const INDENT: f32 = 18.0;

static FONTS: [&[u8]; 3] = [
    include_bytes!("../fonts/NotoSans-Regular.ttf"),
    include_bytes!("../fonts/NotoSans-Bold.ttf"),
    include_bytes!("../fonts/NotoSansMono-Regular.ttf"),
];

enum Draw {
    Text { x: f32, y: f32, font: usize, size: f32, text: String },
    Line { x: f32, y: f32, to: f32 },
}

struct Layout<'a> {
    faces: Vec<ttf_parser::Face<'a>>,
    pages: Vec<Vec<Draw>>,
    y: f32,
}

/// Pieces of one line, each with its place from the left.
type Line = Vec<(f32, usize, String)>;

impl Layout<'_> {
    fn width(&self, font: usize, size: f32, text: &str) -> f32 {
        let f = &self.faces[font];
        let units: f32 = text.chars().filter_map(|c| f.glyph_hor_advance(f.glyph_index(c)?)).map(f32::from).sum();
        units * size / f32::from(f.units_per_em())
    }

    /// Only what the fonts can show. Signs that they lack are replaced or left
    /// out, but never letters: then the text would say something else.
    fn shown(&self, font: usize, text: &str) -> Result<String> {
        let mut out = String::new();
        for c in text.chars() {
            match c {
                '\n' => out.push(c),
                '\t' => out.push_str("    "),
                _ if c.is_control() => {}
                _ if self.faces[font].glyph_index(c).is_some() => out.push(c),
                '→' | '⇒' | '➡' => out.push_str("->"),
                '←' => out.push_str("<-"),
                '✓' | '✔' | '✅' | '☑' => out.push_str("[x]"),
                '☐' => out.push_str("[ ]"),
                '≥' => out.push_str(">="),
                '≤' => out.push_str("<="),
                _ if c.is_alphanumeric() => bail!(
                    "Kothar's PDF fonts do not have the letter \"{c}\". Nothing was written. Call write_file again with the same text and a name that ends in .docx, which works for every language"
                ),
                _ => {}
            }
        }
        Ok(out)
    }

    fn wrap(&self, runs: &Runs, size: f32, width: f32, bold: bool) -> Result<Vec<Line>> {
        let mut lines: Vec<Line> = vec![Vec::new()];
        let mut x = 0.0;
        // A word can have parts in different fonts, and stays together.
        let mut words: Vec<Vec<(usize, String)>> = vec![Vec::new()];
        for (style, text) in runs {
            let font = if style.code { 2 } else { usize::from(style.bold || bold) };
            for piece in self.shown(font, text)?.split_inclusive([' ', '\n']) {
                words.last_mut().expect("never empty").push((font, piece.into()));
                if piece.ends_with([' ', '\n']) {
                    words.push(Vec::new());
                }
            }
        }
        for word in words {
            let wide: f32 = word.iter().map(|(f, t)| self.width(*f, size, t.trim_end())).sum();
            if x > 0.0 && x + wide > width {
                lines.push(Vec::new());
                x = 0.0;
            }
            for (font, text) in word {
                let ends = text.ends_with('\n');
                let mut part = String::new();
                let mut start = x;
                for c in text.trim_end_matches('\n').chars() {
                    let w = self.width(font, size, c.encode_utf8(&mut [0; 4]));
                    // Longer than a line, such as an address.
                    if x + w > width && c != ' ' && x > 0.0 {
                        lines.last_mut().expect("never empty").push((start, font, std::mem::take(&mut part)));
                        lines.push(Vec::new());
                        (x, start) = (0.0, 0.0);
                    }
                    part.push(c);
                    x += w;
                }
                lines.last_mut().expect("never empty").push((start, font, part));
                if ends {
                    lines.push(Vec::new());
                    x = 0.0;
                }
            }
        }
        while lines.len() > 1 && lines.last().is_some_and(|l| l.iter().all(|p| p.2.trim().is_empty())) {
            lines.pop();
        }
        Ok(lines)
    }

    /// Goes to a new page unless there is so much room left on this one.
    fn room(&mut self, height: f32) {
        if self.y + height > PAGE.1 - MARGIN {
            self.pages.push(Vec::new());
            self.y = MARGIN;
        }
    }

    fn line(&mut self, x: f32, y: f32, size: f32, line: Line) {
        let page = self.pages.last_mut().expect("never empty");
        for (at, font, text) in line {
            if !text.trim().is_empty() {
                page.push(Draw::Text { x: x + at, y, font, size, text });
            }
        }
    }

    fn text(&mut self, x: f32, size: f32, bold: bool, runs: &Runs) -> Result<()> {
        for line in self.wrap(runs, size, PAGE.0 - MARGIN - x, bold)? {
            self.room(size * 1.45);
            self.line(x, self.y + size, size, line);
            self.y += size * 1.45;
        }
        Ok(())
    }

    fn table(&mut self, rows: &[Vec<Runs>]) -> Result<()> {
        const SIZE: f32 = 9.5;
        const PAD: f32 = 5.0;
        let n = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
        // Each column gets what it needs, or a fair share if that is too much.
        let mut need = vec![24.0_f32; n];
        for row in rows {
            for (i, cell) in row.iter().enumerate() {
                let w: f32 = cell.iter().map(|(s, t)| self.width(if s.code { 2 } else { 1 }, SIZE, t)).sum();
                need[i] = need[i].max(w + 2.0 * PAD + 1.0);
            }
        }
        let fair = WIDTH / n as f32;
        let spare: f32 = need.iter().map(|w| (fair - w).max(0.0)).sum();
        let over: f32 = need.iter().map(|w| (w - fair).max(0.0)).sum();
        let part = if over > spare { spare / over } else { 1.0 };
        let wide: Vec<f32> = need.iter().map(|w| if *w > fair { fair + (w - fair) * part } else { *w }).collect();
        let total: f32 = wide.iter().sum();
        self.y += 4.0;
        for (r, row) in rows.iter().enumerate() {
            let cells: Vec<Vec<Line>> =
                row.iter().zip(&wide).map(|(c, w)| self.wrap(c, SIZE, w - 2.0 * PAD, r == 0)).collect::<Result<_>>()?;
            let tall = cells.iter().map(Vec::len).max().unwrap_or(1);
            self.room((tall as f32 * SIZE * 1.4 + 2.0 * PAD).min(PAGE.1 - 2.0 * MARGIN));
            self.y += PAD;
            let mut cells: Vec<_> = cells.into_iter().map(Vec::into_iter).collect();
            for _ in 0..tall {
                self.room(SIZE * 1.4);
                let mut x = MARGIN;
                for (cell, w) in cells.iter_mut().zip(&wide) {
                    if let Some(line) = cell.next() {
                        self.line(x + PAD, self.y + SIZE, SIZE, line);
                    }
                    x += w;
                }
                self.y += SIZE * 1.4;
            }
            self.y += PAD;
            let y = self.y;
            self.pages.last_mut().expect("never empty").push(Draw::Line { x: MARGIN, y, to: MARGIN + total });
        }
        self.y += 10.0;
        Ok(())
    }
}

fn pdf(blocks: &[Block]) -> Result<Vec<u8>> {
    let faces = FONTS.iter().map(|f| ttf_parser::Face::parse(f, 0)).collect::<Result<_, _>>()?;
    let mut l = Layout { faces, pages: vec![Vec::new()], y: MARGIN };
    for (i, b) in blocks.iter().enumerate() {
        match b {
            Block::Heading(n, runs) => {
                let size = [22.0, 16.0, 13.0][usize::from(*n - 1)];
                if i > 0 {
                    l.y += size * 0.6;
                }
                // A title does not stay alone at the end of a page.
                l.room(size * 1.45 + 40.0);
                l.text(MARGIN, size, true, runs)?;
                l.y += 4.0;
            }
            Block::Text(depth, runs) => {
                l.text(MARGIN + INDENT * *depth as f32, BODY, false, runs)?;
                l.y += 7.0;
            }
            Block::Item(depth, marker, runs) => {
                let x = MARGIN + INDENT * depth.min(&8).to_owned() as f32 + 4.0;
                l.room(BODY * 1.45);
                let left = x - 5.0 - l.width(0, BODY, marker);
                let y = l.y + BODY;
                l.line(left, y, BODY, vec![(0.0, 0, marker.clone())]);
                l.text(x, BODY, false, runs)?;
                l.y += 3.0;
                if !matches!(blocks.get(i + 1), Some(Block::Item(..))) {
                    l.y += 4.0;
                }
            }
            Block::Code(text) => {
                l.text(MARGIN + INDENT, 9.5, false, &vec![(Style { code: true, ..Default::default() }, text.clone())])?;
                l.y += 8.0;
            }
            Block::Table(rows) => l.table(rows)?,
            Block::Rule => {
                l.room(16.0);
                let y = l.y + 6.0;
                l.pages.last_mut().expect("never empty").push(Draw::Line { x: MARGIN, y, to: PAGE.0 - MARGIN });
                l.y += 16.0;
            }
        }
    }
    let count = l.pages.len();
    if count > 1 {
        for i in 0..count {
            let text = format!("{} / {count}", i + 1);
            let x = (PAGE.0 - l.width(0, 9.0, &text)) / 2.0;
            l.pages[i].push(Draw::Text { x, y: PAGE.1 - 30.0, font: 0, size: 9.0, text });
        }
    }
    let fonts: Vec<Font> = FONTS.iter().map(|f| Font::new(f.to_vec().into(), 0)).collect::<Option<_>>().context("a font is damaged")?;
    let mut doc = krilla::Document::new();
    for draws in l.pages {
        let mut page = doc.start_page_with(PageSettings::from_wh(PAGE.0, PAGE.1).expect("a real size"));
        let mut s = page.surface();
        for d in draws {
            match d {
                Draw::Text { x, y, font, size, text } => {
                    s.set_stroke(None);
                    s.draw_text(Point::from_xy(x, y), fonts[font].clone(), size, &text, false, TextDirection::Auto);
                }
                Draw::Line { x, y, to } => {
                    let mut p = PathBuilder::new();
                    p.move_to(x, y);
                    p.line_to(to, y);
                    if let Some(p) = p.finish() {
                        let fill = s.get_fill().cloned();
                        s.set_fill(None);
                        s.set_stroke(Some(Stroke { width: 0.5, ..Default::default() }));
                        s.draw_path(&p);
                        s.set_stroke(None);
                        s.set_fill(fill);
                    }
                }
            }
        }
        s.finish();
        page.finish();
    }
    doc.finish().map_err(|e| anyhow::anyhow!("could not make the PDF: {e:?}"))
}

/* Word and Excel: a zip with a few XML files in it */

fn xml(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\t' | '\n' => out.push(c),
            '\u{fffe}' | '\u{ffff}' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

const HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const TYPES: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const FORMAT: &str = "application/vnd.openxmlformats-officedocument";

fn zipped(files: &[(&str, String)]) -> Result<Vec<u8>> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, text) in files {
        z.start_file(*name, zip::write::SimpleFileOptions::default())?;
        z.write_all(HEAD.as_bytes())?;
        z.write_all(text.as_bytes())?;
    }
    Ok(z.finish()?.into_inner())
}

fn package(main: &str, kind: &str, others: &[(&str, &str)]) -> [(&'static str, String); 2] {
    let more: String = others.iter().map(|(n, k)| format!(r#"<Override PartName="/{n}" ContentType="{FORMAT}.{k}+xml"/>"#)).collect();
    [
        ("[Content_Types].xml", format!(
            r#"<Types xmlns="{TYPES}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/{main}" ContentType="{FORMAT}.{kind}+xml"/>{more}</Types>"#
        )),
        ("_rels/.rels", format!(r#"<Relationships xmlns="{RELS}"><Relationship Id="rId1" Type="{OFFICE}/officeDocument" Target="{main}"/></Relationships>"#)),
    ]
}

fn word_runs(runs: &Runs, bold: bool) -> String {
    let mut out = String::new();
    for (s, text) in runs {
        let mut look = String::new();
        if s.code {
            look += r#"<w:rFonts w:ascii="Consolas" w:hAnsi="Consolas" w:cs="Consolas"/>"#;
        }
        if s.bold || bold {
            look += "<w:b/><w:bCs/>";
        }
        if s.italic {
            look += "<w:i/><w:iCs/>";
        }
        if right_to_left(text) {
            look += "<w:rtl/>";
        }
        let lines: Vec<String> = text.split('\n').map(|l| format!(r#"<w:t xml:space="preserve">{}</w:t>"#, xml(l))).collect();
        out += &format!("<w:r><w:rPr>{look}</w:rPr>{}</w:r>", lines.join("<w:br/>"));
    }
    out
}

/// Hebrew, Arabic, Urdu and others like them.
fn right_to_left(text: &str) -> bool {
    text.chars().any(|c| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}'))
}

fn docx(blocks: &[Block]) -> Result<Vec<u8>> {
    let para = |look: &str, runs: &Runs, before: &str| {
        let bidi = if runs.iter().any(|r| right_to_left(&r.1)) { "<w:bidi/>" } else { "" };
        // Word wants these in one order: style, tabs, bidi, indent.
        let (first, last) = look.split_once('|').unwrap_or((look, ""));
        format!("<w:p><w:pPr>{first}{bidi}{last}</w:pPr>{before}{}</w:p>", word_runs(runs, false))
    };
    let mut body = String::new();
    for b in blocks {
        body += &match b {
            Block::Heading(n, runs) => para(&format!(r#"<w:pStyle w:val="Heading{n}"/>"#), runs, ""),
            Block::Text(depth, runs) => para(&format!(r#"|<w:ind w:left="{}"/>"#, depth * 360), runs, ""),
            Block::Item(depth, marker, runs) => {
                let left = depth.max(&1) * 360;
                let look = format!(r#"<w:tabs><w:tab w:val="left" w:pos="{left}"/></w:tabs>|<w:spacing w:after="60"/><w:ind w:left="{left}" w:hanging="360"/>"#);
                para(&look, runs, &format!("<w:r><w:t>{}</w:t><w:tab/></w:r>", xml(marker)))
            }
            Block::Code(text) => para(r#"|<w:ind w:left="360"/>"#, &vec![(Style { code: true, ..Default::default() }, text.clone())], ""),
            Block::Rule => para(r#"<w:pBdr><w:bottom w:val="single" w:sz="4" w:space="1" w:color="auto"/></w:pBdr>"#, &Vec::new(), ""),
            Block::Table(rows) => word_table(rows),
        };
    }
    let main = "word/document.xml";
    let ns = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let heading = |n: u8, size: u8| {
        format!(
            r#"<w:style w:type="paragraph" w:styleId="Heading{n}"><w:name w:val="heading {n}"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="240" w:after="80"/><w:outlineLvl w:val="{}"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val="{size}"/><w:szCs w:val="{size}"/></w:rPr></w:style>"#,
            n - 1
        )
    };
    let styles = format!(
        r#"<w:styles xmlns:w="{ns}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:cs="Arial"/><w:sz w:val="22"/><w:szCs w:val="22"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="140" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>{}{}{}</w:styles>"#,
        heading(1, 40), heading(2, 30), heading(3, 25)
    );
    let mut files = package(main, "wordprocessingml.document.main", &[("word/styles.xml", "wordprocessingml.styles")]).to_vec();
    files.push((main, format!(r#"<w:document xmlns:w="{ns}"><w:body>{body}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1200" w:right="1200" w:bottom="1200" w:left="1200" w:header="600" w:footer="600" w:gutter="0"/></w:sectPr></w:body></w:document>"#)));
    files.push(("word/styles.xml", styles));
    files.push(("word/_rels/document.xml.rels", format!(r#"<Relationships xmlns="{RELS}"><Relationship Id="rId1" Type="{OFFICE}/styles" Target="styles.xml"/></Relationships>"#)));
    zipped(&files)
}

fn word_table(rows: &[Vec<Runs>]) -> String {
    let n = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let side = |s: &str| format!(r#"<w:{s} w:val="single" w:sz="4" w:space="0" w:color="A6A6A6"/>"#);
    let sides: String = ["top", "left", "bottom", "right", "insideH", "insideV"].map(side).concat();
    let mut out = format!(r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/><w:tblBorders>{sides}</w:tblBorders></w:tblPr><w:tblGrid>{}</w:tblGrid>"#, format!(r#"<w:gridCol w:w="{}"/>"#, 9500 / n).repeat(n));
    for (r, row) in rows.iter().enumerate() {
        out += "<w:tr>";
        for i in 0..n {
            let text = row.get(i).map_or(String::new(), |c| word_runs(c, r == 0));
            out += &format!(r#"<w:tc><w:tcPr><w:tcW w:w="{}" w:type="dxa"/></w:tcPr><w:p><w:pPr><w:spacing w:after="40"/></w:pPr>{text}</w:p></w:tc>"#, 9500 / n);
        }
        out += "</w:tr>";
    }
    out + "</w:tbl><w:p/>"
}

/// Rows from text with commas, or from a Markdown table.
fn rows(text: &str) -> Result<Vec<Vec<String>>> {
    if text.lines().any(|l| l.trim_start().starts_with('|')) {
        let table = blocks(text).into_iter().find_map(|b| if let Block::Table(t) = b { Some(t) } else { None });
        if let Some(t) = table {
            return Ok(t.into_iter().map(|r| r.into_iter().map(|c| c.into_iter().map(|p| p.1).collect()).collect()).collect());
        }
    }
    let mut reader = csv::ReaderBuilder::new().has_headers(false).flexible(true).trim(csv::Trim::All).from_reader(text.trim().as_bytes());
    let all: Result<Vec<Vec<String>>, _> = reader.records().map(|r| r.map(|r| r.iter().map(str::to_owned).collect())).collect();
    all.context("this is not a table. Write one row on each line, with commas between the cells")
}

/// Numbers become numbers, but "007" and long card numbers stay as they are.
fn number(cell: &str) -> bool {
    let digits = cell.strip_prefix('-').unwrap_or(cell);
    let whole = digits.split('.').next().unwrap_or("");
    digits.len() <= 15
        && digits.starts_with(|c: char| c.is_ascii_digit())
        && digits.ends_with(|c: char| c.is_ascii_digit())
        && digits.chars().all(|c| c.is_ascii_digit() || c == '.')
        && digits.matches('.').count() <= 1
        && (whole == "0" || !whole.starts_with('0'))
}

fn column(mut i: usize) -> String {
    let mut out = String::new();
    loop {
        out.insert(0, (b'A' + (i % 26) as u8) as char);
        if i < 26 {
            return out;
        }
        i = i / 26 - 1;
    }
}

fn xlsx(text: &str) -> Result<Vec<u8>> {
    let rows = rows(text)?;
    if rows.is_empty() {
        bail!("the table is empty. Write one row on each line, with commas between the cells");
    }
    let n = rows.iter().map(Vec::len).max().unwrap_or(1);
    let wide = |i: usize| rows.iter().filter_map(|r| r.get(i)).map(|c| c.chars().count()).max().unwrap_or(0).clamp(8, 60) + 2;
    let cols: String = (0..n).map(|i| format!(r#"<col min="{0}" max="{0}" width="{1}" customWidth="1"/>"#, i + 1, wide(i))).collect();
    let mut data = String::new();
    for (r, row) in rows.iter().enumerate() {
        data += &format!(r#"<row r="{}">"#, r + 1);
        for (c, cell) in row.iter().enumerate().filter(|c| !c.1.is_empty()) {
            let at = format!(r#"r="{}{}" s="{}""#, column(c), r + 1, u8::from(r == 0));
            data += &if number(cell) {
                format!("<c {at}><v>{cell}</v></c>")
            } else {
                format!(r#"<c {at} t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#, xml(cell))
            };
        }
        data += "</row>";
    }
    let ns = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let main = "xl/workbook.xml";
    let parts = [("xl/worksheets/sheet1.xml", "spreadsheetml.worksheet"), ("xl/styles.xml", "spreadsheetml.styles")];
    let mut files = package(main, "spreadsheetml.sheet.main", &parts).to_vec();
    files.push((main, format!(r#"<workbook xmlns="{ns}" xmlns:r="{OFFICE}"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>"#)));
    files.push(("xl/_rels/workbook.xml.rels", format!(r#"<Relationships xmlns="{RELS}"><Relationship Id="rId1" Type="{OFFICE}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{OFFICE}/styles" Target="styles.xml"/></Relationships>"#)));
    files.push((parts[0].0, format!(r#"<worksheet xmlns="{ns}"><cols>{cols}</cols><sheetData>{data}</sheetData></worksheet>"#)));
    files.push((parts[1].0, format!(r#"<styleSheet xmlns="{ns}"><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/></cellXfs></styleSheet>"#)));
    zipped(&files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documents;

    const TEXT: &str = "# Setup of a device\n\nRead **all** of it, `code` too. See [help](https://a.example/x).\n\n## Steps\n1. Turn it on\n2. Scan the *code*\n   - with the camera\n\n> Mind the gap\n\n| Step | Minutes |\n|---|---|\n| Scan & go | 5 |\n| Wait <long> | 12 |\n\n```\nlet a = 1;\n  b\n```\n---\nÄpfel → Привет ✅";

    fn made(name: &str, text: &str) -> (tempfile::TempDir, String) {
        let t = tempfile::tempdir().unwrap();
        let path = t.path().join(name);
        std::fs::write(&path, bytes(&path, text).unwrap()).unwrap();
        if let Ok(dir) = std::env::var("KEEP_MADE") {
            std::fs::copy(&path, Path::new(&dir).join(name)).unwrap();
        }
        let read = documents::text(&path).unwrap();
        (t, read)
    }

    #[test]
    fn what_is_written_can_be_read_again() {
        for name in ["a.pdf", "a.docx"] {
            let (_t, read) = made(name, TEXT);
            for part in ["Setup of a device", "https://a.example/x", "Turn it on", "with the camera", "Scan & go", "Wait <long>", "12", "let a = 1;", "Äpfel", "Привет"] {
                assert!(read.contains(part), "{name} lacks {part}: {read}");
            }
        }
    }

    #[test]
    fn long_texts_get_pages_and_lose_nothing() {
        let long: String = (0..300).map(|i| format!("Line number{i} {}\n\n", "word ".repeat(i % 40))).collect();
        let table: String = (0..120).map(|i| format!("| cell{i} | {} |\n", "x".repeat(i))).collect();
        let (_t, read) = made("long.pdf", &format!("{long}\n| a | b |\n|---|---|\n{table}"));
        assert!((0..300).all(|i| read.contains(&format!("number{i}"))) && (0..120).all(|i| read.contains(&format!("cell{i}"))));
        assert!(read.contains("2 / "));
    }

    #[test]
    fn short_lines_stay_and_cut_ones_join() {
        let text = |t: &str| match &blocks(t)[..] {
            [Block::Text(_, runs)] => runs.iter().map(|r| r.1.as_str()).collect::<String>(),
            b => panic!("{b:?}"),
        };
        assert_eq!(text("Monday: 9 to 5\nTuesday: **9** to 4\nSunday: closed"), "Monday: 9 to 5\nTuesday: 9 to 4\nSunday: closed");
        assert_eq!(text("This is a long sentence that was cut to fit in some window,\nand it goes on."), "This is a long sentence that was cut to fit in some window, and it goes on.");
    }

    #[test]
    fn letters_without_a_font_are_not_lost() {
        let e = bytes(Path::new("a.pdf"), "سلام").unwrap_err().to_string();
        assert!(e.contains(".docx"), "{e}");
        assert!(made("urdu.docx", "سلام دنیا").1.contains("سلام دنیا"));
        assert_eq!(blocks("```markdown\n# A\n```"), [Block::Heading(1, vec![(Style::default(), "A".into())])]);
    }

    #[test]
    fn a_table_becomes_a_sheet() {
        for text in ["Name,Price,Code\n\"Desk, oak\",340.50,007\nLamp,45,=1+1", "| Name | Price | Code |\n|---|---|---|\n| Desk, oak | 340.50 | 007 |\n| Lamp | 45 | =1+1 |"] {
            let (_t, read) = made("a.xlsx", text);
            for part in ["Desk, oak", "340.5", "007", "45", "=1+1"] {
                assert!(read.contains(part), "{part}: {read}");
            }
        }
        assert!(number("-3.5") && number("0.5") && !number("007") && !number("1.2.3") && !number("5.") && !number("-"));
        assert_eq!([column(0), column(25), column(26), column(701), column(702)], ["A", "Z", "AA", "ZZ", "AAA"]);
        assert!(bytes(Path::new("a.xlsx"), " ").is_err());
    }
}
