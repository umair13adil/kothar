//! Models that are already on this computer: Kothar's own downloads, files the
//! user added, and what LM Studio, Ollama, Jan and Hugging Face tools keep.
//!
//! Only these known folders are searched, never the user's documents.

use crate::catalog;
use std::collections::HashSet;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, serde::Serialize)]
pub struct Local {
    /// Also the name the model server knows it by.
    pub id: String,
    pub name: String,
    #[serde(skip)]
    pub path: PathBuf,
    pub bytes: u64,
    pub ram_gb: f64,
    pub tools: bool,
    /// Where it was found, such as "LM Studio".
    pub from: &'static str,
}

/// Looks in all known places. `own` is Kothar's folder, `added` the files the
/// user pointed to.
pub fn scan(own: &Path, added: &[PathBuf]) -> Vec<Local> {
    let mut found = Vec::new();
    walk(own, "Kothar", 2, &mut found);
    found.extend(added.iter().map(|p| (p.clone(), None, "Your file")));
    if let Some(home) = home() {
        let cache = std::env::var_os("HF_HUB_CACHE")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HF_HOME").map(|h| PathBuf::from(h).join("hub")))
            .unwrap_or_else(|| home.join(".cache/huggingface/hub"));
        walk(&cache, "Hugging Face", 6, &mut found);
        walk(&home.join(".lmstudio/models"), "LM Studio", 4, &mut found);
        walk(&home.join(".cache/lm-studio/models"), "LM Studio", 4, &mut found);
        for data in ["Library/Application Support/Jan/data", "AppData/Roaming/Jan/data", ".local/share/Jan/data"] {
            walk(&home.join(data).join("llamacpp/models"), "Jan", 5, &mut found);
        }
        let ollama = std::env::var_os("OLLAMA_MODELS").map(PathBuf::from).unwrap_or_else(|| home.join(".ollama/models"));
        ollama_models(&ollama, &mut found);
    }
    let mut seen_files = HashSet::new();
    let mut seen_ids = HashSet::new();
    let mut out = Vec::new();
    for (path, name, from) in found {
        // The same file can be reached in more than one way.
        let Ok(real) = std::fs::canonicalize(&path) else { continue };
        if !seen_files.insert(real) {
            continue;
        }
        let Some(mut m) = describe(&path, name, from) else { continue };
        if catalog::find(&m.id).is_some() && seen_ids.contains(&m.id) {
            continue; // A second copy of the same download.
        }
        let base = m.id.clone();
        let mut n = 2;
        while !seen_ids.insert(m.id.clone()) {
            m.id = format!("{base}-{n}");
            n += 1;
        }
        out.push(m);
    }
    out
}

/// The one to start with when the user has not chosen: one that can work on
/// files and fits, and of those the largest.
pub fn preselect(models: &[Local], memory_gb: f64) -> Option<&Local> {
    let budget = catalog::budget_gb(memory_gb);
    models
        .iter()
        .filter(|m| m.ram_gb <= budget)
        .max_by_key(|m| (m.tools, m.bytes))
}

fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

type Found = (PathBuf, Option<String>, &'static str);

fn walk(dir: &Path, from: &'static str, depth: u32, out: &mut Vec<Found>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        let is_model = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gguf"));
        if is_model && p.is_file() {
            out.push((p, None, from));
        } else if depth > 0 && p.is_dir() && !p.is_symlink() {
            walk(&p, from, depth - 1, out);
        }
    }
}

/// Ollama names its files by hash. A small JSON file per model says which.
fn ollama_models(root: &Path, out: &mut Vec<Found>) {
    fn manifests(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() && depth > 0 {
                manifests(&p, depth - 1, out);
            } else if p.is_file() {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    manifests(&root.join("manifests"), 4, &mut files);
    files.sort();
    for file in files {
        let Some(json) = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        else {
            continue;
        };
        let digest = json["layers"].as_array().into_iter().flatten().find_map(|l| {
            (l["mediaType"] == "application/vnd.ollama.image.model").then(|| l["digest"].as_str()).flatten()
        });
        let hex = |d: &str| d.strip_prefix("sha256:").filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit())).map(str::to_owned);
        let (Some(digest), Some(tag), Some(model)) =
            (digest.and_then(hex), file.file_name(), file.parent().and_then(Path::file_name))
        else {
            continue;
        };
        let name = format!("{} {}", model.to_string_lossy(), tag.to_string_lossy());
        out.push((root.join("blobs").join(format!("sha256-{digest}")), Some(name), "Ollama"));
    }
}

