//! Workspace rustc wrapper used by `cargo velocity` in dev mode.
//!
//! Cargo runs it as `velocity-passthrough <rustc> <args...>` for workspace
//! crates. It runs rustc unchanged and returns rustc's exit code. Workspace
//! crates therefore skip the compile cache and keep incremental compilation.
//!
//! `velocity-passthrough --version` prints the version, which `doctor` uses to
//! check that it matches `cargo-velocity`.

use std::{env, process::Command, process::ExitCode};

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let Some(first) = args.next() else {
        eprintln!("velocity-passthrough: expected a rustc path");
        return ExitCode::from(2);
    };
    if first == "--version" {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    match Command::new(&first).args(args).status() {
        Ok(status) if status.success() => ExitCode::SUCCESS,
        Ok(status) => ExitCode::from(u8::try_from(status.code().unwrap_or(1)).unwrap_or(1)),
        Err(e) => {
            eprintln!("velocity-passthrough: failed to run {first}: {e}");
            ExitCode::FAILURE
        }
    }
}
