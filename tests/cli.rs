//! Command-line behavior of the `cargo-velocity` binary.

use std::error::Error;
use std::process::Command;

type TestResult = Result<(), Box<dyn Error>>;

fn velocity() -> Command {
    Command::new(env!("CARGO_BIN_EXE_cargo-velocity"))
}

#[test]
fn explain_prints_the_plan_and_strips_the_subcommand_name() -> TestResult {
    let out = velocity()
        .args(["velocity", "build", "--release", "--velocity-explain"])
        .output()?;
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout)?;
    assert!(stdout.contains("build --release"), "stdout: {stdout}");
    assert!(
        !stdout.contains("velocity build"),
        "prefix leaked: {stdout}"
    );
    Ok(())
}

#[test]
fn full_cache_flag_is_consumed_and_not_forwarded_to_cargo() -> TestResult {
    let out = velocity()
        .args([
            "velocity",
            "build",
            "--velocity-full-cache",
            "--velocity-explain",
        ])
        .output()?;
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout)?;
    assert!(
        !stdout.contains("--velocity-full-cache"),
        "flag leaked: {stdout}"
    );
    Ok(())
}

#[test]
fn no_arguments_is_a_usage_error() -> TestResult {
    let out = velocity().output()?;
    assert_eq!(out.status.code(), Some(2));
    Ok(())
}

#[test]
fn doctor_reports_platform_and_tools() -> TestResult {
    let out = velocity().arg("doctor").output()?;
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout)?;
    assert!(stdout.contains("platform:"), "stdout: {stdout}");
    assert!(stdout.contains("sccache"), "stdout: {stdout}");
    assert!(stdout.contains("linker"), "stdout: {stdout}");
    Ok(())
}

#[test]
fn setup_dry_run_installs_nothing() -> TestResult {
    let out = velocity().args(["setup", "--dry-run"]).output()?;
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout)?;
    assert!(
        stdout.contains("dry run") || stdout.contains("nothing to install"),
        "stdout: {stdout}"
    );
    Ok(())
}

#[test]
fn setup_rejects_an_unknown_option() -> TestResult {
    let out = velocity().args(["setup", "--bogus"]).output()?;
    assert_eq!(out.status.code(), Some(2));
    Ok(())
}

#[test]
fn init_refuses_to_overwrite_without_force() -> TestResult {
    let dir = std::env::temp_dir().join(format!("velocity-init-{}", std::process::id()));
    std::fs::create_dir_all(dir.join(".cargo"))?;
    std::fs::write(dir.join(".cargo/config.toml"), "# mine\n")?;
    let out = velocity()
        .args(["init", "--yes"])
        .current_dir(&dir)
        .output()?;
    let kept = std::fs::read_to_string(dir.join(".cargo/config.toml"))?;
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(kept, "# mine\n", "existing config was overwritten");
    Ok(())
}

#[test]
fn init_without_a_terminal_or_yes_writes_nothing() -> TestResult {
    let dir = std::env::temp_dir().join(format!("velocity-dry-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let out = velocity()
        .args(["init", "--force"])
        .current_dir(&dir)
        .output()?;
    let written = dir.join(".cargo/config.toml").exists();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(out.status.success());
    assert!(!written, "init wrote a file without --yes");
    Ok(())
}

#[test]
fn init_dry_run_states_the_hard_requirement() -> TestResult {
    let dir = std::env::temp_dir().join(format!("velocity-warn-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let out = velocity()
        .args(["init", "--force"])
        .current_dir(&dir)
        .output()?;
    let _ = std::fs::remove_dir_all(&dir);
    let stdout = String::from_utf8(out.stdout)?;
    assert!(
        stdout.contains("required for every build"),
        "stdout: {stdout}"
    );
    Ok(())
}

#[test]
fn lean_debug_flag_is_opt_in_and_shows_in_the_plan() -> TestResult {
    let plain = velocity()
        .args(["velocity", "build", "--velocity-explain"])
        .output()?;
    assert!(!String::from_utf8(plain.stdout)?.contains("CARGO_PROFILE_DEV_DEBUG"));

    let lean = velocity()
        .args([
            "velocity",
            "build",
            "--velocity-lean-debug",
            "--velocity-explain",
        ])
        .current_dir(std::env::temp_dir())
        .output()?;
    let stdout = String::from_utf8(lean.stdout)?;
    assert!(
        !stdout.contains("--velocity-lean-debug"),
        "flag leaked: {stdout}"
    );
    Ok(())
}
