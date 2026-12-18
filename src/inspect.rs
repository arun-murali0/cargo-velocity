//! Pure helpers for `cargo velocity doctor`: read tool output and find problems.
//! Nothing here runs a process or touches the filesystem.

use std::collections::BTreeMap;

/// sccache counters, as printed by `sccache --show-stats`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CacheStats {
    /// Compiles served from the cache.
    pub hits: u64,
    /// Cacheable compiles that were not in the cache.
    pub misses: u64,
    /// Compiles sccache cannot cache, such as binaries and build scripts.
    pub non_cacheable: u64,
}

impl CacheStats {
    /// Hits as a percentage of cacheable compiles. `None` if there were none.
    pub fn hit_rate(&self) -> Option<f64> {
        let total = self.hits + self.misses;
        (total > 0).then(|| self.hits as f64 * 100.0 / total as f64)
    }
}

/// Parse the counters from `sccache --show-stats` output.
///
/// Lines such as `Cache hits rate` or `Cache hits (Rust)` are skipped, because
/// their value is not a bare integer.
pub fn parse_stats(text: &str) -> CacheStats {
    let mut stats = CacheStats::default();
    for line in text.lines() {
        let line = line.trim();
        if let Some(n) = number_after(line, "Cache hits") {
            stats.hits = n;
        } else if let Some(n) = number_after(line, "Cache misses") {
            stats.misses = n;
        } else if let Some(n) = number_after(line, "Non-cacheable calls") {
            stats.non_cacheable = n;
        }
    }
    stats
}

fn number_after(line: &str, label: &str) -> Option<u64> {
    line.strip_prefix(label)?.trim().parse().ok()
}

/// Problems a user's environment can cause, given the variables they set.
///
/// `SCCACHE_*` and velocity's own variables are not reported. Only the variables
/// that override or disable what velocity sets are.
pub fn env_conflicts(env: &BTreeMap<String, String>) -> Vec<String> {
    let mut found = Vec::new();

    for key in ["RUSTC_WRAPPER", "CARGO_BUILD_RUSTC_WRAPPER"] {
        if let Some(value) = env.get(key).filter(|v| v.as_str() != "sccache") {
            found.push(format!("{key}={value} replaces velocity's sccache wrapper"));
        }
    }
    for key in [
        "RUSTC_WORKSPACE_WRAPPER",
        "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER",
    ] {
        if env.contains_key(key) {
            found.push(format!(
                "{key} is set; dev mode cannot route workspace crates"
            ));
        }
    }
    if env.contains_key("RUSTFLAGS") {
        found.push("RUSTFLAGS is set; it replaces rustflags from .cargo/config.toml".into());
    }
    if let Some(value) = env.get("CARGO_INCREMENTAL") {
        found.push(match value.as_str() {
            "1" => "CARGO_INCREMENTAL=1 makes sccache refuse to run".into(),
            other => format!("CARGO_INCREMENTAL={other} changes incremental compilation"),
        });
    }
    found
}

/// Whether a manifest sets the debug info of the dev profile, either as a
/// `[profile.dev]` table or as a dotted `profile.dev.debug` key.
pub fn sets_dev_debug(manifest: &str) -> bool {
    let mut in_dev_profile = false;
    for raw in manifest.lines() {
        let line = raw.trim();
        if let Some(header) = line.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
            in_dev_profile = header.trim() == "profile.dev";
            continue;
        }
        let Some((key, _)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key == "profile.dev.debug" || (in_dev_profile && key == "debug") {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hits_misses_and_non_cacheable() {
        let text = "Cache hits                            12\n\
                    Cache hits (Rust)                    12\n\
                    Cache hits rate                   100.00 %\n\
                    Cache misses                          3\n\
                    Non-cacheable calls                  13\n";
        let stats = parse_stats(text);
        assert_eq!(stats.hits, 12);
        assert_eq!(stats.misses, 3);
        assert_eq!(stats.non_cacheable, 13);
    }

    #[test]
    fn hit_rate_is_a_percentage_of_cacheable_calls() {
        let stats = CacheStats {
            hits: 3,
            misses: 1,
            non_cacheable: 0,
        };
        assert_eq!(stats.hit_rate(), Some(75.0));
        assert_eq!(CacheStats::default().hit_rate(), None);
    }

    #[test]
    fn detects_dev_debug_settings_in_a_manifest() {
        assert!(sets_dev_debug("[profile.dev]\ndebug = 2\n"));
        assert!(sets_dev_debug("profile.dev.debug = \"line-tables-only\"\n"));
        assert!(!sets_dev_debug("[profile.release]\ndebug = 2\n"));
        assert!(!sets_dev_debug("[package]\nname = \"x\"\n"));
    }

    #[test]
    fn empty_output_gives_zero_stats() {
        assert_eq!(parse_stats(""), CacheStats::default());
    }

    #[test]
    fn reports_wrapper_override_but_not_velocity_own_value() {
        let mine: BTreeMap<String, String> =
            [("RUSTC_WRAPPER".to_string(), "sccache".to_string())].into();
        assert!(env_conflicts(&mine).is_empty());

        let other: BTreeMap<String, String> =
            [("RUSTC_WRAPPER".to_string(), "/opt/other".to_string())].into();
        assert_eq!(env_conflicts(&other).len(), 1);
    }

    #[test]
    fn reports_rustflags_and_incremental_settings() {
        let env: BTreeMap<String, String> = [
            ("RUSTFLAGS".to_string(), "-C target-cpu=native".to_string()),
            ("CARGO_INCREMENTAL".to_string(), "1".to_string()),
        ]
        .into();
        let found = env_conflicts(&env);
        assert!(found.iter().any(|m| m.contains("RUSTFLAGS")));
        assert!(found.iter().any(|m| m.contains("refuse")));
    }
}
