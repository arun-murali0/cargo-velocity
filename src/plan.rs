//! Decide which environment variables to set for one Cargo build.
//!
//! velocity uses sccache only. It sets no linker flags. Linking is left to
//! rustc, which uses its bundled `rust-lld` on x86_64 Linux.
//!
//! Rules:
//! - Never override a value the user already set.
//! - Set a variable only when sccache is installed.
//! - Never touch `CARGO_INCREMENTAL`, so incremental compilation stays on.

use crate::sccache;
use std::collections::BTreeMap;

/// How the compile cache is applied.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    /// Dependencies are cached. Workspace crates keep incremental compilation,
    /// so edit-and-rebuild stays as fast as plain Cargo.
    #[default]
    Dev,
    /// Workspace crates are cached too. Clean builds are faster, edits are slower.
    /// Intended for CI and fresh checkouts.
    FullCache,
}

/// Everything the planner needs to know. The caller gathers it.
#[derive(Debug, Clone, Default)]
pub struct Inputs {
    /// The environment velocity was launched with.
    pub existing_env: BTreeMap<String, String>,
    /// Whether `sccache` is on PATH.
    pub sccache_installed: bool,
    /// Dev or full-cache mode.
    pub mode: Mode,
    /// Installed sccache version, such as `sccache 0.21.0`.
    pub sccache_version: Option<String>,
    /// Path to the `velocity-passthrough` binary, if it was found.
    pub passthrough: Option<String>,
    /// `--velocity-lean-debug`: ask for line-table debug info in dev builds.
    pub lean_debug: bool,
    /// Contents of the `Cargo.toml` files that apply to this build.
    pub manifest_sources: Vec<String>,
}

/// What velocity asks Cargo to do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// Environment variables to set for the Cargo process.
    pub env: BTreeMap<String, String>,
    /// Messages for the user, printed to stderr.
    pub notes: Vec<String>,
}

impl Plan {
    fn note(&mut self, message: impl Into<String>) {
        self.notes.push(message.into());
    }

    fn set_unless(
        &mut self,
        existing: &BTreeMap<String, String>,
        key: &str,
        value: impl Into<String>,
    ) {
        if !existing.contains_key(key) {
            self.env.insert(key.to_string(), value.into());
        }
    }
}

/// Strip the `velocity` name that Cargo passes when running `cargo velocity`.
pub fn cargo_args(mut raw: Vec<String>) -> Vec<String> {
    if raw.first().map(String::as_str) == Some("velocity") {
        raw.remove(0);
    }
    raw
}

/// Compute the plan for one build.
pub fn plan(inputs: &Inputs) -> Plan {
    let mut plan = Plan::default();
    let existing = &inputs.existing_env;

    if existing.contains_key("RUSTC_WRAPPER") {
        plan.note("RUSTC_WRAPPER is already set; leaving it alone");
        return plan;
    }
    if !inputs.sccache_installed {
        plan.note("sccache not found; no compile cache");
        return plan;
    }

    plan.env.insert("RUSTC_WRAPPER".into(), "sccache".into());
    match inputs.mode {
        // "cache" lets sccache cache crates built with incremental compilation,
        // which is every workspace crate. Incremental stays on.
        Mode::FullCache => plan.set_unless(existing, "SCCACHE_ALLOW_INCREMENTAL", "cache"),
        Mode::Dev => plan_workspace_wrapper(inputs, &mut plan),
    }
    if let Some(version) = &inputs.sccache_version {
        let port = sccache::server_port(version);
        plan.set_unless(existing, "SCCACHE_SERVER_PORT", port.to_string());
    }
    plan_lean_debug(inputs, &mut plan);
    plan
}

/// Opt-in: line-table debug info makes dev links smaller and faster. Full debug
/// info stays the default, because debuggers need it for local variables. A
/// setting the user already made, in the environment or a manifest, is kept.
fn plan_lean_debug(inputs: &Inputs, plan: &mut Plan) {
    if !inputs.lean_debug {
        return;
    }
    if inputs.existing_env.contains_key("CARGO_PROFILE_DEV_DEBUG") {
        plan.note("CARGO_PROFILE_DEV_DEBUG is already set; leaving it alone");
    } else if inputs
        .manifest_sources
        .iter()
        .any(|m| crate::inspect::sets_dev_debug(m))
    {
        plan.note("a Cargo.toml already sets dev debug info; leaving it alone");
    } else {
        plan.env
            .insert("CARGO_PROFILE_DEV_DEBUG".into(), "line-tables-only".into());
    }
}

