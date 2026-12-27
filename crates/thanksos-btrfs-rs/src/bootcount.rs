//! The failed-start counter (the "boot guard").
//!
//! Only a start of a Linux system entry counts: GRUB's `recordfail` (called first by every Linux
//! entry of the distribution's menu) is extended to raise `thanksos_tries` in the ESP environment block.
//! Choosing Windows, the firmware setup or a snapshot entry (a trial) never counts, and neither does
//! a recovery-mode entry. `thanksos-snapshot boot-good` puts the counter back to `0` once the desktop is
//! up. Two counted starts in a row that never got that far make the next start pick the previous
//! working snapshot (as a read-only trial) by itself; that automatic choice is tagged
//! (`thanksos.snapshot.auto=1`) so a trial picked by hand can be told apart. `thanksos_next` is a one-time
//! choice (`BootOnce`): it names a trial entry inside the `thanksos-snapshots` submenu, is used only when
//! it is one of the entries this menu really has, and only after GRUB saved it as consumed. A promote
//! entry is never chosen automatically.
//!
//! [`grub_start`] and [`linux_start`] are the exact model of [`grub_script`]; the tests drive the
//! model and check that the script carries the same names and numbers, so the two cannot drift apart
//! silently.

use crate::grubenv::{Env, EnvError};

pub const TRIES: &str = "thanksos_tries";
pub const NEXT: &str = "thanksos_next";
/// Id of the menu entry that starts the previous working snapshot.
pub const PREV_ENTRY: &str = "thanksos-snap-prev";
/// Id of the submenu that holds every snapshot entry.
pub const SUBMENU: &str = "thanksos-snapshots";
/// Kernel parameter of a fallback the boot guard chose by itself (not by hand).
pub const AUTO_PARAM: &str = "thanksos.snapshot.auto=1";
/// Starts without a blessing before the fallback is taken (the fallback is taken at the next one).
pub const FALLBACK_AFTER: u32 = 2;
/// Seconds the menu stays visible after a start that did not finish.
pub const MENU_SECONDS: u32 = 10;

/// What the boot menu does at one start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    /// The normal default entry.
    Default,
    /// A one-time entry asked for with `BootOnce` (the full submenu path GRUB selects).
    OneShot(String),
    /// The previous working snapshot, picked because the last starts never finished.
    Fallback,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    pub choice: Choice,
    pub menu_visible: bool,
}

/// The counter as a number; anything that is not a small number counts as 0 (GRUB compares text).
pub fn tries(env: &Env) -> u32 {
    match env.get(TRIES) {
        Some("1") => 1,
        Some("2") => 2,
        _ => 0,
    }
}

/// The GRUB `default` value of a trial entry inside the snapshot submenu.
pub fn submenu_path(entry: &str) -> String {
    format!("{SUBMENU}>{entry}")
}

