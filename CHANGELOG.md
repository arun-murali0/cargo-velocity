# Changelog

## 0.1.0

First release.

- `cargo velocity <cargo-subcommand>` runs Cargo with the velocity plan.
- Dev mode (default): sccache caches dependencies, and workspace crates keep
  rustc's incremental compilation.
- `--velocity-full-cache`: sccache also caches workspace crates. For CI and
  fresh checkouts.
- `--velocity-lean-debug`: opt-in line-table debug info for dev builds.
- `--velocity-explain`: print the plan without running Cargo.
- `cargo velocity doctor`: reports tools, sccache server and cache statistics,
  binary version match, project config, and conflicting environment variables.
- `cargo velocity setup`: installs sccache after confirmation.
- `cargo velocity init`: writes a project `.cargo/config.toml` for dev mode.
- Linking uses rustc's bundled lld. velocity sets no linker flags.
- `velocity-passthrough`: the workspace rustc wrapper used in dev mode.
- `scripts/bench.sh`: sequential benchmark with median reporting.