/// Dev mode: workspace crates bypass sccache, so rustc's incremental
/// compilation still applies to them. Dependencies still come from the cache.
fn plan_workspace_wrapper(inputs: &Inputs, plan: &mut Plan) {
    if inputs.existing_env.contains_key("RUSTC_WORKSPACE_WRAPPER") {
        plan.note("RUSTC_WORKSPACE_WRAPPER is already set; leaving it alone");
        return;
    }
    match &inputs.passthrough {
        Some(path) => {
            plan.env
                .insert("RUSTC_WORKSPACE_WRAPPER".into(), path.clone());
        }
        None => plan.note("velocity-passthrough not found; workspace crates use the cache"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs(pairs: &[(&str, &str)]) -> Inputs {
        Inputs {
            existing_env: pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            sccache_installed: true,
            passthrough: Some("/opt/velocity-passthrough".into()),
            ..Inputs::default()
        }
    }

    #[test]
    fn cargo_args_strips_the_subcommand_name() {
        let raw = vec!["velocity".into(), "build".into(), "--release".into()];
        assert_eq!(cargo_args(raw), vec!["build", "--release"]);
        assert_eq!(cargo_args(vec!["check".into()]), vec!["check"]);
    }

    #[test]
    fn without_sccache_nothing_is_set() {
        let mut i = inputs(&[]);
        i.sccache_installed = false;
        let p = plan(&i);
        assert!(p.env.is_empty());
        assert!(p.notes.iter().any(|n| n.contains("sccache not found")));
    }

    #[test]
    fn dev_mode_routes_workspace_crates_around_sccache() {
        let p = plan(&inputs(&[]));
        assert_eq!(p.env["RUSTC_WRAPPER"], "sccache");
        assert_eq!(
            p.env["RUSTC_WORKSPACE_WRAPPER"],
            "/opt/velocity-passthrough"
        );
        assert!(!p.env.contains_key("SCCACHE_ALLOW_INCREMENTAL"));
    }

    #[test]
    fn full_cache_mode_caches_workspace_crates() {
        let mut i = inputs(&[]);
        i.mode = Mode::FullCache;
        let p = plan(&i);
        assert_eq!(p.env["SCCACHE_ALLOW_INCREMENTAL"], "cache");
        assert!(!p.env.contains_key("RUSTC_WORKSPACE_WRAPPER"));
    }

    #[test]
    fn dev_mode_without_passthrough_says_so() {
        let mut i = inputs(&[]);
        i.passthrough = None;
        let p = plan(&i);
        assert_eq!(p.env["RUSTC_WRAPPER"], "sccache");
        assert!(!p.env.contains_key("RUSTC_WORKSPACE_WRAPPER"));
        assert!(
            p.notes
                .iter()
                .any(|n| n.contains("velocity-passthrough not found"))
        );
    }

    #[test]
    fn user_rustc_wrapper_is_kept() {
        let p = plan(&inputs(&[("RUSTC_WRAPPER", "/opt/mine")]));
        assert!(!p.env.contains_key("RUSTC_WRAPPER"));
    }

    #[test]
    fn user_workspace_wrapper_is_kept() {
        let p = plan(&inputs(&[("RUSTC_WORKSPACE_WRAPPER", "/mine")]));
        assert!(!p.env.contains_key("RUSTC_WORKSPACE_WRAPPER"));
    }

    #[test]
    fn user_incremental_setting_for_sccache_is_kept() {
        let mut i = inputs(&[("SCCACHE_ALLOW_INCREMENTAL", "1")]);
        i.mode = Mode::FullCache;
        assert!(!plan(&i).env.contains_key("SCCACHE_ALLOW_INCREMENTAL"));
    }

    #[test]
    fn server_port_follows_the_sccache_version() {
        let mut i = inputs(&[]);
        i.sccache_version = Some("sccache 0.21.0".into());
        let p = plan(&i);
        let port: u16 = p.env["SCCACHE_SERVER_PORT"].parse().unwrap_or(0);
        assert_eq!(port, sccache::server_port("sccache 0.21.0"));
    }

    #[test]
    fn user_server_port_is_kept() {
        let mut i = inputs(&[("SCCACHE_SERVER_PORT", "9999")]);
        i.sccache_version = Some("sccache 0.21.0".into());
        assert!(!plan(&i).env.contains_key("SCCACHE_SERVER_PORT"));
    }

    #[test]
    fn lean_debug_is_off_by_default() {
        let p = plan(&inputs(&[]));
        assert!(!p.env.contains_key("CARGO_PROFILE_DEV_DEBUG"));
    }

    #[test]
    fn lean_debug_sets_line_tables_when_asked() {
        let mut i = inputs(&[]);
        i.lean_debug = true;
        assert_eq!(plan(&i).env["CARGO_PROFILE_DEV_DEBUG"], "line-tables-only");
    }

    #[test]
    fn lean_debug_respects_environment_and_manifest_settings() {
        let mut i = inputs(&[("CARGO_PROFILE_DEV_DEBUG", "2")]);
        i.lean_debug = true;
        assert!(!plan(&i).env.contains_key("CARGO_PROFILE_DEV_DEBUG"));

        let mut j = inputs(&[]);
        j.lean_debug = true;
        j.manifest_sources = vec!["[profile.dev]\ndebug = 2\n".into()];
        assert!(!plan(&j).env.contains_key("CARGO_PROFILE_DEV_DEBUG"));
    }

    #[test]
    fn no_linker_or_codegen_settings_are_ever_set() {
        let p = plan(&inputs(&[]));
        for key in [
            "RUSTFLAGS",
            "CARGO_INCREMENTAL",
            "CARGO_PROFILE_DEV_CODEGEN_UNITS",
        ] {
            assert!(!p.env.contains_key(key), "{key} must not be set");
        }
        assert!(!p.env.values().any(|v| v.contains("fuse-ld")));
    }
}
