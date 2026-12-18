//! The workspace wrapper must run rustc unchanged and report its exit code.

use std::error::Error;
use std::process::Command;

type TestResult = Result<(), Box<dyn Error>>;

fn passthrough() -> Command {
    Command::new(env!("CARGO_BIN_EXE_velocity-passthrough"))
}

#[test]
fn forwards_the_exit_code_of_the_wrapped_program() -> TestResult {
    let out = passthrough().args(["sh", "-c", "exit 7"]).output()?;
    assert_eq!(out.status.code(), Some(7));
    Ok(())
}

#[test]
fn forwards_arguments_unchanged() -> TestResult {
    let out = passthrough()
        .args(["sh", "-c", "printf '%s|' \"$@\"", "sh", "a b", "c"])
        .output()?;
    assert!(out.status.success());
    assert_eq!(String::from_utf8(out.stdout)?, "a b|c|");
    Ok(())
}

#[test]
fn reports_its_version_for_doctor() -> TestResult {
    let out = passthrough().arg("--version").output()?;
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8(out.stdout)?.trim(),
        env!("CARGO_PKG_VERSION")
    );
    Ok(())
}

#[test]
fn a_missing_program_is_a_failure_not_a_success() -> TestResult {
    let out = passthrough().arg("/nonexistent/rustc").output()?;
    assert!(!out.status.success());
    Ok(())
}
