//! sccache server ports.
//!
//! Each sccache version gets its own server port. A server started by one
//! version rejects clients of another, so separate ports prevent that failure.

/// First port of the range used for sccache servers.
pub const PORT_BASE: u16 = 14000;
/// Number of ports in the range.
pub const PORT_RANGE: u64 = 1000;

/// A stable port for one sccache version, within `PORT_BASE..PORT_BASE + PORT_RANGE`.
///
/// The same version always maps to the same port across runs and Rust versions.
/// Different versions almost always map to different ports.
pub fn server_port(version: &str) -> u16 {
    // FNV-1a. Unlike `DefaultHasher`, its output is fixed across releases.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in version.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    let offset = u16::try_from(hash % PORT_RANGE).unwrap_or(0);
    PORT_BASE + offset
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_is_in_range() {
        for version in ["sccache 0.7.7", "sccache 0.21.0", "sccache 0.10.0", ""] {
            let port = server_port(version);
            assert!((PORT_BASE..PORT_BASE + 1000).contains(&port), "{port}");
        }
    }

    #[test]
    fn port_is_stable_for_a_version() {
        assert_eq!(server_port("sccache 0.7.7"), server_port("sccache 0.7.7"));
    }

    #[test]
    fn different_versions_get_different_ports() {
        assert_ne!(server_port("sccache 0.7.7"), server_port("sccache 0.21.0"));
    }
}