/// `None` if the file is not a chat model Kothar can use.
pub fn describe(path: &Path, name: Option<String>, from: &'static str) -> Option<Local> {
    let file = path.file_name()?.to_str()?.to_owned();
    let lower = file.to_lowercase();
    // The model server's list cannot hold these characters.
    if lower.starts_with("mmproj") || path.to_str()?.contains([';', '#', '\n', '\r']) {
        return None;
    }
    let mut bytes = path.metadata().ok()?.len();
    if let Some((first, parts)) = split(&file) {
        if !first {
            return None; // The first part stands for all of them.
        }
        bytes = parts.iter().map(|p| path.with_file_name(p).metadata().map(|m| m.len())).sum::<Result<u64, _>>().ok()?;
    }
    let known = catalog::MODELS
        .iter()
        .find(|m| m.bytes == bytes && (m.file == file || file.ends_with(m.sha256)));
    if let Some(m) = known {
        return Some(Local {
            id: m.id.into(),
            name: m.name.into(),
            path: path.into(),
            bytes,
            ram_gb: m.ram_gb,
            tools: m.tools,
            from,
        });
    }
    let info = read_header(path).ok().flatten()?;
    let stem = path.file_stem()?.to_str()?;
    let name = name.or(info.name.map(|n| short(&n))).filter(|n| !n.trim().is_empty() && n.len() < 60).unwrap_or_else(|| stem.into());
    let id: String = (if from == "Ollama" { name.as_str() } else { stem })
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || ".-_".contains(c) { c } else { '-' })
        .collect();
    Some(Local {
        id,
        name,
        path: path.into(),
        bytes,
        ram_gb: ((bytes as f64 / 1e9 + 2.0) * 10.0).round() / 10.0,
        tools: info.tools,
        from,
    })
}

/// "Qwen3 4B Instruct Awq" is just "Qwen3 4B": how it was packed says nothing
/// to the user.
fn short(name: &str) -> String {
    let extra = ["instruct", "it", "awq", "gptq", "gguf"];
    let words = name.split_whitespace().filter(|w| !extra.contains(&w.to_lowercase().as_str()));
    words.collect::<Vec<_>>().join(" ")
}

/// For `name-00001-of-00003.gguf`: if it is the first part, and all the parts.
fn split(file: &str) -> Option<(bool, Vec<String>)> {
    let (rest, total) = file.strip_suffix(".gguf")?.rsplit_once("-of-")?;
    let (base, number) = rest.rsplit_once('-')?;
    let total: u32 = total.parse().ok().filter(|n| (1..1000).contains(n))?;
    let number: u32 = number.parse().ok()?;
    Some((number == 1, (1..=total).map(|i| format!("{base}-{i:05}-of-{total:05}.gguf")).collect()))
}

struct Header {
    name: Option<String>,
    tools: bool,
}

/// Reads the facts at the start of a GGUF file. `None` if it is not for chat.
fn read_header(path: &Path) -> std::io::Result<Option<Header>> {
    let mut r = BufReader::with_capacity(1 << 20, File::open(path)?);
    let mut magic = [0u8; 4];
    r.read_exact(&mut magic)?;
    if &magic != b"GGUF" || number(&mut r, 4)? < 2 {
        return Ok(None);
    }
    number(&mut r, 8)?; // How many tensors.
    let count = number(&mut r, 8)?;
    let (mut name, mut template) = (None, None);
    for _ in 0..count.min(10_000) {
        let key = string(&mut r)?;
        let kind = number(&mut r, 4)?;
        // Set for models that turn text into numbers for search.
        if key.ends_with(".pooling_type") {
            return Ok(None);
        }
        match (key.as_str(), kind) {
            ("general.name", 8) => name = Some(string(&mut r)?),
            ("tokenizer.chat_template", 8) => template = Some(string(&mut r)?),
            _ => skip(&mut r, kind)?,
        }
    }
    // A model without a chat template only continues text.
    Ok(template.map(|t| Header { name, tools: t.contains("tools") }))
}

fn number(r: &mut impl Read, bytes: usize) -> std::io::Result<u64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b[..bytes])?;
    Ok(u64::from_le_bytes(b))
}

fn bad(what: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, what)
}

fn string(r: &mut impl Read) -> std::io::Result<String> {
    let len = number(r, 8)?;
    if len > 4_000_000 {
        return Err(bad("text too long"));
    }
    let mut b = vec![0; len as usize];
    r.read_exact(&mut b)?;
    Ok(String::from_utf8_lossy(&b).into_owned())
}

