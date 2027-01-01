//! Runs one command inside the system's own sandbox: Seatbelt on a Mac,
//! ProcessContainer on Windows (Bubblewrap on Linux, for development).
//!
//! The command can read and write the thread's folder and a private temporary
//! folder, and read the system's programs. Nothing else, and no network, except
//! for an install of packages.

use anyhow::{bail, Result};
use mxc_sdk::v1::configs::SeatbeltConfig;
use mxc_sdk::v1::{
    Containment,
    self, ContainerRequest, FilesystemPolicy, NetworkAction, NetworkEgressPolicy,
    NetworkIngressPolicy, NetworkPolicy, UiPolicy, WaitResult,
};
use std::path::{Path, PathBuf};

pub struct Output {
    pub code: Option<i32>,
    pub text: String,
}

/// Runs a harmless command to see if the sandbox works on this computer.
pub fn check() -> Result<()> {
    let dir = scratch()?;
    let out = run(&dir.0, "echo kothar", 20)?;
    if out.code == Some(0) && out.text.contains("kothar") {
        Ok(())
    } else {
        bail!("the sandbox test command failed ({:?}): {}", out.code, out.text.trim())
    }
}

pub fn run(folder: &Path, command: &str, timeout_secs: u32) -> Result<Output> {
    start(folder, command, timeout_secs, false)
}

/// The same with the internet, but still without this computer's own servers.
/// Only for lines that Kothar wrote itself, in `install.rs`.
pub fn install(folder: &Path, what: &crate::install::Install, timeout_secs: u32) -> Result<Output> {
    start(folder, &what.command(folder), timeout_secs, true)
}

fn start(folder: &Path, command: &str, timeout_secs: u32, internet: bool) -> Result<Output> {
    let tmp = scratch()?;
    let tmp_text = tmp.0.to_string_lossy().into_owned();
    let folder = folder.to_string_lossy().into_owned();
    let tools = Programs::find(Path::new(&folder), &tmp.0);
    let mut env = environment(&tmp_text, &tools);
    if internet {
        // In some offices nothing gets out without these.
        env.extend(way_out());
    }

    let mut readonly = v1::policy::filesystem::available_tools_policy(Some(&env), Default::default()).readonly_paths;
    for extra in SYSTEM_PATHS {
        if Path::new(extra).exists() {
            readonly.push((*extra).to_owned());
        }
    }
    readonly.extend(tools.read.iter().map(|p| p.to_string_lossy().into_owned()));
    // The programs of a venv are in the folder, and read-only would win there.
    readonly.retain(|p| !Path::new(p).starts_with(&folder) && !Path::new(p).starts_with(&tmp.0));

    let containment = if internet && cfg!(target_os = "macos") {
        // pip has macOS check the website's certificate, and that is this
        // service. The keychain stays closed.
        let mut seatbelt = SeatbeltConfig::default();
        seatbelt.extra_mach_lookups = vec!["com.apple.trustd.agent".into()];
        Containment::Seatbelt(seatbelt)
    } else {
        Containment::default()
    };
    let request = ContainerRequest {
        containment,
        filesystem: Some(FilesystemPolicy {
            readwrite_paths: vec![folder.clone(), tmp_text],
            readonly_paths: readonly,
            ..Default::default()
        }),
        network: Some(network(internet)),
        // Off by default, and then most Windows programs cannot even start.
        // The clipboard, other programs' windows and typing stay blocked.
        ui: cfg!(windows).then(|| UiPolicy { disable: false, ..Default::default() }),
        timeout_ms: Some(timeout_secs * 1000),
        working_directory: Some(folder),
        environment: Some(env),
        ..ContainerRequest::new(shell_line(command))
    };
    let result = v1::run(request, Default::default()).map_err(|e| anyhow::anyhow!("sandbox: {e}"))?;
    let mut text = String::from_utf8_lossy(&result.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&result.stderr));
    let code = match result.outcome {
        WaitResult::Exited(c) => Some(c),
        _ => {
            text.push_str("\n(stopped: it took too long)");
            None
        }
    };
    Ok(Output { code, text })
}

fn network(internet: bool) -> NetworkPolicy {
    let mut egress = NetworkEgressPolicy::default();
    egress.default = Some(if internet { NetworkAction::Allow } else { NetworkAction::Deny });
    let mut ingress = NetworkIngressPolicy::default();
    ingress.default = Some(NetworkAction::Deny);
    ingress.host_loopback = Some(NetworkAction::Deny);
    NetworkPolicy { egress: Some(egress), ingress: Some(ingress), ..Default::default() }
}

#[cfg(target_os = "macos")]
const SYSTEM_PATHS: &[&str] = &["/usr", "/bin", "/sbin", "/System", "/Library/Developer", "/opt/homebrew"];
#[cfg(target_os = "linux")]
const SYSTEM_PATHS: &[&str] = &["/usr", "/bin", "/lib", "/lib64", "/etc/alternatives"];
#[cfg(windows)]
const SYSTEM_PATHS: &[&str] = &[];

