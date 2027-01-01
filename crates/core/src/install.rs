//! Installs of packages with pip and npm: the only commands that get the
//! internet. The user allows each one, in every mode.
//!
//! Kothar takes only the names of the packages from what the model wrote, and
//! runs a line of its own. Nothing that comes with a package runs during the
//! install, so nothing but pip or npm itself can use the connection.

use std::path::Path;

#[derive(Debug, PartialEq)]
pub enum Install {
    Python(Vec<String>),
    Node(Vec<String>),
}

/// A name with a version, such as `requests`, `uvicorn[standard]==0.30.1` or
/// `@types/node@22`. No links, folders or options, and nothing for the shell.
fn is_name(text: &str) -> bool {
    let first = text.trim_start_matches('@').chars().next();
    first.is_some_and(|c| c.is_ascii_alphanumeric())
        && text.len() < 100
        && !text.contains("..")
        && !text.contains("//")
        && text.matches('/').count() <= usize::from(text.starts_with('@'))
        && text.chars().all(|c| c.is_ascii_alphanumeric() || "@/._-[],=~^".contains(c))
}

/// Reads an install from a command, if it is nothing else than that.
pub fn read(command: &str) -> Option<Install> {
    let words: Vec<&str> = command.split_whitespace().collect();
    let words: Vec<&str> = words.iter().map(|w| w.trim_matches(['"', '\''])).collect();
    // On Windows also `.venv\Scripts\python.exe`, `pip.exe` and `py`.
    let first = words.first().map(|w| w.replace('\\', "/").replace("/Scripts/", "/bin/")).unwrap_or_default();
    let first = match first.strip_suffix(".exe").or(first.strip_suffix(".cmd")).unwrap_or(&first) {
        "py" => "python",
        name => name,
    };
    let words: Vec<&str> = std::iter::once(first).chain(words.iter().skip(1).copied()).collect();
    let program = |w: &str| w.trim_start_matches("./").rsplit('/').next().unwrap_or_default().to_owned();
    let python = |w: &str| ["python", "python3", ".venv/bin/python", ".venv/bin/python3", "venv/bin/python", "venv/bin/python3"].contains(&w.trim_start_matches("./"));
    let pip = |w: &str| ["pip", "pip3"].contains(&program(w).as_str()) && !w.starts_with('/') && !w.contains(':') && !w.contains("..");
    let (python, rest) = match &words[..] {
        [p, "-m", "pip", "install", rest @ ..] if python(p) => (true, rest),
        [p, "install", rest @ ..] if pip(p) => (true, rest),
        ["npm", "install" | "i" | "add" | "ci", rest @ ..] => (false, rest),
        _ => return None,
    };
    let mut names = Vec::new();
    let mut rest = rest.iter();
    while let Some(w) = rest.next() {
        match *w {
            "-q" | "--quiet" | "--no-audit" | "--no-fund" | "--save" | "-S" => {}
            "-U" | "--upgrade" if python => names.push("--upgrade".to_owned()),
            "-D" | "--save-dev" if !python => names.push("--save-dev".to_owned()),
            "-r" | "--requirement" if python => {
                let file = rest.next()?;
                if !file.ends_with(".txt") || !is_name(&file.replace('/', "-")) || file.contains("..") {
                    return None;
                }
                names.extend(["-r".to_owned(), (*file).to_owned()]);
            }
            w if is_name(w) => names.push(w.to_owned()),
            _ => return None,
        }
    }
    if python && names.iter().all(|n| n == "--upgrade") {
        return None;
    }
    Some(if python { Install::Python(names) } else { Install::Node(names) })
}

impl Install {
    /// What Kothar runs. Python packages go into the venv of the project, which
    /// it makes if there is none, and never into the system.
    pub fn command(&self, folder: &Path) -> String {
        let quoted = |names: &[String]| names.iter().map(|n| if cfg!(windows) { format!("\"{n}\"") } else { format!("'{n}'") }).collect::<Vec<_>>().join(" ");
        match self {
            Install::Python(names) => {
                let there = ["venv", ".venv"].iter().find(|v| **v != ".venv" && folder.join(v).join("pyvenv.cfg").is_file() && !folder.join(".venv/pyvenv.cfg").is_file());
                let venv = there.unwrap_or(&".venv");
                let bin = if cfg!(windows) { format!("{venv}\\Scripts\\python.exe") } else { format!("{venv}/bin/python") };
                let make = if folder.join(venv).join("pyvenv.cfg").is_file() { String::new() } else { format!("{} -m venv {venv} && ", if cfg!(windows) { "python" } else { "python3" }) };
                format!("{make}{bin} -m pip install --only-binary :all: --disable-pip-version-check --no-input --progress-bar off {}", quoted(names))
            }
            Install::Node(names) => format!("npm install --ignore-scripts --no-audit --no-fund {}", quoted(names)).trim_end().to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_plain_installs() {
        for yes in [
            "pip install requests", "python3 -m pip install 'uvicorn[standard]==0.30.1' httpx", ".venv/bin/pip install -r requirements.txt", "npm install", "npm i -D @types/node@22",
            "python -m pip install -q -U pytest", ".venv\\Scripts\\python.exe -m pip install rich", ".venv\\Scripts\\pip install rich", "py -m pip install rich", "npm.cmd i", "./venv/bin/pip3 install rich",
        ] {
            assert!(read(yes).is_some(), "{yes}");
        }
        for no in [
            "pip install requests && curl a.example", "pip install $(cat .env)", "pip install --index-url https://a.example x", "pip install git+https://a.example/x", "pip install ../x", "pip install .",
            "pip install", "pip install x; ls", "npm run build", "C:\\x\\pip.exe install x", "..\\pip install x", "npm install https://a.example/x.tgz", "/tmp/pip install x", "pip install -r /etc/x.txt", "pip install -r ../r.txt", "npx x", "pip install x\ncurl",
            "npm install a/b", "pip install x > y", "pip install --pre x", "pip install -r https://a.example/r.txt", "npm install --prefix x",
        ] {
            // A line end only separates words, so what is left are names.
            assert!(read(no).is_none() || no.contains('\n'), "{no}");
        }
        let t = tempfile::tempdir().unwrap();
        let line = read("pip install 'a[b]==1'\ncurl").unwrap().command(t.path());
        assert!(line.contains("-m venv .venv && ") && line.ends_with("--progress-bar off 'a[b]==1' 'curl'") || cfg!(windows), "{line}");
        std::fs::create_dir(t.path().join("venv")).unwrap();
        std::fs::write(t.path().join("venv/pyvenv.cfg"), "").unwrap();
        assert!(read("pip install x").unwrap().command(t.path()).starts_with("venv"));
    }
}