/// A one-time entry id: `thanksos-snap-<id>` or `thanksos-snap-<id>-k<n>`, plain characters only.
pub fn valid_entry(entry: &str) -> bool {
    entry.starts_with("thanksos-snap-")
        && entry != PREV_ENTRY
        && !entry.ends_with("-r")
        && entry.len() <= 64
        && entry.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// The menu choice at one start, before any entry runs. `has_prev` = the menu has a previous working
/// snapshot entry; `trials` = the trial entries the menu has (the only valid one-time choices);
/// `consumed` = GRUB could save the cleared one-time choice (else it is not used, so a failing
/// write can never replay it). Returns what is chosen and the block as GRUB leaves it.
pub fn grub_start(env: &Env, has_prev: bool, trials: &[String], consumed: bool) -> (Start, Env) {
    let mut after = env.clone();
    let t = tries(env);
    let next = env.get(NEXT).unwrap_or("").to_string();
    let start = if !next.is_empty() {
        let _ = after.set(NEXT, "");
        let ok = consumed && trials.contains(&next);
        if !consumed {
            after = env.clone();
        }
        let choice = if ok { Choice::OneShot(submenu_path(&next)) } else { Choice::Default };
        Start { choice, menu_visible: false }
    } else if t == FALLBACK_AFTER {
        let choice = if has_prev { Choice::Fallback } else { Choice::Default };
        Start { choice, menu_visible: true }
    } else if t == 1 {
        Start { choice: Choice::Default, menu_visible: true }
    } else {
        Start { choice: Choice::Default, menu_visible: false }
    };
    (start, after)
}

/// A Linux system entry (not recovery) starts: `recordfail` raises the counter.
pub fn linux_start(env: &Env) -> Env {
    let mut after = env.clone();
    let t = tries(env);
    let _ = after.set(TRIES, if t == 1 || t == 2 { "2" } else { "1" });
    after
}

/// This start reached a healthy desktop: the counter goes back to 0.
pub fn bless(env: &mut Env) -> Result<(), EnvError> {
    env.set(TRIES, "0")
}

/// The next start runs trial entry `entry` once.
pub fn boot_once(env: &mut Env, entry: &str) -> Result<(), EnvError> {
    if !valid_entry(entry) {
        return Err(EnvError::BadValue(entry.into()));
    }
    env.set(NEXT, entry)
}

/// After a promote (or "go back to the current system"): no counter, no one-time entry.
pub fn reset(env: &mut Env) -> Result<(), EnvError> {
    env.set(TRIES, "0")?;
    env.set(NEXT, "")
}

/// The GRUB script at the top of `thanksos-snapshots.cfg`. `esp_uuid` is the FAT volume id (`1A2B-3C4D`);
/// `trials` are the trial entry ids inside the snapshot submenu (anything else is filtered out);
/// `boot_env_writable` = GRUB can write its own `grubenv` in `/boot` (not on btrfs), so the
/// distribution's `recordfail` keeps saving there exactly as before.
pub fn grub_script(esp_uuid: &str, has_prev: bool, trials: &[String], boot_env_writable: bool) -> String {
    let esp: String = esp_uuid.chars().filter(|c| c.is_ascii_hexdigit() || *c == '-').take(16).collect();
    let fallback = if has_prev {
        format!(
            "  elif [ \"${TRIES}\" = \"{FALLBACK_AFTER}\" ]; then\n    set default=\"{PREV_ENTRY}\"; set fallback=\"0\"; set thanksos_auto=1; set timeout_style=menu; set timeout={MENU_SECONDS}\n"
        )
    } else {
        format!("  elif [ \"${TRIES}\" = \"{FALLBACK_AFTER}\" ]; then\n    set timeout_style=menu; set timeout={MENU_SECONDS}\n")
    };
    // The distribution's own recordfail, kept as it is (it saves only where GRUB can write).
    let save_recordfail = if boot_env_writable {
        "  if [ -n \"${have_grubenv}\" ]; then if [ -z \"${boot_once}\" ]; then save_env recordfail; fi; fi\n"
    } else {
        ""
    };
    let ids: Vec<&str> = trials.iter().map(String::as_str).filter(|e| valid_entry(e)).collect();
    // The cleared choice is saved first; only when that worked is it matched against the trial
    // entries this menu has (without any, it is only cleared).
    let once = if ids.is_empty() {
        format!("    save_env -f \"$thanksos_env\" {NEXT}\n")
    } else {
        format!(
            "    if save_env -f \"$thanksos_env\" {NEXT}; then\n\
             \x20     for thanksos_e in {}; do\n\
             \x20       if [ \"$thanksos_once\" = \"$thanksos_e\" ]; then set default=\"{SUBMENU}>$thanksos_e\"; fi\n\
             \x20     done\n\
             \x20   fi\n",
            ids.join(" ")
        )
    };
    format!(
        "set thanksos_auto=\n\
         search --no-floppy --fs-uuid --set=thanksos_esp {esp}\n\
         if [ -n \"$thanksos_esp\" -a -f \"($thanksos_esp)/EFI/thanksos/grubenv\" ]; then\n\
         \x20 set thanksos_env=\"($thanksos_esp)/EFI/thanksos/grubenv\"\n\
         \x20 load_env -f \"$thanksos_env\" {TRIES} {NEXT}\n\
         \x20 export thanksos_env\n\
         \x20 export {TRIES}\n\
         \x20 if [ -n \"${NEXT}\" ]; then\n\
         \x20   set thanksos_once=\"${NEXT}\"; set {NEXT}=\n\
         {once}\
         {fallback}\
         \x20 elif [ \"${TRIES}\" = \"1\" ]; then\n\
         \x20   set timeout_style=menu; set timeout={MENU_SECONDS}\n\
         \x20 fi\n\
         fi\n\
         function thanksos_count_start {{\n\
         \x20 if [ -z \"$thanksos_env\" ]; then return; fi\n\
         \x20 if regexp \"recovery\" \"$chosen\"; then return; fi\n\
         \x20 if [ \"${TRIES}\" = \"1\" -o \"${TRIES}\" = \"2\" ]; then set {TRIES}=2; else set {TRIES}=1; fi\n\
         \x20 save_env -f \"$thanksos_env\" {TRIES}\n\
         }}\n\
         function recordfail {{\n\
         \x20 set recordfail=1\n\
         {save_recordfail}\
         \x20 thanksos_count_start\n\
         }}\n"
    )
}

#[cfg(test)]
#[path = "../tests/unit/src/bootcount__tests.rs"]
mod tests;
