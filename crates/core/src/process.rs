//! Child processes that never outlive the app, including their own children.
//!
//! Windows: a job object that the system closes with the app, even on a crash.
//! Mac: the child runs under `kothar guard`, which kills the whole process
//! group once its input closes. That also happens when the app crashes.

use anyhow::{Context, Result};
use std::ffi::OsStr;
use std::path::Path;
use std::process::{Child, Command, Stdio};

pub struct Guarded {
    child: Child,
    #[cfg(windows)]
    _job: win32job::Job,
}

/// Starts `program`. `helper` is a Kothar executable that calls
/// [`crate::helper::run_if_helper`] first thing in `main`.
pub fn spawn_guarded<S: AsRef<OsStr>>(
    helper: &Path,
    program: &Path,
    args: &[S],
    setup: impl FnOnce(&mut Command),
) -> Result<Guarded> {
    #[cfg(unix)]
    let mut cmd = {
        let mut c = Command::new(helper);
        c.arg("guard").arg(program);
        // Its own group, so a signal to the app's group does not end the guard
        // before it has done its job.
        std::os::unix::process::CommandExt::process_group(&mut c, 0);
        c
    };
    #[cfg(windows)]
    let mut cmd = {
        let _ = helper;
        Command::new(program)
    };
    cmd.args(args).stdin(Stdio::piped());
    setup(&mut cmd);
    hide_console(&mut cmd);
    let child = cmd
        .spawn()
        .with_context(|| format!("could not start {}", program.display()))?;

    #[cfg(windows)]
    let _job = {
        use std::os::windows::io::AsRawHandle;
        let mut info = win32job::ExtendedLimitInfo::new();
        info.limit_kill_on_job_close();
        let job = win32job::Job::create_with_limit_info(&info)?;
        job.assign_process(child.as_raw_handle() as isize)?;
        job
    };
    Ok(Guarded {
        child,
        #[cfg(windows)]
        _job,
    })
}

impl Guarded {
    pub fn exited(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Guarded {
    fn drop(&mut self) {
        // Closing the input makes the guard stop the group and then exit.
        drop(self.child.stdin.take());
        #[cfg(windows)]
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn hide_console(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

/// The body of `kothar guard PROGRAM ARGS...`.
#[cfg(unix)]
pub fn guard_main(args: &[std::ffi::OsString]) -> i32 {
    use std::io::Read;
    use std::os::unix::process::CommandExt;

    let Some((program, rest)) = args.split_first() else {
        return 2;
    };
    // Being asked to quit must not leave the model server behind. A handler
    // that does nothing, not SIG_IGN, because the child would inherit that.
    extern "C" fn stay(_: libc::c_int) {}
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: the handler does nothing, so it is safe at any time.
        unsafe { libc::signal(signal, stay as *const () as libc::sighandler_t) };
    }
    let mut child = match Command::new(program)
        .args(rest)
        .stdin(Stdio::null())
        .process_group(0)
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            eprintln!("guard: {e}");
            return 127;
        }
    };
    let group = child.id() as i32;
    std::thread::spawn(move || {
        let mut buf = [0u8; 64];
        let mut input = std::io::stdin();
        loop {
            match input.read(&mut buf) {
                Ok(0) => break,
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        // SAFETY: plain signal calls on the group created above.
        unsafe {
            libc::killpg(group, libc::SIGTERM);
            std::thread::sleep(std::time::Duration::from_millis(1500));
            libc::killpg(group, libc::SIGKILL);
        }
    });
    let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(1);
    // The leader is gone: stop anything it started that is still running.
    unsafe {
        libc::killpg(group, libc::SIGKILL);
    }
    code
}
