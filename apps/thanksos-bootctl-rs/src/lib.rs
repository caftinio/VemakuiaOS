//! ThanksOS boot manager library: everything `thanksos-bootctl` does, testable against fake roots.

pub mod assets;
pub mod config;
pub mod counter;
pub mod efivar;
pub mod fsx;
pub mod grub;
pub mod ops;
pub mod pe;
pub mod sdboot;
pub mod uki;

use std::sync::atomic::{AtomicU64, Ordering};

/// Kernel release strings we accept in paths, file names and boot scripts.
pub fn valid_kver(k: &str) -> bool {
    !k.is_empty()
        && k.len() <= 96
        && k.as_bytes()[0].is_ascii_alphanumeric()
        && k.bytes().all(|b| b.is_ascii_alphanumeric() || b"._+-~".contains(&b))
        // `thanksos-<kver>-full.efi` is the full-driver image: a release ending in -full would be
        // ambiguous with it
        && !k.ends_with("-full")
}

/// Distro-provided stock kernel flavour (Debian `-amd64` or `-generic`).
pub fn is_generic(kver: &str) -> bool {
    kver.ends_with("-amd64") || kver.ends_with("-generic")
}

/// Process-unique counter for temp names.
pub fn unique() -> u64 {
    static N: AtomicU64 = AtomicU64::new(0);
    N.fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
#[path = "../tests/unit/src/lib__tests.rs"]
mod tests;