fn shell_line(command: &str) -> String {
    if cfg!(windows) {
        format!("cmd.exe /d /s /c \"{command}\"")
    } else {
        command.to_owned()
    }
}

/// Only what programs need to start. The app's own environment holds the
/// model server's key, and the user's may hold others.
fn environment(tmp: &str, tools: &Programs) -> Vec<(String, String)> {
    const KEEP: &[&str] = &[
        "PATH", "LANG", "LC_ALL", "SystemRoot", "SystemDrive", "windir", "ComSpec", "PATHEXT",
        "ProgramFiles", "ProgramData", "NUMBER_OF_PROCESSORS", "PROCESSOR_ARCHITECTURE",
    ];
    let mut env: Vec<(String, String)> = std::env::vars()
        .filter(|(k, _)| KEEP.iter().any(|keep| k.eq_ignore_ascii_case(keep)))
        .collect();
    for name in ["TMPDIR", "TEMP", "TMP", "HOME"] {
        env.push((name.into(), tmp.into()));
    }
    if let Ok(path) = std::env::join_paths(&tools.path) {
        env.retain(|(k, _)| !k.eq_ignore_ascii_case("PATH"));
        env.push(("PATH".into(), path.to_string_lossy().into_owned()));
    }
    if let Some(venv) = &tools.venv {
        env.push(("VIRTUAL_ENV".into(), venv.to_string_lossy().into_owned()));
    }
    if cfg!(windows) {
        // Windows refuses to start a contained program without this one.
        env.push(("LOCALAPPDATA".into(), tmp.into()));
    }
    env
}

/// Where Python and Node are. An app that is started from the Finder knows
/// only the system's own folders, and not Homebrew, pyenv or a venv.
struct Programs {
    path: Vec<PathBuf>,
    /// Outside of the system's folders, and only to read.
    read: Vec<PathBuf>,
    venv: Option<PathBuf>,
}

impl Programs {
    fn find(folder: &Path, tmp: &Path) -> Self {
        let bin = if cfg!(windows) { "Scripts" } else { "bin" };
        let mut path = Vec::new();
        let venv = [".venv", "venv"].iter().map(|v| folder.join(v)).find(|v| v.join("pyvenv.cfg").is_file());
        path.extend(venv.as_ref().map(|v| v.join(bin)));
        let system = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default();
        let mut read = Vec::new();
        if cfg!(unix) {
            path.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/local/go/bin"].iter().map(PathBuf::from));
            // python.org puts it here.
            let framework = PathBuf::from("/Library/Frameworks/Python.framework/Versions/Current");
            if framework.is_dir() {
                path.push(framework.join("bin"));
                read.push("/Library/Frameworks/Python.framework".into());
            }
            // Only the folders with the programs. Next to them can be keys.
            let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
            for all in [".pyenv/versions", ".local/share/uv/python", ".nvm/versions/node"] {
                let all = home.join(all);
                let newest = std::fs::read_dir(&all).into_iter().flatten().flatten().map(|d| d.path()).filter(|p| p.join("bin").is_dir()).max_by_key(|p| version(p));
                if let Some(n) = newest {
                    path.push(n.join("bin"));
                    // All versions, because a venv can use an older one.
                    read.push(all);
                }
            }
            // After the others: Apple's python3 is only a stand-in that starts
            // the one of Xcode, and the sandbox stops that.
            path.extend(system.iter().cloned());
            let xcode = PathBuf::from("/Applications/Xcode.app/Contents/Developer");
            if xcode.is_dir() {
                read.push(xcode);
            }
            // Models write "python", and a Mac has only "python3".
            let has = |name: &str| path.iter().map(|d| d.join(name)).find(|p| p.is_file());
            if let (None, Some(three)) = (has("python"), has("python3")) {
                let own = tmp.join("programs");
                if std::fs::create_dir(&own).is_ok() && link(&three, &own.join("python")) {
                    path.push(own);
                }
            }
        }
        if cfg!(windows) {
            // Python's own name for itself here is "python", and models write
            // "python3". This starts the one of the venv too.
            let own = tmp.join("programs");
            if std::fs::create_dir(&own).is_ok() && std::fs::write(own.join("python3.cmd"), "@python %*\r\n").is_ok() {
                path.push(own);
            }
            path.extend(system.iter().filter(|p| !is_alias(p)).cloned());
            let (found, all) = windows_python();
            read.extend(all);
            if let (false, Some(python)) = (path.iter().skip(venv.iter().count()).any(|d| d.join("python.exe").is_file()), found) {
                path.push(python.join("Scripts"));
                path.push(python);
            }
        } else {
            path.extend(system);
        }
        let mut seen = std::collections::HashSet::new();
        path.retain(|p| p.is_dir() && seen.insert(p.clone()));
        Self { path, read, venv }
    }
}

