//! The `cargo velocity` command.

mod cli;
mod detect;

use std::process::ExitCode;

fn main() -> ExitCode {
    cli::run(std::env::args().skip(1).collect())
}
