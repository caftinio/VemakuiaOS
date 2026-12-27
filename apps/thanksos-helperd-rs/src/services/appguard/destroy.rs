//! Closing existing connections (`SOCK_DESTROY`): when an app is newly blocked, and when the user
//! clicks "Close connection". Every target is re-checked by `(cookie, process start)` right before
//! the call, so a socket or pid that was reused in the meantime is never hit.

use super::abi::FwIdent;
use super::monitor::{Monitor, Owned};
use super::Guard;
use thanksos_common_rs::net::sockdiag::SockDiag;
use std::collections::BTreeSet;

/// Which sockets to close.
pub enum Target<'a> {
    /// Exact sockets: `(cookie, process start ticks)`.
    Exact(&'a [(u64, u64)]),
    /// Every connected socket of these executables (an app was just blocked).
    Idents(&'a BTreeSet<FwIdent>),
    /// Every connected socket of these users (a user rule was just blocked).
    Uids(&'a BTreeSet<u32>),
    /// Every connected socket the new rules would refuse now (host or port rules changed).
    Denied(&'a dyn Fn(&Owned) -> bool),
}

fn connected(o: &Owned) -> bool {
    o.row.dport != 0 && !(o.row.protocol == 6 && o.row.state == 10)
}

/// Pick the sockets that match. Listening and unconnected sockets are left alone: they carry no
/// connection, and the hooks stop their next `connect()`/`sendto()`.
pub fn select<'a>(all: &'a [Owned], target: &Target<'_>) -> Vec<&'a Owned> {
    all.iter()
        .filter(|o| match target {
            Target::Exact(list) => list.iter().any(|(c, st)| *c == o.row.cookie && *st == o.start),
            Target::Idents(keys) => connected(o) && o.ident.is_some_and(|k| keys.contains(&k)),
            Target::Uids(uids) => connected(o) && uids.contains(&o.row.uid),
            Target::Denied(refused) => connected(o) && refused(o),
        })
        .collect()
}

/// The user's own "Close connection": exactly these sockets. `only_uid` (a caller who is not an
/// administrator) limits it to that user's sockets: one of anybody else's refuses the whole
/// request before anything is closed.
pub fn close_exact(monitor: &Monitor, guard: &dyn Guard, list: &[(u64, u64)], only_uid: Option<u32>) -> Result<u32, String> {
    if let Some(uid) = only_uid {
        if foreign(&monitor.collect(guard, true), list, uid) {
            return Err("only an administrator can close connections of other users".into());
        }
    }
    close(monitor, guard, Target::Exact(list))
}

/// One of the listed sockets belongs to someone other than `uid`.
pub fn foreign(all: &[Owned], list: &[(u64, u64)], uid: u32) -> bool {
    select(all, &Target::Exact(list)).iter().any(|o| o.row.uid != uid)
}

/// Close the matching sockets; returns how many were closed.
pub fn close(monitor: &Monitor, guard: &dyn Guard, target: Target<'_>) -> Result<u32, String> {
    let nothing = match &target {
        Target::Exact(l) => l.is_empty(),
        Target::Idents(k) => k.is_empty(),
        Target::Uids(u) => u.is_empty(),
        Target::Denied(_) => false,
    };
    if nothing {
        return Ok(0);
    }
    let all = monitor.collect(guard, true);
    let picked = select(&all, &target);
    let mut diag = SockDiag::new();
    let mut closed = 0;
    let mut errors = Vec::new();
    for o in picked {
        match diag.destroy(&o.row) {
            Ok(()) => closed += 1,
            // Gone already: nothing to close.
            Err(e) if e.raw_os_error() == Some(libc::ENOENT) => {}
            Err(e) => errors.push(e.to_string()),
        }
    }
    if closed == 0 && !errors.is_empty() {
        errors.sort();
        errors.dedup();
        return Err(format!("the connections could not be closed: {}", errors.join("; ")));
    }
    Ok(closed)
}

#[cfg(test)]
#[path = "../../../tests/unit/src/services/appguard/destroy__tests.rs"]
mod tests;
