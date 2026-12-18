//! Installer planning for `cargo velocity setup`.
//!
//! Pure logic: callers pass in the OS, the package manager found on PATH, and
//! which tools are already installed. The result is the list of commands to
//! run. Nothing here executes anything.

/// The operating systems velocity knows how to install tools on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    /// Linux.
    Linux,
    /// macOS.
    MacOs,
    /// Any other system.
    Other,
}

/// Package managers velocity can drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manager {
    /// Debian and Ubuntu.
    Apt,
    /// Fedora and RHEL.
    Dnf,
    /// Arch Linux.
    Pacman,
    /// Homebrew.
    Brew,
    /// conda, with the conda-forge channel.
    Conda,
    /// mamba, with the conda-forge channel.
    Mamba,
}

impl Manager {
    /// The executable that must be on PATH for this manager to be used.
    pub fn binary(self) -> &'static str {
        match self {
            Manager::Apt => "apt-get",
            Manager::Dnf => "dnf",
            Manager::Pacman => "pacman",
            Manager::Brew => "brew",
            Manager::Conda => "conda",
            Manager::Mamba => "mamba",
        }
    }

    /// System package managers come first, then conda-family managers.
    pub const PREFERENCE: [Manager; 6] = [
        Manager::Apt,
        Manager::Dnf,
        Manager::Pacman,
        Manager::Brew,
        Manager::Conda,
        Manager::Mamba,
    ];
}

/// Tools that `setup` is allowed to install.
///
/// Package names are the same across these managers.
/// Only sccache is required. Linking uses rustc's own bundled lld, so nothing else
/// needs installing.
pub fn missing_packages(sccache_installed: bool) -> Vec<&'static str> {
    if sccache_installed {
        Vec::new()
    } else {
        vec!["sccache"]
    }
}

/// Build the commands that install `pkgs` with the given manager.
///
/// Each command is an argv list, starting with the program. `is_root` decides
/// whether system package managers need a `sudo` prefix.
pub fn install_commands(
    manager: Option<Manager>,
    pkgs: &[&str],
    is_root: bool,
) -> Result<Vec<Vec<String>>, String> {
    if pkgs.is_empty() {
        return Ok(Vec::new());
    }

    let sudo = |mut argv: Vec<String>| -> Vec<String> {
        if !is_root {
            argv.insert(0, "sudo".into());
        }
        argv
    };
    let strings = |items: &[&str]| -> Vec<String> { items.iter().map(|s| s.to_string()).collect() };

    let Some(manager) = manager else {
        // No package manager. sccache can still be built from source with cargo.
        if pkgs == ["sccache"] {
            return Ok(vec![strings(&["cargo", "install", "sccache", "--locked"])]);
        }
        return Err(format!(
            "no supported package manager found (apt-get, dnf, pacman, brew, conda, mamba); \
             install these yourself: {}",
            pkgs.join(", ")
        ));
    };

    let commands = match manager {
        Manager::Apt => {
            let mut install = vec!["apt-get".into(), "install".into(), "-y".into()];
            install.extend(strings(pkgs));
            vec![sudo(vec!["apt-get".into(), "update".into()]), sudo(install)]
        }
        Manager::Dnf => {
            let mut install = vec!["dnf".into(), "install".into(), "-y".into()];
            install.extend(strings(pkgs));
            vec![sudo(install)]
        }
        Manager::Pacman => {
            let mut install = vec![
                "pacman".into(),
                "-S".into(),
                "--needed".into(),
                "--noconfirm".into(),
            ];
            install.extend(strings(pkgs));
            vec![sudo(install)]
        }
        Manager::Brew => {
            let mut install = vec!["brew".into(), "install".into()];
            install.extend(strings(pkgs));
            vec![install]
        }
        Manager::Conda | Manager::Mamba => {
            let mut install = vec![
                manager.binary().into(),
                "install".into(),
                "-y".into(),
                "-c".into(),
                "conda-forge".into(),
            ];
            install.extend(strings(pkgs));
            vec![install]
        }
    };
    Ok(commands)
}

/// Pick the first package manager on PATH, in preference order.
pub fn pick_manager(available: impl Fn(&str) -> bool) -> Option<Manager> {
    Manager::PREFERENCE
        .into_iter()
        .find(|m| available(m.binary()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_sccache_is_the_only_required_install() {
        assert_eq!(missing_packages(false), vec!["sccache"]);
        assert!(missing_packages(true).is_empty());
    }

    #[test]
    fn nothing_missing_means_no_commands() {
        let cmds = install_commands(Some(Manager::Apt), &[], false).unwrap_or_default();
        assert!(cmds.is_empty());
    }

    #[test]
    fn apt_refreshes_index_then_installs_with_sudo_when_not_root() {
        let cmds = install_commands(Some(Manager::Apt), &["sccache"], false).unwrap_or_default();
        assert_eq!(
            cmds,
            vec![
                vec!["sudo", "apt-get", "update"],
                vec!["sudo", "apt-get", "install", "-y", "sccache"],
            ]
        );
    }

    #[test]
    fn apt_as_root_has_no_sudo() {
        let cmds = install_commands(Some(Manager::Apt), &["sccache"], true).unwrap_or_default();
        assert_eq!(cmds[1][0], "apt-get");
    }

    #[test]
    fn conda_uses_conda_forge_and_no_sudo() {
        let cmds = install_commands(Some(Manager::Conda), &["sccache"], false).unwrap_or_default();
        assert_eq!(
            cmds,
            vec![vec![
                "conda",
                "install",
                "-y",
                "-c",
                "conda-forge",
                "sccache"
            ]]
        );
    }

    #[test]
    fn brew_has_no_sudo() {
        let cmds = install_commands(Some(Manager::Brew), &["sccache"], false).unwrap_or_default();
        assert_eq!(cmds, vec![vec!["brew", "install", "sccache"]]);
    }

    #[test]
    fn no_manager_falls_back_to_cargo_install_for_sccache() {
        let cmds = install_commands(None, &["sccache"], false).unwrap_or_default();
        assert_eq!(cmds, vec![vec!["cargo", "install", "sccache", "--locked"]]);
    }

    #[test]
    fn picks_system_manager_before_conda() {
        let found = |bin: &str| bin == "apt-get" || bin == "conda";
        assert_eq!(pick_manager(found), Some(Manager::Apt));
    }

    #[test]
    fn picks_nothing_when_no_manager() {
        assert_eq!(pick_manager(|_| false), None);
    }
}
