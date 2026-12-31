//! Kothar comes in two editions from the same code: the full one, and the one
//! in the Mac App Store. Apple requires its App Sandbox there, and a process in
//! it cannot start a sandbox of its own. Commands would then run with all that
//! the app may do, so that edition has none, and no installs of packages.
//! Its skills come from the gallery, a folder or the user, not from a link:
//! Apple allows no features that are loaded later.

use std::path::PathBuf;

/// Whether this is the App Store edition. macOS sets the first name for every
/// program in the App Sandbox. The second one is for tests of this edition.
pub fn store() -> bool {
    cfg!(target_os = "macos") && std::env::var_os("APP_SANDBOX_CONTAINER_ID").is_some() || std::env::var_os("KOTHAR_STORE").is_some()
}

/// The program that calls [`crate::helper::run_if_helper`]. The app does that
/// itself, but in the App Sandbox the app's main program cannot be started as a
/// child, so a small one lies next to it there.
pub fn helper() -> std::io::Result<PathBuf> {
    let app = std::env::current_exe()?;
    let small = app.with_file_name("kothar-helper");
    Ok(if store() && small.is_file() { small } else { app })
}
