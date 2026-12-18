//! Environment detection: the only code that touches the machine.
//!
//! Each function reports one fact and never changes anything.

use cargo_velocity::install::{Manager, Os};
use std::{env, path::PathBuf, process::Command};

/// Whether an executable with this name exists in a `PATH` directory.
pub fn on_path(name: &str) -> bool {
    env::var_os("PATH")
        .is_some_and(|paths| env::split_paths(&paths).any(|dir| dir.join(name).is_file()))
}

/// The operating system velocity is running on.
pub fn os() -> Os {
    if cfg!(target_os = "linux") {
        Os::Linux
    } else if cfg!(target_os = "macos") {
        Os::MacOs
    } else {
        Os::Other
    }
}

/// The first supported package manager on `PATH`.
pub fn manager() -> Option<Manager> {
    cargo_velocity::install::pick_manager(on_path)
}

/// First line of `<tool> --version`, if the tool runs.
pub fn tool_version(tool: &str) -> Option<String> {
    let output = Command::new(tool).arg("--version").output().ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout)
        .ok()?
        .lines()
        .next()
        .map(|line| line.trim().to_string())
}

/// Whether the current user is root. Package managers need `sudo` otherwise.
pub fn is_root() -> bool {
    Command::new("id")
        .arg("-u")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .is_some_and(|s| s.trim() == "0")
}

/// Contents of every Cargo config file that applies to the current directory:
/// `.cargo/config(.toml)` in the directory and each parent, then Cargo home.
pub fn config_sources() -> Vec<String> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(cwd) = env::current_dir() {
        dirs.extend(cwd.ancestors().map(|dir| dir.join(".cargo")));
    }
    let cargo_home = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".cargo")));
    dirs.extend(cargo_home);

    let mut sources = Vec::new();
    for dir in dirs {
        for name in ["config.toml", "config"] {
            if let Ok(text) = std::fs::read_to_string(dir.join(name)) {
                sources.push(text);
            }
        }
    }
    sources
}

/// Contents of every `Cargo.toml` in the current directory and its parents.
pub fn manifest_sources() -> Vec<String> {
    let Ok(cwd) = env::current_dir() else {
        return Vec::new();
    };
    cwd.ancestors()
        .filter_map(|dir| std::fs::read_to_string(dir.join("Cargo.toml")).ok())
        .collect()
}

/// The `velocity-passthrough` binary installed next to `cargo-velocity`.
pub fn passthrough() -> Option<String> {
    let exe = env::current_exe().ok()?;
    let candidate = exe.parent()?.join("velocity-passthrough");
    candidate
        .is_file()
        .then(|| candidate.to_string_lossy().into_owned())
}