/// Programs from the Microsoft Store, also Python's install manager, are only
/// names in this folder, and no sandbox can start those.
fn is_alias(folder: &Path) -> bool {
    folder.ends_with("Microsoft/WindowsApps")
}

/// The newest Python on a Windows PC, and the folders where all of them are,
/// because a venv can use an older one.
fn windows_python() -> (Option<PathBuf>, Vec<PathBuf>) {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
    // The install manager, and the installer for one user and for everyone.
    let places = [
        var("LOCALAPPDATA").map(|d| (d.join("Python"), "pythoncore-")),
        var("LOCALAPPDATA").map(|d| (d.join("Programs/Python"), "Python3")),
        var("ProgramFiles").map(|d| (d, "Python3")),
    ];
    let (mut all, mut read) = (Vec::new(), Vec::new());
    for (place, start) in places.into_iter().flatten() {
        let found = std::fs::read_dir(&place).into_iter().flatten().flatten().map(|d| d.path());
        let found: Vec<PathBuf> = found.filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(start)) && p.join("python.exe").is_file()).collect();
        read.extend(found.iter().cloned());
        all.extend(found);
    }
    (all.into_iter().max_by_key(|p| python_version(p)), read)
}

/// `pythoncore-3.15-64` and `Python315` are both 3.15.
fn python_version(path: &Path) -> (u32, u32) {
    match version(path)[..] {
        [joined, ..] if joined >= 30 => {
            let minor = joined.to_string()[1..].parse().unwrap_or(0);
            (3, minor)
        }
        [major, minor, ..] => (major, minor),
        _ => (0, 0),
    }
}

#[cfg(unix)]
fn link(from: &Path, to: &Path) -> bool {
    // A small script, because Python looks for its libraries next to a link.
    use std::os::unix::fs::PermissionsExt;
    let text = format!("#!/bin/sh\nexec '{}' \"$@\"\n", from.display());
    std::fs::write(to, text).is_ok() && std::fs::set_permissions(to, std::fs::Permissions::from_mode(0o755)).is_ok()
}

#[cfg(not(unix))]
fn link(_: &Path, _: &Path) -> bool {
    false
}

/// So that 3.12 comes after 3.9.
fn version(path: &Path) -> Vec<u32> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    name.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect()
}

/// The agent gets a proxy that is not there, so that it stays offline. The
/// real one reaches the file tools under a name with this in front.
pub const REAL: &str = "KOTHAR_REAL_";

/// The proxy and certificates of this computer, if it needs any.
pub fn way_out() -> Vec<(String, String)> {
    const OUT: &[&str] = &["HTTPS_PROXY", "HTTP_PROXY", "NO_PROXY", "SSL_CERT_FILE", "PIP_CERT", "NODE_EXTRA_CA_CERTS"];
    let given = std::env::var_os(format!("{REAL}SET")).is_some();
    let get = |name: &&str| {
        let from = if given { format!("{REAL}{name}") } else { (*name).to_owned() };
        Some(((*name).to_owned(), std::env::var(from).ok()?))
    };
    OUT.iter().filter_map(get).collect()
}

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn scratch() -> Result<Scratch> {
    let mut id = [0u8; 8];
    getrandom::fill(&mut id).map_err(|e| anyhow::anyhow!("no random numbers: {e}"))?;
    let name: String = id.iter().map(|b| format!("{b:02x}")).collect();
    let dir = std::fs::canonicalize(std::env::temp_dir())?.join(format!("kothar-{name}"));
    std::fs::create_dir(&dir)?;
    Ok(Scratch(crate::tools::plain(dir)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_venv_of_a_project_first() {
        let t = tempfile::tempdir().unwrap();
        let bin = t.path().join(".venv").join(if cfg!(windows) { "Scripts" } else { "bin" });
        std::fs::create_dir_all(&bin).unwrap();
        assert!(Programs::find(t.path(), t.path()).venv.is_none());
        std::fs::write(t.path().join(".venv/pyvenv.cfg"), "home = /usr/bin").unwrap();
        let p = Programs::find(t.path(), t.path());
        assert_eq!((p.path.first(), p.venv), (Some(&bin), Some(t.path().join(".venv"))));
        assert!(version(Path::new("3.12.1")) > version(Path::new("3.9.20")));
        assert_eq!(python_version(Path::new("pythoncore-3.15-64")), python_version(Path::new("Python315")));
        assert!(python_version(Path::new("Python312-32")) > python_version(Path::new("Python39")));
        assert!(is_alias(&PathBuf::from("a").join("Microsoft").join("WindowsApps")));
    }
}
