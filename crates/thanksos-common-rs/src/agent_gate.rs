//! Agent-session detection without vendor names in shipped binaries.
//!
//! THANKSOS admin apps turn read-only (and helpers refuse real mutations) when they run inside an
//! automated coding-agent session. Those sessions are recognised by a handful of well-known
//! environment-variable prefixes. Matching them by name would compile the vendor names into every
//! ELF, so the prefixes are stored only as `(length, FNV-1a 64)` pairs: a key matches when the
//! hash of its first `length` bytes equals the stored hash. The protection is identical; `strings`
//! on a release binary finds nothing.
//!
//! Neutral switches that need no hashing:
//! - [`READONLY_VAR`] (`THANKSOS_AGENT_READONLY`), non-empty and not `0`: agent session.
//! - `THANKSOS_AUTOMATION`, non-empty and not `0`: agent session (older name, still honoured).

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;

/// Neutral marker the local agent wrappers export.
pub const READONLY_VAR: &str = "THANKSOS_AGENT_READONLY";
/// Older neutral marker, still honoured.
pub const LEGACY_VAR: &str = "THANKSOS_AUTOMATION";

/// FNV-1a 64-bit hash (offset basis `0xcbf29ce484222325`, prime `0x100000001b3`).
pub const fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
        i += 1;
    }
    h
}

/// `(prefix length, FNV-1a 64 of the prefix)` for the agent-session env prefixes.
const AGENT_PREFIXES: [(usize, u64); 3] = [
    (6, 0x612c_8139_0b1a_1c37),
    (12, 0x648c_14b3_449a_e466),
    (4, 0x7988_2a8b_96be_1665),
];

/// `(prefix length, FNV-1a 64 of the prefix)` for vendor API-credential env prefixes whose
/// values must never be shown or logged (a superset of [`AGENT_PREFIXES`]).
const SECRET_PREFIXES: [(usize, u64); 7] = [
    (6, 0x612c_8139_0b1a_1c37),
    (12, 0x648c_14b3_449a_e466),
    (4, 0x7988_2a8b_96be_1665),
    (10, 0xb04b_35da_1879_c9e4),
    (10, 0x8879_37ce_7e7b_43d7),
    (13, 0x84ee_dcab_8764_1240),
    (7, 0xf903_081e_17fc_f194),
];

/// `(prefix length, FNV-1a 64 of the prefix)` for bare tool-family prefixes (no separator) that
/// several admin gates matched before; each one covers a whole tool family, including names
/// outside [`AGENT_PREFIXES`] / [`SECRET_PREFIXES`].
const FAMILY_PREFIXES: [(usize, u64); 3] = [
    (11, 0xe74b_96b3_515f_1b5d),
    (3, 0xfa25_a819_a06b_8bd8),
    (5, 0xb21d_1de7_d057_3664),
];

#[inline]
fn matches_any(key: &[u8], set: &[(usize, u64)]) -> bool {
    set.iter().any(|&(n, h)| key.len() >= n && fnv1a64(&key[..n]) == h)
}

/// True when an environment key carries one of the built-in agent-session prefixes
/// (regardless of its value).
#[inline]
pub fn is_agent_env_key(key: &[u8]) -> bool {
    matches_any(key, &AGENT_PREFIXES)
}

/// True when an environment key names a vendor credential or agent variable whose value must
/// be redacted in UIs and logs.
#[inline]
pub fn is_secret_env_key(key: &[u8]) -> bool {
    matches_any(key, &SECRET_PREFIXES)
}

/// True when an environment key starts with a bare tool-family prefix. Broader than
/// [`is_agent_env_key`]; gates that always matched whole families combine the two.
#[inline]
pub fn is_family_env_key(key: &[u8]) -> bool {
    matches_any(key, &FAMILY_PREFIXES)
}

/// True when one `KEY=value` pair marks an agent session: an agent prefix with a non-empty
/// value, or a neutral marker set to anything but empty / `0`.
pub fn is_agent_env_pair(key: &[u8], value: &[u8]) -> bool {
    if value.is_empty() {
        return false;
    }
    if key == READONLY_VAR.as_bytes() || key == LEGACY_VAR.as_bytes() {
        return value != b"0";
    }
    is_agent_env_key(key)
}

/// Like [`is_agent_env_pair`] but also honours extra plain prefixes (from `automation.txt`).
pub fn is_agent_env_pair_with(key: &[u8], value: &[u8], extra_prefixes: &[String]) -> bool {
    is_agent_env_pair(key, value)
        || (!value.is_empty() && extra_prefixes.iter().any(|p| !p.is_empty() && key.starts_with(p.as_bytes())))
}

/// True when a NUL-separated `/proc/<pid>/environ` block belongs to an agent session.
pub fn environ_blob_is_agent(blob: &[u8]) -> bool {
    environ_blob_is_agent_with(blob, &[])
}

/// [`environ_blob_is_agent`] plus extra plain prefixes.
pub fn environ_blob_is_agent_with(blob: &[u8], extra_prefixes: &[String]) -> bool {
    blob.split(|&b| b == 0).any(|pair| {
        let Some(eq) = pair.iter().position(|&b| b == b'=') else {
            return false;
        };
        is_agent_env_pair_with(&pair[..eq], &pair[eq + 1..], extra_prefixes)
    })
}

/// True when any pair of an environment iterator marks an agent session.
pub fn vars_are_agent<I, K, V>(vars: I) -> bool
where
    I: IntoIterator<Item = (K, V)>,
    K: AsRef<OsStr>,
    V: AsRef<OsStr>,
{
    vars.into_iter()
        .any(|(k, v)| is_agent_env_pair(k.as_ref().as_bytes(), v.as_ref().as_bytes()))
}

/// True when the current process runs inside an agent session.
pub fn current_env_is_agent() -> bool {
    vars_are_agent(std::env::vars_os())
}

/// Keys of the current environment that carry an agent prefix (to strip from child processes).
pub fn agent_env_keys() -> Vec<std::ffi::OsString> {
    std::env::vars_os()
        .map(|(k, _)| k)
        .filter(|k| is_agent_env_key(k.as_bytes()))
        .collect()
}

/// Remove every agent-prefixed variable from a child command's environment.
pub fn scrub_command(cmd: &mut std::process::Command) {
    for k in agent_env_keys() {
        cmd.env_remove(k);
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/agent_gate__tests.rs"]
mod tests;
