//! The kinds of file that people have, and what Kothar can do with each. The
//! page shows this list, and for the rest the user can ask for support.
//!
//! Anything that is plain text opens, whatever its ending. So this only names
//! the text formats that people ask about, and the ones that are not text.

use crate::documents;
use std::io::Read;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Can {
    /// Opens it, and can make and change it.
    Write,
    /// Opens it, and can make a new one from text.
    Make,
    Read,
    No,
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Format {
    pub group: &'static str,
    pub name: &'static str,
    /// With spaces between them.
    pub endings: &'static str,
    pub can: Can,
    /// What Kothar would have to get for it.
    pub needs: &'static str,
}

const fn f(group: &'static str, name: &'static str, endings: &'static str, can: Can, needs: &'static str) -> Format {
    Format { group, name, endings, can, needs }
}

use Can::{Make, No, Read as Reads, Write};

const SEES: &str = "a model that can see pictures";
const HEARS: &str = "a model that turns speech into text";
const DRAWS: &str = "a reader for drawings";
const UNPACKS: &str = "an unpacker for this format";
const WORDS: &str = "a reader for this format";
const BASE: &str = "a database reader";
const NOTHING: &str = "nothing, because it holds a program and no text to read";

pub const FORMATS: &[Format] = &[
    f("Text and code", "Text and notes", "txt md markdown rst adoc org tex log out", Write, ""),
    f("Text and code", "Web pages", "html htm xhtml css scss less", Write, ""),
    f("Text and code", "Program code", "py js mjs ts tsx jsx java kt swift c h cpp hpp cc m mm cs go rs rb php dart scala lua pl r jl sql sh bash zsh ps1 bat vue svelte asm f90 hs ex erl clj groovy", Write, ""),
    f("Text and code", "Settings and data as text", "json jsonl ndjson yaml yml toml xml ini cfg conf env properties plist graphql proto lock", Write, ""),
    f("Text and code", "Notebooks", "ipynb rmd qmd", Write, ""),
    f("Text and code", "Email, calendar and contacts", "eml ics vcf", Write, ""),
    f("Text and code", "Subtitles", "srt vtt ass", Write, ""),
    f("Text and code", "Drawings as text", "svg dot mmd puml drawio", Write, ""),
    f("Documents", "PDF", "pdf", Make, ""),
    f("Documents", "Word", "docx", Make, ""),
    f("Documents", "Word before 2007", "doc wps", No, WORDS),
    f("Documents", "Word templates and macros", "docm dotx dotm", No, WORDS),
    f("Documents", "Rich text", "rtf rtfd", No, WORDS),
    f("Documents", "OpenDocument text", "odt ott fodt", No, WORDS),
    f("Documents", "Apple Pages", "pages", No, WORDS),
    f("Documents", "Books", "epub mobi azw azw3 fb2 lit", No, "a reader for books"),
    f("Documents", "XPS and DjVu", "xps oxps djvu", No, WORDS),
    f("Documents", "PostScript", "ps eps", No, WORDS),
    f("Documents", "Notes apps", "one onepkg enex", No, WORDS),
    f("Documents", "Outlook mail", "msg pst ost mbox emlx", No, "a reader for mail"),
    f("Tables", "Tables as text", "csv tsv", Write, ""),
    f("Tables", "Excel", "xlsx", Make, ""),
    f("Tables", "Older and other spreadsheets", "xls xlsm ods", Reads, ""),
    f("Tables", "Excel, other kinds", "xlsb xltx xlt", No, WORDS),
    f("Tables", "Apple Numbers", "numbers", No, WORDS),
    f("Tables", "Statistics", "sav dta sas7bdat rds rdata", No, BASE),
    f("Tables", "Large data", "parquet feather arrow avro orc h5 hdf5 nc mat npy npz pkl", No, BASE),
    f("Tables", "Databases", "db sqlite sqlite3 db3 mdb accdb dbf frm ibd realm", No, BASE),
    f("Slides", "PowerPoint", "pptx", Reads, ""),
    f("Slides", "Other slides", "ppt pps ppsx pptm potx odp key", No, WORDS),
    f("Packed files", "Zip", "zip", Reads, ""),
    f("Packed files", "Other packed files", "7z rar tar gz tgz bz2 xz zst lz4 cab ar cpio jar war apk aab ipa xpi crx", No, UNPACKS),
    f("Packed files", "Disk images", "iso img dmg vhd vhdx vmdk qcow2", No, UNPACKS),
    f("Pictures", "Photos and pictures", "jpg jpeg png gif webp heic heif bmp tif tiff ico avif jxl tga", No, SEES),
    f("Pictures", "Camera raw files", "raw cr2 cr3 nef arw dng orf rw2 raf", No, SEES),
    f("Pictures", "Photo editors", "psd psb xcf afphoto kra procreate clip", No, SEES),
    f("Design", "Design files", "ai indd idml fig sketch xd afdesign afpub cdr", No, DRAWS),
    f("Design", "Diagrams", "vsd vsdx graffle", No, DRAWS),
    f("Design", "Building and machine drawings", "dwg dxf dgn rvt ifc skp step stp iges igs sldprt sldasm ipt f3d catpart", No, DRAWS),
    f("Design", "3D models", "stl obj fbx gltf glb blend 3ds dae ply usdz 3mf max ma mb c4d", No, DRAWS),
    f("Design", "Fonts", "ttf otf woff woff2 ttc", No, "a font viewer"),
    f("Sound and video", "Sound", "mp3 wav m4a aac flac ogg opus wma aiff amr mid midi", No, HEARS),
    f("Sound and video", "Video", "mp4 mov avi mkv webm wmv flv m4v mpg mpeg 3gp mts", No, "a model that can see and hear video"),
    f("Sound and video", "Editing projects", "prproj aep fcpbundle drp logicx als flp aup3", No, WORDS),
    f("Maps and science", "Maps", "shp shx kmz gpkg mbtiles geotiff las laz", No, "a reader for maps"),
    f("Maps and science", "Maps as text", "kml gpx geojson", Write, ""),
    f("Maps and science", "Medical images", "dcm nii", No, "a viewer for medical images"),
    f("Programs", "Programs", "exe msi app deb rpm appimage dll so dylib bin class pyc wasm o a", No, NOTHING),
    f("Programs", "AI models", "gguf safetensors onnx pt ckpt mlmodel", No, NOTHING),
    f("Programs", "Recordings of a network or crash", "pcap pcapng dmp core etl evtx", No, WORDS),
    f("Programs", "Keys and certificates", "p12 pfx jks keystore kdbx", No, "nothing: Kothar should not open files with secrets"),
];

pub fn known(ending: &str) -> Option<&'static Format> {
    let e = ending.to_lowercase();
    FORMATS.iter().find(|f| f.endings.split(' ').any(|x| x == e))
}