fn skip(r: &mut (impl Read + Seek), kind: u64) -> std::io::Result<()> {
    let size = |kind| match kind {
        0 | 1 | 7 => Ok(1),
        2 | 3 => Ok(2),
        4..=6 => Ok(4),
        10..=12 => Ok(8),
        _ => Err(bad("unknown type")),
    };
    match kind {
        8 => {
            let len = number(r, 8)?;
            jump(r, len)
        }
        9 => {
            let (inner, count) = (number(r, 4)?, number(r, 8)?);
            if inner == 8 {
                for _ in 0..count {
                    let len = number(r, 8)?;
                    jump(r, len)?;
                }
                Ok(())
            } else {
                jump(r, size(inner)? * count)
            }
        }
        k => jump(r, size(k)?),
    }
}

fn jump(r: &mut (impl Read + Seek), by: u64) -> std::io::Result<()> {
    if by < 4096 {
        // Reading keeps the buffer. A seek would throw it away each time.
        return std::io::copy(&mut r.take(by), &mut std::io::sink()).map(drop);
    }
    r.seek(SeekFrom::Current(i64::try_from(by).map_err(|_| bad("too long"))?)).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gguf(facts: &[(&str, &str)]) -> Vec<u8> {
        let text = |s: &str| [&(s.len() as u64).to_le_bytes()[..], s.as_bytes()].concat();
        let mut b = [&b"GGUF"[..], &3u32.to_le_bytes(), &0u64.to_le_bytes(), &(facts.len() as u64 + 1).to_le_bytes()].concat();
        // A list of words first, as in real files.
        b.extend([text("tokenizer.ggml.tokens"), 9u32.to_le_bytes().into(), 8u32.to_le_bytes().into(), 2u64.to_le_bytes().into(), text("a"), text("b")].concat());
        for (k, v) in facts {
            b.extend([text(k), 8u32.to_le_bytes().into(), text(v)].concat());
        }
        b
    }

    #[test]
    fn finds_chat_models_only() {
        let t = tempfile::tempdir().unwrap();
        let put = |name: &str, b: Vec<u8>| std::fs::write(t.path().join(name), b).unwrap();
        put("agent.gguf", gguf(&[("general.name", "Agent 4B Instruct Awq"), ("tokenizer.chat_template", "{% if tools %}")]));
        put("chatty.gguf", gguf(&[("tokenizer.chat_template", "{{ messages }}")]));
        put("story.gguf", gguf(&[("general.name", "Story")]));
        put("mmproj-agent.gguf", gguf(&[("tokenizer.chat_template", "x")]));
        put("broken.gguf", b"GGUF\x03".to_vec());
        put("big-00001-of-00002.gguf", gguf(&[("tokenizer.chat_template", "tools")]));
        put("notes.txt", b"hello".to_vec());
        let mut found = Vec::new();
        walk(t.path(), "Kothar", 1, &mut found);
        let got: Vec<_> = found.into_iter().filter_map(|(p, n, f)| describe(&p, n, f)).map(|m| (m.id, m.name, m.tools)).collect();
        // The split model has a part missing.
        assert_eq!(got, [("agent".into(), "Agent 4B".into(), true), ("chatty".into(), "chatty".into(), false)]);
    }

    #[test]
    fn finds_ollama_models() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("manifests/registry.ollama.ai/library/qwen3");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(t.path().join("blobs")).unwrap();
        std::fs::write(dir.join("4b"), r#"{"layers":[{"mediaType":"application/vnd.ollama.image.model","digest":"sha256:ab12"}]}"#).unwrap();
        std::fs::write(dir.join("bad"), r#"{"layers":[{"mediaType":"application/vnd.ollama.image.model","digest":"sha256:../../x"}]}"#).unwrap();
        std::fs::write(t.path().join("blobs/sha256-ab12"), gguf(&[("tokenizer.chat_template", "tools")])).unwrap();
        let mut found = Vec::new();
        ollama_models(t.path(), &mut found);
        assert_eq!(found.len(), 1);
        let m = describe(&found[0].0, found[0].1.clone(), found[0].2).unwrap();
        assert_eq!((m.id.as_str(), m.name.as_str()), ("qwen3-4b", "qwen3 4b"));
    }

    #[test]
    fn preselects_the_largest_that_fits_and_has_tools() {
        let m = |id: &str, gb: u64, tools| Local {
            id: id.into(), name: id.into(), path: PathBuf::new(), bytes: gb * 1_000_000_000, ram_gb: gb as f64 + 2.0, tools, from: "Kothar",
        };
        let all = [m("small", 3, true), m("chat", 8, false), m("good", 7, true), m("huge", 40, true)];
        assert_eq!(preselect(&all, 24.0).unwrap().id, "good");
        assert!(preselect(&all, 4.0).is_none());
    }
}
