# cargo-velocity

`cargo velocity` runs Cargo with [sccache](https://github.com/mozilla/sccache) set up for you. It caches compiled dependencies, and in one mode it also caches workspace crates. It doesn't change rustc or your code.

velocity uses sccache only. It sets no linker flags, so linking uses rustc's own bundled lld.

## Requirements

- Rust 1.99 or newer, Cargo included.
- sccache on `PATH`. Run `cargo velocity setup` to install it, or install it yourself.

## Install

```bash
cargo install cargo-velocity
```

This installs two binaries: `cargo-velocity`, the Cargo subcommand, and `velocity-passthrough`, the workspace wrapper used in dev mode. Keep them in the same directory, and keep them at the same version.

## Usage

```bash
cargo velocity build
cargo velocity test --workspace
cargo velocity check
```

Any Cargo subcommand works. velocity passes its arguments through to Cargo.

### Modes

- **Dev mode (default).** sccache caches dependencies. Workspace crates keep rustc's incremental compilation, so editing and rebuilding works as it does with plain Cargo.
- **Full cache (`--velocity-full-cache`).** sccache also caches workspace crates. Clean builds are faster, and edits are slower. Use this in CI and on fresh checkouts.

### Other flags

- `--velocity-lean-debug`: line-table debug info for dev builds. Links are smaller and faster, but debuggers can't show local variables. Off by default. A debug setting already in the environment or a `Cargo.toml` is left alone.
- `--velocity-explain`: print the environment and Cargo command that would run, without running them.

### Commands

- `cargo velocity doctor`: shows the platform, which tools are installed, the sccache server and its cache statistics, whether `velocity-passthrough` matches this version, project config that needs tools, and environment variables that override velocity's settings.
- `cargo velocity setup [--yes] [--dry-run]`: installs sccache. It shows the commands first, asks for confirmation, and runs them only in a terminal or with `--yes`.
- `cargo velocity init [--yes] [--force]`: writes `.cargo/config.toml` for the project. See the warning below before using it.

## How it works

velocity sets environment variables for the Cargo process it starts:

- `RUSTC_WRAPPER=sccache` sends compilations through sccache.
- In dev mode, `RUSTC_WORKSPACE_WRAPPER` points at `velocity-passthrough`, so workspace crates skip the cache and keep incremental compilation.
- In full-cache mode, `SCCACHE_ALLOW_INCREMENTAL=cache` lets sccache cache workspace crates while incremental compilation stays on.
- Each sccache version gets its own server port, so an old server can't reject a new client.

velocity never overrides a value you set yourself, and it never touches `CARGO_INCREMENTAL`.

## Limitations

- **Edits in dev mode are as fast as plain Cargo, not faster.** Incremental compilation already handles them. The gain is in clean builds, which sccache serves from cache.
- **Cold builds are not faster.** The first build on a machine compiles everything, as plain Cargo does.
- **Full-cache mode makes edits slower.** Caching workspace crates means edits recompile through the cache, which costs more than incremental compilation.
- **Workspace crates through sccache depend on sccache passing through unknown compilers.** Dev mode runs `sccache velocity-passthrough rustc`. sccache is not documented to pass through a compiler it doesn't recognize. A test covers this with a stub wrapper, and another covers real sccache when it's installed.
- **`init` makes sccache required for every build of the project.** That includes plain `cargo build`. A machine without sccache, or without `velocity-passthrough`, gets build failures. `doctor` reports this. Remove `.cargo/config.toml` to undo it.
- **Caches are per machine.** A remote cache backend is not configured.
- **Some build scripts bypass the cache.** sccache wraps `rustc` only. C code compiled by build scripts is not cached.
- **Measured on few projects.** Results so far come from a small number of Rust projects on one CPU. Multi-core behavior is not measured.

## Benchmarking

`scripts/bench.sh` compares plain Cargo with velocity on a workspace you choose:

```bash
scripts/bench.sh <workspace-dir> <file-to-probe.rs> [runs]
```

It runs one build at a time, rotates the order of variants, and reports medians. It checks each build's exit code and restores the probed file afterward. Use at least three runs, because builds vary between runs on the same machine.

## Development

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
```

The crate forbids `unsafe` code. Shipped code does not use `unwrap`, `expect`, `panic!`, or `todo!`. Tests may use them, as set in `clippy.toml`.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.
