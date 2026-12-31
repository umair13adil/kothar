//! Runs one command inside the system's own sandbox: Seatbelt on a Mac,
//! ProcessContainer on Windows (Bubblewrap on Linux, for development).
//!
//! The command can read and write the thread's folder and a private temporary
//! folder, and read the system's programs. Nothing else, and no network.

use anyhow::{bail, Result};
use mxc_sdk::v1::{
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
    let tmp = scratch()?;
    let tmp_text = tmp.0.to_string_lossy().into_owned();
    let folder = folder.to_string_lossy().into_owned();
    let env = environment(&tmp_text);

    let mut readonly = v1::policy::filesystem::available_tools_policy(Some(&env), Default::default()).readonly_paths;
    for extra in SYSTEM_PATHS {
        if Path::new(extra).exists() {
            readonly.push((*extra).to_owned());
        }
    }

    let request = ContainerRequest {
        filesystem: Some(FilesystemPolicy {
            readwrite_paths: vec![folder.clone(), tmp_text],
            readonly_paths: readonly,
            ..Default::default()
        }),
        network: Some(no_network()),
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

fn no_network() -> NetworkPolicy {
    let mut egress = NetworkEgressPolicy::default();
    egress.default = Some(NetworkAction::Deny);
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
fn environment(tmp: &str) -> Vec<(String, String)> {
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
    if cfg!(windows) {
        // Windows refuses to start a contained program without this one.
        env.push(("LOCALAPPDATA".into(), tmp.into()));
    }
    env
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
