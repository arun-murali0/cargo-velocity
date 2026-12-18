//! Planning for `cargo velocity`.
//!
//! The library decides what to pass to Cargo: environment variables, `--config`
//! values, and human-readable notes. It performs no I/O of its own; the binary
//! gathers the environment and tool information and passes it in. That keeps
//! every decision testable.

pub mod init;
pub mod inspect;
pub mod install;
pub mod plan;
pub mod sccache;

pub use plan::{Inputs, Mode, Plan, cargo_args, plan};
