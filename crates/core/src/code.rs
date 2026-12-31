//! Small checks of code that a model wrote. They find what a small model
//! often forgets and what needs no other program: a file that stops in the
//! middle, an import of a file that is not there, and a new file that nothing
//! uses.

use std::path::{Component, Path, PathBuf};

const SCRIPTS: [&str; 6] = ["js", "ts", "jsx", "tsx", "mjs", "cjs"];
const CODE: [&str; 18] =
    ["js", "ts", "jsx", "tsx", "mjs", "cjs", "py", "rs", "go", "java", "kt", "swift", "c", "cpp", "cs", "php", "dart", "json"];

fn ending(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

/// The last line, if no file of this kind can end with it. A model that
/// forgets to escape a quote sends only the text before it.
pub fn stops_short(path: &Path, text: &str) -> Option<String> {
    if !CODE.contains(&ending(path).as_str()) {
        return None;
    }
    let last = text.trim_end().lines().last()?.trim();
    if ["//", "#", "*", "/*"].iter().any(|c| last.starts_with(c)) {
        return None;
    }
    let open = last.ends_with(['=', '(', '[', '{', ',']) || ["from", "import", "require", "return new"].iter().any(|w| last.split(' ').next_back() == Some(w));
    open.then(|| last.chars().take(80).collect())
}

/// The files that a script imports by a path that starts with a dot.
fn imports(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines().filter(|l| !l.trim_start().starts_with("//") && !l.trim_start().starts_with('*')) {
        for quote in ['"', '\''] {
            let parts: Vec<&str> = line.split(quote).collect();
            for p in parts.windows(2).step_by(2) {
                let before = p[0].trim_end();
                let named = ["from", "import", "require(", "import("].iter().any(|w| before.ends_with(w));
                if named && (p[1].starts_with("./") || p[1].starts_with("../")) {
                    out.push(p[1].split(['?', '#']).next().unwrap_or(p[1]).to_owned());
                }
            }
        }
    }
    out
}

/// The names that a script imports as `import name from "./x"` and then never
/// uses.
fn unused(text: &str) -> Vec<String> {
    let part = |c: char| !c.is_alphanumeric() && c != '_' && c != '$';
    let names = text.lines().filter_map(|l| l.trim().strip_prefix("import ")?.split_once(" from ").map(|x| x.0.trim()));
    names.filter(|n| !n.contains(part) && *n != "React")
        // Its own path often has the same word in it: "./routes/orders.js".
        .filter(|n| text.lines().filter(|l| !l.trim_start().starts_with("import ")).all(|l| l.split(part).all(|w| w != *n)))
        .map(str::to_owned)
        .collect()
}

/// The file that an import in `file` means, if it is there.
fn resolve(file: &Path, import: &str) -> Option<PathBuf> {
    let mut path = file.parent()?.to_owned();
    for c in Path::new(import).components() {
        match c {
            Component::ParentDir => drop(path.pop()),
            Component::Normal(n) => path.push(n),
            _ => {}
        }
    }
    if path.is_file() {
        return Some(path);
    }
    let with = |base: &Path, end: &str| PathBuf::from(format!("{}.{end}", base.display()));
    let ends = SCRIPTS.iter().chain(&["d.ts", "json", "vue", "svelte"]);
    // TypeScript imports ./a.js and means ./a.ts.
    let bare = SCRIPTS.contains(&ending(&path).as_str()).then(|| path.with_extension(""));
    let bases = [Some(path.clone()), Some(path.join("index")), bare];
    bases.iter().flatten().flat_map(|b| ends.clone().map(|e| with(b, e))).find(|p| p.is_file())
}

#[derive(Debug, PartialEq)]
pub struct Gap {
    pub says: String,
    /// The file to look at or change for it.
    pub at: PathBuf,
}

/// What is missing after a turn changed these files, for the model. With each
/// goes its text from before, if there was a file.
pub fn missing(root: &Path, changed: &[(PathBuf, Option<String>)]) -> Vec<Gap> {
    let script = |p: &Path| SCRIPTS.contains(&ending(p).as_str());
    let name = |p: &Path| p.strip_prefix(root).unwrap_or(p).to_string_lossy().replace('\\', "/");
    let mut out = Vec::new();
    for (path, before) in changed.iter().filter(|c| script(&c.0)) {
        let old = before.as_deref().map(imports).unwrap_or_default();
        let text = std::fs::read_to_string(path).unwrap_or_default();
        for i in imports(&text) {
            if !old.contains(&i) && resolve(path, &i).is_none() {
                out.push(Gap { says: format!("{} imports \"{i}\", but there is no such file", name(path)), at: path.clone() });
            }
        }
        let was = before.as_deref().map(unused).unwrap_or_default();
        for n in unused(&text).into_iter().filter(|n| !was.contains(n)) {
            out.push(Gap { says: format!("{} imports {n} but never uses it. Use it below in the same way as the similar one", name(path)), at: path.clone() });
        }
    }
    let new: Vec<_> = changed.iter().filter(|c| c.1.is_none() && script(&c.0) && c.0.is_file()).map(|c| &c.0).collect();
    if new.is_empty() {
        return out;
    }
    // Who imports what. Each file in a big project would take too long.
    let small = |p: &PathBuf| p.metadata().is_ok_and(|m| m.len() < 200_000);
    let files: Vec<PathBuf> = crate::tools::files(root).into_iter().map(|f| root.join(f)).filter(|f| script(f) && small(f)).take(1_000).collect();
    // The file that imports, and the one it imports.
    let used: Vec<(PathBuf, PathBuf)> = files
        .iter()
        .flat_map(|f| imports(&std::fs::read_to_string(f).unwrap_or_default()).into_iter().filter_map(move |i| Some((f.clone(), resolve(f, &i)?))))
        .collect();
    for file in new.iter().filter(|f| !used.iter().any(|u| u.1 == ***f)) {
        // Only where the files beside it are imported. A test or a script is not.
        let beside = used.iter().find(|u| u.1.parent() == file.parent() && u.1 != ***file && u.0.parent() != file.parent());
        if let Some((by, b)) = beside {
            // A new route uses the new service, as the old route uses the old one.
            let twin = new.iter().find(|n| n.parent() == by.parent() && n.file_stem() == file.file_stem());
            let at = twin.map_or(by, |t| *t);
            let says = format!("{} is new, but no file uses it. Import and use it in {}, as {} does with {}", name(file), name(at), name(by), name(b));
            out.push(Gap { says, at: at.clone() });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_file_that_stops_in_the_middle() {
        let short = |n: &str, t: &str| stops_short(Path::new(n), t).is_some();
        assert!(short("a.js", "import { Router } from") && short("a.py", "x = [1,\n") && short("a.json", "{"));
        for (n, t) in [("a.js", "export default a;\n"), ("a.py", "# from\n"), ("a.md", "Sent from"), ("a.rs", "}\n"), ("a.js", "")] {
            assert!(!short(n, t), "{t}");
        }
    }

    #[test]
    fn finds_what_is_not_connected() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let put = |n: &str, t: &str| {
            std::fs::create_dir_all(root.join(n).parent().unwrap()).unwrap();
            std::fs::write(root.join(n), t).unwrap();
            root.join(n)
        };
        let old = "import users from \"./routes/users\";\nimport './gone';\n";
        let app = put("app.js", old);
        put("routes/users.js", "const s = require('../services/users.js');");
        put("services/users.js", "");
        put("services/users.test.js", "");
        let orders = put("routes/orders.js", "import { list } from \"../services/orders.js\";");
        let changed = vec![(orders, None), (app, Some(old.to_owned()))];
        let found = missing(&root, &changed);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[0].says.contains("routes/orders.js imports \"../services/orders.js\"") && found[1].says.contains("in app.js, as app.js does with routes/users.js"));
        put("services/orders.ts", "");
        put("app.js", "import users from \"./routes/users\";\nimport o from \"./routes/orders\";\n");
        assert!(missing(&root, &changed)[0].says.contains("imports o but never uses it"));
        put("app.js", "import users from \"./routes/users\";\nimport o from \"./routes/orders\";\napp.use(\"/o\", o);\n");
        assert!(missing(&root, &changed).is_empty());
        // Nothing imports the script beside it, so this is no fault.
        let tool = put("tools/one.js", "");
        put("tools/two.js", "");
        assert!(missing(&root, &[(tool, None)]).is_empty());
    }
}
