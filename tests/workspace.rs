//! End-to-end checks against real multi-crate workspaces.
//! The fixtures have no external dependencies, so they build quickly.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

type TestResult = Result<(), Box<dyn Error>>;

static FIXTURE_SEQ: AtomicU64 = AtomicU64::new(0);

/// A temporary workspace with `core` (library) and `app` (binary, depends on core).
struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Result<Self, Box<dyn Error>> {
        let seq = FIXTURE_SEQ.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "cargo-velocity-{name}-{}-{seq}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("core/src"))?;
        fs::create_dir_all(root.join("app/src"))?;
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nresolver = \"2\"\nmembers = [\"core\", \"app\"]\n",
        )?;
        fs::write(
            root.join("core/Cargo.toml"),
            "[package]\nname = \"core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        )?;
        fs::write(
            root.join("core/src/lib.rs"),
            "pub fn greet() -> &'static str { \"hello from core\" }\n",
        )?;
        fs::write(
            root.join("app/Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n\
             [dependencies]\ncore = { path = \"../core\" }\n",
        )?;
        fs::write(
            root.join("app/src/main.rs"),
            "fn main() { println!(\"{}\", core::greet()); }\n",
        )?;
        Ok(Self { root })
    }

    fn path(&self) -> &Path {
        &self.root
    }

    fn target_dir(&self) -> PathBuf {
        self.root.join("target")
    }

    fn isolated_cargo_home(&self) -> Result<PathBuf, Box<dyn Error>> {
        let dir = self.root.join("cargo-home");
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    fn app_binary_path(&self) -> PathBuf {
        let name = if cfg!(windows) { "app.exe" } else { "app" };
        self.target_dir().join("debug").join(name)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if std::env::var_os("KEEP_FIXTURES").is_none() {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
}

fn velocity() -> Command {
    Command::new(env!("CARGO_BIN_EXE_cargo-velocity"))
}

fn passthrough_wrapper() -> &'static str {
    env!("CARGO_BIN_EXE_velocity-passthrough")
}

fn strip_rustflags_env(cmd: &mut Command) {
    for (key, _) in std::env::vars_os() {
        let Some(k) = key.to_str() else { continue };
        if k == "RUSTFLAGS"
            || k == "CARGO_ENCODED_RUSTFLAGS"
            || k == "CARGO_BUILD_RUSTFLAGS"
            || (k.starts_with("CARGO_TARGET_") && k.ends_with("_RUSTFLAGS"))
        {
            cmd.env_remove(key);
        }
    }
}

fn assert_success(out: &Output, context: &str) {
    assert!(
        out.status.success(),
        "{context} failed (status={:?})\nstdout:\n{}\nstderr:\n{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
}

fn find_on_path(binary: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    let candidate_names: Vec<String> = if cfg!(windows) {
        let exts = std::env::var_os("PATHEXT")
            .map(|v| v.to_string_lossy().into_owned())
            .unwrap_or_else(|| ".EXE;.CMD;.BAT".to_string());
        exts.split(';')
            .filter(|e| !e.is_empty())
            .map(|e| format!("{binary}{e}"))
            .collect()
    } else {
        vec![binary.to_string()]
    };

    for dir in std::env::split_paths(&paths) {
        for name in &candidate_names {
            let full = dir.join(name);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Ok(meta) = fs::metadata(&full) {
                    if meta.is_file() && (meta.permissions().mode() & 0o111) != 0 {
                        return Some(full);
                    }
                }
            }
            #[cfg(not(unix))]
            if full.is_file() {
                return Some(full);
            }
        }
    }
    None
}

#[test]
fn builds_a_workspace_from_a_member_directory() -> TestResult {
    let fixture = Fixture::new("subdir")?;
    let out = velocity()
        .args(["velocity", "build", "-q"])
        .current_dir(fixture.path().join("app"))
        .env("CARGO_TARGET_DIR", fixture.target_dir())
        .output()?;
    assert_success(&out, "velocity build from member dir");

    // The target directory belongs to the workspace root, not the member.
    let run = Command::new(fixture.app_binary_path()).output()?;
    assert_success(&run, "run built app");
    assert_eq!(String::from_utf8(run.stdout)?.trim(), "hello from core");
    Ok(())
}

#[test]
fn a_failing_test_returns_cargos_exit_code() -> TestResult {
    let fixture = Fixture::new("fail")?;
    fs::write(
        fixture.path().join("core/src/lib.rs"),
        "pub fn greet() -> &'static str { \"hello from core\" }\n\
         #[cfg(test)] mod tests { #[test] fn bad() { panic!(\"boom\"); } }\n",
    )?;
    let out = velocity()
        .args(["velocity", "test", "-p", "core", "--", "--nocapture"])
        .current_dir(fixture.path())
        .env("CARGO_TARGET_DIR", fixture.target_dir())
        .output()?;
    assert!(!out.status.success());
    assert_eq!(
        out.status.code(),
        Some(101),
        "cargo test exits 101 on failure"
    );
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        combined.contains("tests::bad") && combined.contains("boom"),
        "expected libtest failure output for `tests::bad` (`boom`), got:\n{combined}"
    );
    Ok(())
}

#[test]
fn project_rustflags_survive_velocity() -> TestResult {
    // Regression: setting RUSTFLAGS in the environment dropped the project's
    // .cargo/config.toml rustflags. The build must still see the cfg.
    let fixture = Fixture::new("rustflags")?;
    fs::create_dir_all(fixture.path().join(".cargo"))?;
    fs::write(
        fixture.path().join(".cargo/config.toml"),
        "[build]\nrustflags = [\"--cfg\", \"from_config\"]\n",
    )?;
    fs::write(
        fixture.path().join("app/src/main.rs"),
        "fn main() {\n    #[cfg(from_config)]\n    println!(\"cfg applied\");\n    #[cfg(not(from_config))]\n    println!(\"cfg lost\");\n}\n",
    )?;
    let cargo_home = fixture.isolated_cargo_home()?;
    let mut cmd = velocity();
    cmd.args(["velocity", "run", "-q", "-p", "app"])
        .env("CARGO_HOME", cargo_home)
        .current_dir(fixture.path())
        .env("CARGO_TARGET_DIR", fixture.target_dir());
    strip_rustflags_env(&mut cmd);

    let out = cmd.output()?;
    assert_success(&out, "velocity run with project rustflags");
    assert_eq!(String::from_utf8(out.stdout)?.trim(), "cfg applied");
    Ok(())
}

#[test]
fn cargo_home_build_rustflags_shadows_project_config_as_documented() -> TestResult {
    // Documents Cargo's precedence rule: higher-priority CARGO_HOME/config.toml
    // `build.rustflags` replaces project `.cargo/config.toml` `build.rustflags`.
    let fixture = Fixture::new("rustflags-cargo-home")?;
    fs::create_dir_all(fixture.path().join(".cargo"))?;
    fs::write(
        fixture.path().join(".cargo/config.toml"),
        "[build]\nrustflags = [\"--cfg\", \"from_config\"]\n",
    )?;
    fs::write(
        fixture.path().join("app/src/main.rs"),
        "fn main() {\n    #[cfg(from_config)]\n    println!(\"cfg applied\");\n    #[cfg(not(from_config))]\n    println!(\"cfg lost\");\n}\n",
    )?;
    let cargo_home = fixture.isolated_cargo_home()?;
    fs::write(
        cargo_home.join("config.toml"),
        "[build]\nrustflags = [\"--cfg\", \"from_cargo_home\"]\n",
    )?;

    let mut cmd = velocity();
    cmd.args(["velocity", "run", "-q", "-p", "app"])
        .env("CARGO_HOME", cargo_home)
        .current_dir(fixture.path())
        .env("CARGO_TARGET_DIR", fixture.target_dir());
    strip_rustflags_env(&mut cmd);

    let out = cmd.output()?;
    assert_success(&out, "velocity run with CARGO_HOME rustflags");
    assert_eq!(String::from_utf8(out.stdout)?.trim(), "cfg applied");
    Ok(())
}

/// Cargo nests wrappers as `$RUSTC_WRAPPER $RUSTC_WORKSPACE_WRAPPER $RUSTC`
/// for workspace crates. The wrapper must pass an unknown compiler
/// through, and this test verifies both passthrough and that the outer wrapper
/// actually ran.
#[cfg(unix)]
#[test]
fn workspace_crates_build_through_a_wrapper_that_passes_through() -> TestResult {
    use std::os::unix::fs::PermissionsExt;

    let fixture = Fixture::new("nesting-stub")?;
    let marker = fixture.path().join("wrapper-invoked.log");
    let stub = fixture.path().join("stub-wrapper");
    fs::write(
        &stub,
        format!(
            "#!/bin/sh\necho \"$1\" >> \"{}\"\nexec \"$@\"\n",
            marker.display()
        ),
    )?;
    fs::set_permissions(&stub, fs::Permissions::from_mode(0o755))?;

    let out = Command::new(env!("CARGO"))
        .args(["build", "-q"])
        .current_dir(fixture.path())
        .env("CARGO_TARGET_DIR", fixture.target_dir())
        .env("CARGO_HOME", fixture.isolated_cargo_home()?)
        .env("RUSTC_WRAPPER", &stub)
        .env("RUSTC_WORKSPACE_WRAPPER", passthrough_wrapper())
        .output()?;
    assert_success(&out, "cargo build with nested stub wrapper");

    let log = fs::read_to_string(&marker).unwrap_or_default();
    assert!(
        log.contains("velocity-passthrough"),
        "expected outer wrapper to invoke velocity-passthrough, log:\n{log}"
    );

    let run = Command::new(fixture.app_binary_path()).output()?;
    assert_success(&run, "run app built through stub wrapper");
    assert_eq!(String::from_utf8(run.stdout)?.trim(), "hello from core");
    Ok(())
}

/// Explicit nesting check with real `sccache` as `RUSTC_WRAPPER` and
/// `velocity-passthrough` as `RUSTC_WORKSPACE_WRAPPER` (runs only when
/// `sccache` is installed on PATH).
#[test]
fn workspace_crates_build_with_real_sccache_when_installed() -> TestResult {
    let Some(sccache) = find_on_path("sccache") else {
        return Ok(());
    };
    let fixture = Fixture::new("nesting-sccache")?;
    let out = Command::new(env!("CARGO"))
        .args(["build", "-q"])
        .current_dir(fixture.path())
        .env("CARGO_TARGET_DIR", fixture.target_dir())
        .env("CARGO_HOME", fixture.isolated_cargo_home()?)
        .env("RUSTC_WRAPPER", sccache)
        .env("RUSTC_WORKSPACE_WRAPPER", passthrough_wrapper())
        .output()?;
    assert_success(&out, "cargo build with nested sccache + passthrough");

    let run = Command::new(fixture.app_binary_path()).output()?;
    assert_success(&run, "run app built with sccache nesting");
    assert_eq!(String::from_utf8(run.stdout)?.trim(), "hello from core");
    Ok(())
}