/// A file that does not open here, for the dialog. It has the kind of file and
/// nothing else about it.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Unknown {
    pub ending: String,
    pub name: String,
    pub needs: String,
}

/// An ending can be part of a name, such as in "report.smith". Only what looks
/// like the kind of a file goes on.
pub fn ending(path: &Path) -> String {
    let e = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    if e.len() <= 10 && e.bytes().all(|b| b.is_ascii_alphanumeric()) { e } else { String::new() }
}

pub fn describe(ending: &str) -> Unknown {
    match known(ending).filter(|f| f.can == Can::No) {
        Some(f) => Unknown { ending: ending.into(), name: f.name.into(), needs: f.needs.into() },
        None => Unknown { ending: ending.into(), name: String::new(), needs: "a reader for this format".into() },
    }
}

/// Text, as far as its start tells.
pub fn is_text(path: &Path) -> std::io::Result<bool> {
    let mut start = Vec::new();
    std::fs::File::open(path)?.take(4_096).read_to_end(&mut start)?;
    let text = match std::str::from_utf8(&start) {
        Ok(_) => true,
        Err(e) => e.error_len().is_none(), // Cut in the middle of a letter.
    };
    Ok(text && !start.contains(&0))
}

/// Whether the text of this file can be read.
pub fn opens(path: &Path) -> std::io::Result<bool> {
    let name = path.to_string_lossy();
    Ok(documents::is_document(&name) || is_zip(&name) || !documents::is_closed(&name) && is_text(path)?)
}

pub fn is_zip(name: &str) -> bool {
    name.to_lowercase().ends_with(".zip")
}

/// `None` if Kothar opens it, or if there is no file to look at.
pub fn unknown(path: &Path) -> Option<Unknown> {
    (path.is_file() && !opens(path).ok()?).then(|| describe(&ending(path)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_says_what_the_code_does() {
        let mut seen = std::collections::HashSet::new();
        for f in FORMATS {
            for e in f.endings.split(' ') {
                assert!(seen.insert(e), "{e} is there twice");
                let name = format!("a.{e}");
                let document = documents::is_document(&name) || is_zip(&name);
                assert_eq!(document, matches!(f.can, Can::Read | Can::Make), "{e}");
                assert_eq!(crate::make::is_made(&name), f.can == Can::Make, "{e}");
                assert!(!documents::is_closed(&name) || f.can == Can::No, "{e}");
            }
            assert_eq!(f.can == Can::No, !f.needs.is_empty(), "{}", f.name);
        }
    }

    #[test]
    fn says_what_does_not_open_without_the_name() {
        let t = tempfile::tempdir().unwrap();
        let file = |name: &str, bytes: &[u8]| {
            std::fs::write(t.path().join(name), bytes).unwrap();
            unknown(&t.path().join(name))
        };
        assert_eq!(file("a.weird", b"plain text"), None);
        assert_eq!(file("me.HEIC", b"\0\x01").unwrap().needs, SEES);
        assert_eq!(file("a.xyz", b"\0").unwrap().ending, "xyz");
        assert_eq!(file("report.john-smith", b"\0").unwrap(), describe(""));
        assert_eq!(unknown(t.path()), None);
    }
}
