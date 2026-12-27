//! Global hotkeys: accelerator parser, `hotkeys.json`, the importer for old shortcut files and
//! the passive `XGrabKey` engine.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use thanksos_common_rs::{config as store, paths, session};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, GrabMode, KeyPressEvent, ModMask, Window};
use x11rb::rust_connection::RustConnection;

use crate::keysyms::keysym_from_name;
use crate::rawkeys::RawKeys;

pub const MOD_SHIFT: u8 = 1;
pub const MOD_CTRL: u8 = 1 << 1;
pub const MOD_ALT: u8 = 1 << 2;
pub const MOD_SUPER: u8 = 1 << 3;
pub const MOD_META: u8 = 1 << 4;
pub const MOD_HYPER: u8 = 1 << 5;

const XK_NUM_LOCK: u32 = 0xff7f;
const XK_SCROLL_LOCK: u32 = 0xff14;
const XK_DELETE: u32 = 0xffff;
const XK_KP_DELETE: u32 = 0xff9f;
/// What Ctrl+Alt+Del runs, whatever `hotkeys.json` says.
const SECURITY_COMMAND: [&str; 2] = ["thanksos-cad", "--show"];
/// Hotkeys that work over fullscreen programs without `"raw": true`.
///
/// The screen snip key is one of them: snipping an open popup (combobox dropdown, context menu)
/// is the point, and such a popup holds an active keyboard grab that blocks every passive grab, so
/// the first press used to vanish into the popup.
const DEFAULT_RAW: &[&str] = &[
    "<Primary><Shift>Escape",
    "<Super><Shift>s",
    "<Super>l",
    "<Alt>z",
    "XF86AudioRaiseVolume",
    "XF86AudioLowerVolume",
    "XF86AudioMute",
    "XF86MonBrightnessUp",
    "XF86MonBrightnessDown",
    "XF86KbdBrightnessUp",
    "XF86KbdBrightnessDown",
    "XF86AudioPlay",
    "XF86AudioPause",
    "XF86AudioStop",
    "XF86AudioNext",
    "XF86AudioPrev",
    "XF86TouchpadToggle",
    "XF86RFKill",
    "XF86Display",
    "Menu",
    "<Alt>grave",
    "<Alt>comma",
    "<Alt>q",
    "<Alt>Pause",
];
const MODIFIER_NAMES: &[(u8, &str)] = &[
    (MOD_CTRL, "<Primary>"),
    (MOD_SHIFT, "<Shift>"),
    (MOD_ALT, "<Alt>"),
    (MOD_SUPER, "<Super>"),
    (MOD_META, "<Meta>"),
    (MOD_HYPER, "<Hyper>"),
];

/// A parsed accelerator such as `<Primary><Alt>Delete`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Accel {
    /// `MOD_*` bits.
    pub mods: u8,
    /// Fixed `Mod1..Mod5` bits written literally in the accelerator.
    pub raw_mods: u16,
    pub keysym: u32,
    pub key: String,
}

impl Accel {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut rest = text.trim();
        let (mut mods, mut raw_mods) = (0u8, 0u16);
        while let Some(open) = rest.strip_prefix('<') {
            // A bare "<" is the key itself.
            let Some((name, tail)) = open.split_once('>') else { break };
            match name.to_ascii_lowercase().as_str() {
                "primary" | "control" | "ctrl" | "ctl" => mods |= MOD_CTRL,
                "shift" | "shft" => mods |= MOD_SHIFT,
                "alt" => mods |= MOD_ALT,
                "super" => mods |= MOD_SUPER,
                "meta" => mods |= MOD_META,
                "hyper" => mods |= MOD_HYPER,
                "mod1" => raw_mods |= 1 << 3,
                "mod2" => raw_mods |= 1 << 4,
                "mod3" => raw_mods |= 1 << 5,
                "mod4" => raw_mods |= 1 << 6,
                "mod5" => raw_mods |= 1 << 7,
                _ => return Err(format!("unknown modifier <{name}> in {text:?}")),
            }
            rest = tail;
        }
        if rest.is_empty() {
            return Err(format!("no key in {text:?}"));
        }
        let mut keysym = keysym_from_name(rest).ok_or_else(|| format!("unknown key {rest:?}"))?;
        // Letters are grabbed by their unshifted keysym: <Super>S and <Super>s are the same key.
        if (0x41..=0x5a).contains(&keysym) {
            keysym += 0x20;
        }
        let key = if (0x61..=0x7a).contains(&keysym) {
            char::from(keysym as u8).to_string()
        } else {
            rest.to_string()
        };
        Ok(Self { mods, raw_mods, keysym, key })
    }

    /// Text form with the modifiers in a fixed order.
    pub fn canonical(&self) -> String {
        let mut out = String::new();
        for (bit, name) in MODIFIER_NAMES {
            if self.mods & bit != 0 {
                out.push_str(name);
            }
        }
        for n in 1..=5 {
            if self.raw_mods & (1 << (n + 2)) != 0 {
                out.push_str(&format!("<Mod{n}>"));
            }
        }
        out.push_str(&self.key);
        out
    }

    pub fn same_combo(&self, other: &Self) -> bool {
        (self.mods, self.raw_mods, self.keysym) == (other.mods, other.raw_mods, other.keysym)
    }

    /// Ctrl+Alt+Del in any spelling: the keypad's Delete, Alt as Meta or Mod1, lock keys on top.
    pub fn is_security_chord(&self) -> bool {
        let alt = u16::from(ModMask::M1);
        let real = self.raw_mods & !u16::from(ModMask::M2 | ModMask::M3);
        matches!(self.keysym, XK_DELETE | XK_KP_DELETE)
            && self.mods & MOD_CTRL != 0
            && self.mods & !(MOD_CTRL | MOD_ALT | MOD_META) == 0
            && real & !alt == 0
            && (self.mods & (MOD_ALT | MOD_META) != 0 || real == alt)
    }

    /// A modifier on its own would swallow every combination that starts with it.
    fn is_lone_modifier(&self) -> bool {
        (0xffe1..=0xffee).contains(&self.keysym) && !(0xffe5..=0xffe6).contains(&self.keysym)
    }

    /// Keys where holding the key down should repeat the command.
    fn repeats(&self) -> bool {
        matches!(
            self.key.as_str(),
            "XF86AudioRaiseVolume" | "XF86AudioLowerVolume" | "XF86MonBrightnessUp"
                | "XF86MonBrightnessDown" | "XF86KbdBrightnessUp" | "XF86KbdBrightnessDown"
        )
    }
}

fn yes() -> bool {
    true
}

/// One entry of `hotkeys.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hotkey {
    pub accel: String,
    pub command: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub comment: String,
    /// Also works while a fullscreen program holds the keyboard. [`is_default_raw`] ones always do.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub raw: bool,
}

impl Hotkey {
    pub fn new(accel: &str, command: &str, comment: &str) -> Self {
        Self {
            accel: accel.into(),
            command: command.into(),
            enabled: true,
            comment: comment.into(),
            raw: false,
        }
    }
}

/// Keys of the system that have to work over every game.
pub fn is_default_raw(accel: &Accel) -> bool {
    DEFAULT_RAW.iter().any(|a| Accel::parse(a).is_ok_and(|a| a.same_combo(accel)))
}

/// Used in memory while there is no `hotkeys.json`.
pub fn default_hotkeys() -> Vec<Hotkey> {
    [
        ("<Super>l", "loginctl lock-session", "Lock"),
        ("<Primary>Escape", "thanksos-startmenu", "Start menu"),
        ("<Primary><Shift>Escape", "thanksos-taskmgr --show", "Task manager"),
        ("<Super>e", "thanksos-explorer", "Files"),
        ("<Super>s", "thanksos-search", "Search"),
        ("<Super>v", "thanksos-clipboard", "Clipboard history"),
        ("<Super>x", "thanksos-taskbar --winx", "Power menu"),
        ("<Super>i", "thanksos-settings", "Settings"),
        ("<Super>period", "thanksos-clipboard --emoji", "Emoji picker"),
        ("<Super>semicolon", "thanksos-clipboard --emoji", "Emoji picker"),
        ("<Primary><Alt>t", "thanksos-terminal", "Terminal"),
        ("XF86AudioRaiseVolume", "thanksos-osd volume up", "Volume up"),
        ("XF86AudioLowerVolume", "thanksos-osd volume down", "Volume down"),
        ("XF86AudioMute", "thanksos-osd volume mute", "Mute"),
        ("XF86MonBrightnessUp", "thanksos-osd brightness up", "Brightness up"),
        ("XF86MonBrightnessDown", "thanksos-osd brightness down", "Brightness down"),
        ("XF86KbdBrightnessUp", "thanksos-osd kbd-brightness up", "Keyboard brightness up"),
        ("XF86KbdBrightnessDown", "thanksos-osd kbd-brightness down", "Keyboard brightness down"),
        ("XF86AudioPlay", "thanksos-osd media play", "Play / pause"),
        ("XF86AudioPause", "thanksos-osd media pause", "Pause"),
        ("XF86AudioStop", "thanksos-osd media stop", "Stop"),
        ("XF86AudioNext", "thanksos-osd media next", "Next track"),
        ("XF86AudioPrev", "thanksos-osd media prev", "Previous track"),
        ("XF86TouchpadToggle", "thanksos-osd touchpad toggle", "Toggle touchpad"),
        ("XF86TouchpadOn", "thanksos-osd touchpad on", "Touchpad on"),
        ("XF86TouchpadOff", "thanksos-osd touchpad off", "Touchpad off"),
        ("XF86RFKill", "thanksos-osd airplane key", "Airplane mode"),
        ("<Super><Shift>s", "thanksos-snip", "Screen snip"),
        // The guarded shutdown: a 5 s notice with Cancel focused, one instance at a time.
        ("<Alt>Pause", "thanksos-power --countdown", "Shut down with notice"),
    ]
    .iter()
    .map(|(a, c, n)| Hotkey::new(a, c, n))
    .collect()
}

/// The packaged hotkey list a new account starts with.
pub const SKEL_HOTKEYS: &str = "/etc/skel/.config/thanksos/session/hotkeys.json";

/// How `hotkeys.json` read for use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyList {
    pub list: Vec<Hotkey>,
    /// Set when the file could not be used and the defaults stand in for it.
    pub problem: Option<String>,
}

/// Where a broken `hotkeys.json` is kept.
pub fn bad_copy_path(path: &Path) -> std::path::PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".bad");
    path.with_file_name(name)
}

/// Parse a hotkey list; a list where not one entry has a usable key combination is as broken
/// as a cut-off file (every key off is the `"hotkeys": false` flag, never such a list).
fn parse_hotkey_list(bytes: &[u8]) -> Result<Vec<Hotkey>, String> {
    let list: Vec<Hotkey> = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if !list.is_empty() && !list.iter().any(|h| Accel::parse(&h.accel).is_ok()) {
        return Err("no entry has a usable key combination".into());
    }
    Ok(list)
}

/// What a broken or unreadable `hotkeys.json` falls back to: the packaged list at `skel` when it
/// is usable, else the built-in one.
pub fn fallback_hotkeys(skel: &Path) -> Vec<Hotkey> {
    fs::read(skel)
        .ok()
        .and_then(|b| parse_hotkey_list(&b).ok())
        .filter(|l| !l.is_empty())
        .unwrap_or_else(default_hotkeys)
}

/// Read `hotkeys.json` for use; never fails and never changes anything. Missing or `[]` gives
/// the built-in list (see [`effective_hotkeys`]); a broken or unreadable file gives the defaults
/// plus the reason, so no reader ever ends up with zero hotkeys.
pub fn read_for_use(path: &Path, skel: &Path) -> HotkeyList {
    let problem = match fs::read(path) {
        Ok(bytes) => match parse_hotkey_list(&bytes) {
            Ok(list) => {
                return HotkeyList {
                    list: effective_hotkeys(Some(list)),
                    problem: None,
                }
            }
            Err(e) => format!("{} is broken ({e}); the default hotkeys are in use", path.display()),
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return HotkeyList {
                list: default_hotkeys(),
                problem: None,
            }
        }
        Err(e) => format!("{} cannot be read ({e}); the default hotkeys are in use", path.display()),
    };
    HotkeyList {
        list: fallback_hotkeys(skel),
        problem: Some(problem),
    }
}

/// Move a broken `hotkeys.json` aside to `hotkeys.json.bad` (an older copy there is replaced)
/// and put the defaults in its place, so every key works again at once. The file is re-read
/// right before it is moved: one that is fine by now (a save that just finished) is kept.
/// Never fails: a read-only folder leaves the file where it is and the defaults still apply.
pub fn recover_broken(path: &Path, skel: &Path) -> HotkeyList {
    let read = read_for_use(path, skel);
    let Some(why) = read.problem else { return read };
    let bad = bad_copy_path(path);
    let moved = if fs::read(path).is_err() {
        Err("the file cannot be read".to_string())
    } else {
        fs::rename(path, &bad).map_err(|e| e.to_string())
    };
    let note = match moved {
        Ok(()) => match save_hotkeys(path, &read.list) {
            Ok(()) => format!("{why}; the broken file is kept as {} and the defaults were restored", bad.display()),
            Err(e) => format!("{why}; the broken file is kept as {} (defaults not saved: {e})", bad.display()),
        },
        Err(e) => format!("{why}; the file was left in place ({e})"),
    };
    HotkeyList {
        list: read.list,
        problem: Some(note),
    }
}

/// Notices for the hotkey list: a broken file in use right now, or a broken file that was
/// replaced by the defaults and still waits in `hotkeys.json.bad` (delete it to dismiss).
pub fn hotkey_notices(path: &Path, skel: &Path) -> Vec<String> {
    let mut out: Vec<String> = read_for_use(path, skel).problem.into_iter().collect();
    let bad = bad_copy_path(path);
    if bad.exists() {
        out.push(format!(
            "a broken hotkey list was replaced by the defaults; it is kept as {} (delete it to dismiss this notice)",
            bad.display()
        ));
    }
    out
}

/// The list to grab for what [`load_hotkeys`] read: a missing `hotkeys.json` and an empty `[]`
/// both mean the built-in defaults. Turning every hotkey off is the `"hotkeys": false` flag, and a
/// single hotkey is switched off with `"enabled": false`; an empty file never means "none".
pub fn effective_hotkeys(loaded: Option<Vec<Hotkey>>) -> Vec<Hotkey> {
    loaded.filter(|v| !v.is_empty()).unwrap_or_else(default_hotkeys)
}

/// Read `hotkeys.json`. `Ok(None)` when the file does not exist.
pub fn load_hotkeys(path: &Path) -> Result<Option<Vec<Hotkey>>, String> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .map(Some)
            .map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

pub fn save_hotkeys(path: &Path, list: &[Hotkey]) -> Result<(), String> {
    let mut text = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    text.push('\n');
    store::atomic_write_text(path, &text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Split a command line into arguments (quotes and backslashes as in a shell, nothing is ever
/// evaluated). A leading `~/` becomes the home folder.
pub fn split_command(line: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur: Option<String> = None;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => out.extend(cur.take()),
            '\'' => {
                let word = cur.get_or_insert_with(String::new);
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => word.push(c),
                        None => return Err("unclosed ' in the command".into()),
                    }
                }
            }
            '"' => {
                let word = cur.get_or_insert_with(String::new);
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(c @ ('"' | '\\' | '$' | '`')) => word.push(c),
                            Some(c) => word.extend(['\\', c]),
                            None => return Err("unclosed \" in the command".into()),
                        },
                        Some(c) => word.push(c),
                        None => return Err("unclosed \" in the command".into()),
                    }
                }
            }
            '\\' => match chars.next() {
                Some(c) => cur.get_or_insert_with(String::new).push(c),
                None => return Err("the command ends with a backslash".into()),
            },
            '~' if cur.is_none() && matches!(chars.peek(), Some('/')) => {
                cur = Some(paths::home_dir().to_string_lossy().into_owned());
            }
            c => cur.get_or_insert_with(String::new).push(c),
        }
    }
    out.extend(cur);
    match out.first() {
        Some(p) if !p.is_empty() => Ok(out),
        _ => Err("empty command".into()),
    }
}

/// Whether `command` opens the security screen.
pub fn is_security_command(command: &str) -> bool {
    split_command(command).is_ok_and(|argv| {
        argv[0].rsplit('/').next() == Some(SECURITY_COMMAND[0]) && argv[1..] == SECURITY_COMMAND[1..]
    })
}

/// Commands that may run while the session is locked: they only lock it or show the security
/// page, which enforces the lock itself.
pub fn allowed_while_locked(argv: &[String]) -> bool {
    let Some(program) = argv.first() else { return false };
    let base = program.rsplit('/').next().unwrap_or(program);
    let args: Vec<&str> = argv[1..].iter().map(String::as_str).collect();
    matches!(
        (base, args.as_slice()),
        ("thanksos-lockscreen", ["--lock"]) | ("loginctl", ["lock-session"])
    )
}

// ------------------------------------------------------------------ import of old shortcuts

/// What [`import_legacy_xfce_shortcuts`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub hotkeys: Vec<Hotkey>,
    /// Window manager actions (`accel`, `action`): they belong to the window manager.
    pub window_manager: Vec<(String, String)>,
    /// Entries that could not be used, with the reason.
    pub skipped: Vec<(String, String)>,
}

fn xml_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        let Some(end) = rest.find(';') else { break };
        let name = &rest[1..end];
        let ch = match name {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => name.strip_prefix('#').and_then(|n| {
                n.strip_prefix(['x', 'X'])
                    .map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok())
                    .and_then(char::from_u32)
            }),
        };
        match ch {
            Some(c) => out.push(c),
            None => out.push_str(&rest[..=end]),
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Attributes of a start tag body (`property name="x" type='y'`).
fn xml_attr(tag: &str, wanted: &str) -> Option<String> {
    let mut rest = tag.split_once(char::is_whitespace)?.1;
    while let Some((name, after)) = rest.split_once('=') {
        let after = after.trim_start();
        let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (value, tail) = after[1..].split_once(quote)?;
        if name.trim() == wanted {
            return Some(xml_unescape(value));
        }
        rest = tail;
    }
    None
}

pub(crate) struct XmlProp {
    pub(crate) path: Vec<String>,
    pub(crate) kind: String,
    pub(crate) value: String,
}

/// Flatten the nested `<property>` elements of a settings channel file.
pub(crate) fn xml_properties(text: &str) -> Result<Vec<XmlProp>, String> {
    let mut out = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    let mut rest = text;
    let mut seen_channel = false;
    while let Some(open) = rest.find('<') {
        rest = &rest[open + 1..];
        if let Some(comment) = rest.strip_prefix("!--") {
            let end = comment.find("-->").ok_or("unclosed comment")?;
            rest = &comment[end + 3..];
            continue;
        }
        // A ">" inside a quoted attribute does not end the tag.
        let mut quote = None;
        let end = rest
            .char_indices()
            .find(|(_, c)| match quote {
                Some(q) => {
                    if *c == q {
                        quote = None;
                    }
                    false
                }
                None if matches!(c, '"' | '\'') => {
                    quote = Some(*c);
                    false
                }
                None => *c == '>',
            })
            .map(|(i, _)| i)
            .ok_or("unclosed tag")?;
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        let name = tag
            .trim_end_matches('/')
            .split_whitespace()
            .next()
            .unwrap_or("");
        match name {
            "channel" => seen_channel = true,
            "/property" => {
                stack.pop().ok_or("unbalanced </property>")?;
            }
            "property" => {
                let mut path = stack.clone();
                path.push(xml_attr(tag, "name").ok_or("a property without a name")?);
                if !tag.ends_with('/') {
                    stack = path.clone();
                }
                out.push(XmlProp {
                    path,
                    kind: xml_attr(tag, "type").unwrap_or_default(),
                    value: xml_attr(tag, "value").unwrap_or_default(),
                });
            }
            _ => {}
        }
    }
    if !seen_channel {
        return Err("not a settings channel file".into());
    }
    if !stack.is_empty() {
        return Err("the file ends inside a property".into());
    }
    Ok(out)
}

/// Read the keyboard shortcut file of the previous desktop (`xfce4-keyboard-shortcuts.xml`).
/// The `custom` commands count; the `default` ones only when `custom` does not override them.
pub fn import_legacy_xfce_shortcuts(xml_path: &Path) -> Result<ImportReport, String> {
    let text = fs::read_to_string(xml_path).map_err(|e| format!("{}: {e}", xml_path.display()))?;
    parse_legacy_shortcuts(&text).map_err(|e| format!("{}: {e}", xml_path.display()))
}

/// The parser behind [`import_legacy_xfce_shortcuts`].
pub fn parse_legacy_shortcuts(text: &str) -> Result<ImportReport, String> {
    let props = xml_properties(text)?;
    let overrides = |area: &str| {
        props
            .iter()
            .any(|p| p.path == [area, "custom", "override"] && p.value == "true")
    };
    let mut report = ImportReport::default();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    for section in ["custom", "default"] {
        for p in &props {
            let [area, sec, accel] = p.path.as_slice() else { continue };
            let commands = area == "commands";
            if sec != section
                || accel == "override"
                || !(commands || area == "xfwm4")
                || (section == "default" && overrides(area))
            {
                continue;
            }
            // An empty custom entry switches the default one off, so it counts as seen too.
            if !seen.insert((area.clone(), accel.clone())) || p.kind != "string" {
                continue;
            }
            if p.value.trim().is_empty() {
                report.skipped.push((accel.clone(), "no command".into()));
            } else if !commands {
                report.window_manager.push((accel.clone(), p.value.clone()));
            } else if let Err(why) = Accel::parse(accel).and_then(|_| split_command(&p.value)) {
                report.skipped.push((accel.clone(), why));
            } else {
                report.hotkeys.push(Hotkey::new(accel, &p.value, "imported"));
            }
        }
    }
    Ok(report)
}

/// Import `xml` into `target`. Combinations already in `target` keep their own command.
pub fn import_into(xml: &Path, target: &Path) -> Result<Value, String> {
    let report = import_legacy_xfce_shortcuts(xml)?;
    let existing = load_hotkeys(target)?;
    let existed = existing.is_some();
    let mut list = existing.unwrap_or_default();
    let mut combos: Vec<Accel> = list.iter().filter_map(|h| Accel::parse(&h.accel).ok()).collect();
    let mut added = 0;
    for h in &report.hotkeys {
        let Ok(accel) = Accel::parse(&h.accel) else { continue };
        if !combos.iter().any(|c| c.same_combo(&accel)) {
            combos.push(accel);
            list.push(h.clone());
            added += 1;
        }
    }
    // An empty `[]` would replace the built-in defaults with nothing at all.
    if existed || !list.is_empty() {
        save_hotkeys(target, &list)?;
    }
    Ok(json!({
        "imported": added,
        "already_present": report.hotkeys.len() - added,
        "window_manager": report.window_manager,
        "skipped": report.skipped,
        "file": target.to_string_lossy(),
    }))
}

// ---------------------------------------------------------------------------- grab engine

/// Modifier mask (`Mod2` fallback) currently holding `XK_NUM_LOCK`.
pub(crate) fn numlock_mod_mask(conn: &RustConnection) -> ModMask {
    let bits = Keymap::load(conn)
        .map(|km| km.numlock_bits())
        .unwrap_or_else(|_| u16::from(ModMask::M2));
    for (bit, m) in [
        (1 << 3, ModMask::M1),
        (1 << 4, ModMask::M2),
        (1 << 5, ModMask::M3),
        (1 << 6, ModMask::M4),
        (1 << 7, ModMask::M5),
    ] {
        if bits & bit != 0 {
            return m;
        }
    }
    ModMask::M2
}

/// Every combination of the lock modifiers in `locks`, each once.
pub fn lock_permutations(locks: &[u16]) -> Vec<u16> {
    let mut out = vec![0u16];
    for &bit in locks {
        for i in 0..out.len() {
            if bit != 0 && !out.contains(&(out[i] | bit)) {
                out.push(out[i] | bit);
            }
        }
    }
    out
}

/// Snapshot of the server's keyboard and modifier mapping.
struct Keymap {
    min: u8,
    per: usize,
    syms: Vec<u32>,
    alt: u16,
    superr: u16,
    meta: u16,
    hyper: u16,
    locks: Vec<u16>,
    mod_bits: [u16; 256],
}

impl Keymap {
    fn load(conn: &RustConnection) -> Result<Self, Box<dyn std::error::Error>> {
        let (min, max) = (conn.setup().min_keycode, conn.setup().max_keycode);
        // A server that sends min > max (or the full 0..=255 range) gets no wrap-around here.
        let count = max.checked_sub(min).and_then(|d| d.checked_add(1)).ok_or("bad keycode range")?;
        let kb = conn.get_keyboard_mapping(min, count)?.reply()?;
        let mm = conn.get_modifier_mapping()?.reply()?;
        let mut km = Self {
            min,
            per: usize::from(kb.keysyms_per_keycode).max(1),
            syms: kb.keysyms,
            alt: 0,
            superr: 0,
            meta: 0,
            hyper: 0,
            locks: Vec::new(),
            mod_bits: [0; 256],
        };
        let per_mod = usize::from(mm.keycodes_per_modifier()).max(1);
        let find = |wanted: &[u32]| -> u16 {
            mm.keycodes
                .chunks(per_mod)
                .enumerate()
                .skip(3)
                .find(|(_, codes)| {
                    codes
                        .iter()
                        .any(|&c| c != 0 && km.row(c).iter().any(|s| wanted.contains(s)))
                })
                .map_or(0, |(i, _)| 1 << i)
        };
        let or = |found: u16, usual: ModMask| if found == 0 { u16::from(usual) } else { found };
        let alt = or(find(&[0xffe9, 0xffea]), ModMask::M1);
        let superr = or(find(&[0xffeb, 0xffec]), ModMask::M4);
        let meta = or(find(&[0xffe7, 0xffe8]), ModMask::M1);
        let hyper = or(find(&[0xffed, 0xffee]), ModMask::M4);
        let locks = vec![
            u16::from(ModMask::LOCK),
            find(&[XK_NUM_LOCK]),
            find(&[XK_SCROLL_LOCK]),
        ];
        (km.alt, km.superr, km.meta, km.hyper, km.locks) = (alt, superr, meta, hyper, locks);
        let lock_mask = km.lock_mask();
        for (i, codes) in mm.keycodes.chunks(per_mod).enumerate().take(8) {
            let bit = (1u16 << i) & !lock_mask;
            if bit == 0 {
                continue;
            }
            for &c in codes {
                if c != 0 {
                    km.mod_bits[usize::from(c)] |= bit;
                }
            }
        }
        Ok(km)
    }

    fn row(&self, code: u8) -> &[u32] {
        let start = usize::from(code.saturating_sub(self.min)) * self.per;
        self.syms.get(start..start + self.per).unwrap_or(&[])
    }

    fn lock_mask(&self) -> u16 {
        self.locks.iter().fold(0, |a, b| a | b)
    }

    fn numlock_bits(&self) -> u16 {
        self.locks.get(1).copied().filter(|&b| b != 0).unwrap_or_else(|| u16::from(ModMask::M2))
    }

    /// Keycodes producing `keysym` and whether Shift is part of it. Unshifted keys of the first
    /// layout win, so hotkeys stay on the same physical key in every layout.
    fn codes(&self, keysym: u32) -> (Vec<u8>, bool) {
        let in_columns = |cols: std::ops::Range<usize>| -> Vec<u8> {
            (0..self.syms.len() / self.per)
                .map_while(|i| u8::try_from(usize::from(self.min) + i).ok())
                .filter(|&c| {
                    let row = self.row(c);
                    cols.clone().any(|n| row.get(n) == Some(&keysym))
                })
                .collect()
        };
        let plain = in_columns(0..1);
        if !plain.is_empty() {
            return (plain, false);
        }
        let shifted = in_columns(1..2);
        if !shifted.is_empty() {
            return (shifted, true);
        }
        (in_columns(2..self.per.max(2)), false)
    }

    fn mask(&self, accel: &Accel, shifted: bool) -> u16 {
        let mut m = accel.raw_mods;
        for (bit, mask) in [
            (MOD_SHIFT, u16::from(ModMask::SHIFT)),
            (MOD_CTRL, u16::from(ModMask::CONTROL)),
            (MOD_ALT, self.alt),
            (MOD_SUPER, self.superr),
            (MOD_META, self.meta),
            (MOD_HYPER, self.hyper),
        ] {
            if accel.mods & bit != 0 {
                m |= mask;
            }
        }
        if shifted {
            m |= u16::from(ModMask::SHIFT);
        }
        m
    }
}

/// One enabled hotkey and what became of it.
pub struct Binding {
    pub accel: String,
    pub argv: Vec<String>,
    /// Why the hotkey cannot work at all (bad accelerator, duplicate, no such key). A grab another
    /// program holds is not such an error: see `conflicts`.
    pub error: Option<String>,
    /// Also taken from raw events.
    pub raw: bool,
    parsed: Option<Accel>,
    codes: Vec<u8>,
    mask: u16,
    /// Passive grabs (keycode and modifier combinations) this hotkey needs.
    tuples: usize,
    /// Of those, the ones another program holds.
    conflicts: usize,
}

impl Binding {
    /// `cad_free` = root released Ctrl+Alt+Del. Otherwise it opens the security screen here too.
    fn new(h: &Hotkey, cad_free: bool) -> Self {
        let mut b = Self {
            accel: h.accel.clone(),
            argv: Vec::new(),
            error: None,
            raw: false,
            parsed: None,
            codes: Vec::new(),
            mask: 0,
            tuples: 0,
            conflicts: 0,
        };
        let _ = cad_free;
        let command = |a: &Accel| {
            let _ = a;
            split_command(&h.command)
        };
        match Accel::parse(&h.accel).and_then(|a| command(&a).map(|argv| (a, argv))) {
            Ok((a, _)) if a.is_lone_modifier() => {
                b.error = Some("a modifier key alone cannot be a hotkey".into());
            }
            Ok((a, argv)) => {
                b.accel = a.canonical();
                b.raw = h.raw || is_default_raw(&a);
                b.parsed = Some(a);
                b.argv = argv;
            }
            Err(why) => b.error = Some(why),
        }
        b
    }

    /// The accelerator and the command to run.
    pub fn job(&self) -> (String, Vec<String>) {
        (self.accel.clone(), self.argv.clone())
    }

    /// Raw presses count for every usable raw hotkey, whatever happened to its passive grabs: the
    /// system keys must work over fullscreen programs even when one of them grabbed a combination
    /// (or a lock-state variant of it) passively.
    fn takes_raw(&self) -> bool {
        self.raw && self.parsed.is_some() && self.error.is_none() && !self.codes.is_empty()
    }

    /// Why the hotkey does not fully work, for `--status`.
    fn problem(&self) -> Option<String> {
        if let Some(e) = &self.error {
            return Some(e.clone());
        }
        (self.conflicts > 0).then(|| {
            if self.conflicts < self.tuples {
                format!(
                    "another program has grabbed these keys in {} of {} lock states",
                    self.conflicts, self.tuples
                )
            } else {
                "another program has grabbed these keys".to_string()
            }
        })
    }
}

/// First pause before grabs another program held are asked for again; it doubles each time.
const GRAB_RETRY_BASE: Duration = Duration::from_secs(2);
/// Timed retries after one change (reload or keyboard mapping); then only the next change retries.
const GRAB_RETRY_LIMIT: u32 = 6;

/// When the timed retry number `attempt` (0-based) is due after `now`.
pub fn grab_retry_at(now: Instant, attempt: u32) -> Option<Instant> {
    (attempt < GRAB_RETRY_LIMIT).then(|| now + GRAB_RETRY_BASE.saturating_mul(1 << attempt))
}

/// Keycodes held down, as seen in the raw event stream.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct KeySet([u64; 4]);

impl KeySet {
    fn has(&self, code: u8) -> bool {
        self.0[usize::from(code >> 6)] & (1u64 << (code & 63)) != 0
    }
    /// Mark `code` down; `true` when it was down already.
    fn insert(&mut self, code: u8) -> bool {
        let was = self.has(code);
        self.0[usize::from(code >> 6)] |= 1u64 << (code & 63);
        was
    }
    fn remove(&mut self, code: u8) {
        self.0[usize::from(code >> 6)] &= !(1u64 << (code & 63));
    }
}

/// Passive key grabs on the root window.
pub struct HotkeyEngine {
    root: Window,
    bindings: Vec<Binding>,
    lock_mask: u16,
    /// Non-lock modifier bits per keycode from `GetModifierMapping`.
    mod_bits: [u16; 256],
    /// Bitset of modifier keycodes currently held down.
    held_mod_codes: [u64; 4],
    /// Cached OR of `mod_bits[c]` for all keycodes in `held_mod_codes`.
    held_mods: u16,
    /// Keycode and modifiers of every grab the server gave us.
    held: HashSet<(u8, u16)>,
    /// Keycode, modifiers and time of the last key release.
    last_release: Option<(u8, u16, u32)>,
    /// Keys down in the raw event stream: a raw press of a key that is down already is a repeat.
    raw_down: KeySet,
    /// True after a lone Super press with no other modifier held, cleared on any other key or click.
    super_tap_armed: bool,
    /// Keycode and time of the last raw release (a repeat can come as a release and a press).
    last_raw_release: Option<(u8, u32)>,
    raw: RawKeys,
    /// When grabs another program held are asked for again, and how often that happened already.
    retry_at: Option<Instant>,
    retries: u32,
}

impl HotkeyEngine {
    pub fn new(root: Window) -> Self {
        Self {
            root,
            bindings: Vec::new(),
            lock_mask: 0,
            mod_bits: [0; 256],
            held_mod_codes: [0; 4],
            held_mods: 0,
            held: HashSet::new(),
            last_release: None,
            raw_down: KeySet::default(),
            super_tap_armed: false,
            last_raw_release: None,
            raw: RawKeys::default(),
            retry_at: None,
            retries: 0,
        }
    }

    pub fn bindings(&self) -> &[Binding] {
        &self.bindings
    }

    /// Replace all hotkeys and grab them.
    pub fn set_hotkeys(&mut self, conn: &RustConnection, list: &[Hotkey]) -> Result<(), Box<dyn std::error::Error>> {
        self.bindings = Vec::new();
        let cad_free = session::cad_rebind_allowed();
        for h in list.iter().filter(|h| h.enabled) {
            let mut b = Binding::new(h, cad_free);
            if let Some(a) = &b.parsed {
                if self.bindings.iter().any(|o| o.parsed.as_ref().is_some_and(|p| p.same_combo(a))) {
                    b.error = Some("the same keys are already used above".into());
                    b.parsed = None;
                }
            }
            self.bindings.push(b);
        }
        self.retries = 0;
        self.regrab(conn)
    }

    /// Bring the grabs in line with the hotkeys and the keyboard mapping. Only differences are
    /// sent: the server reports a new mapping whenever another keyboard is used, and a grab
    /// that is let go for a moment would lose the key being pressed.
    ///
    /// Ownership is kept per (keycode, modifiers) grab: when another program holds one lock-state
    /// variant, the other variants stay ours and the held one is asked for again later.
    pub fn regrab(&mut self, conn: &RustConnection) -> Result<(), Box<dyn std::error::Error>> {
        self.regrab_at(conn, Instant::now())
    }

    fn regrab_at(&mut self, conn: &RustConnection, now: Instant) -> Result<(), Box<dyn std::error::Error>> {
        let km = Keymap::load(conn)?;
        self.lock_mask = km.lock_mask();
        let locks = lock_permutations(&km.locks);
        let mut wanted: Vec<(usize, (u8, u16))> = Vec::new();
        for (i, b) in self.bindings.iter_mut().enumerate() {
            b.tuples = 0;
            b.conflicts = 0;
            let Some(accel) = &b.parsed else { continue };
            let (codes, shifted) = km.codes(accel.keysym);
            b.mask = km.mask(accel, shifted) & !self.lock_mask;
            b.error = codes
                .is_empty()
                .then(|| "this keyboard has no such key".to_string());
            for &code in &codes {
                wanted.extend(locks.iter().map(|extra| (i, (code, b.mask | extra))));
            }
            b.tuples = codes.len() * locks.len();
            b.codes = codes;
        }
        let keep: HashSet<(u8, u16)> = wanted.iter().map(|(_, g)| *g).collect();
        for &(code, mask) in self.held.difference(&keep) {
            conn.ungrab_key(code, self.root, ModMask::from(mask))?;
        }
        self.held.retain(|g| keep.contains(g));
        // All requests go out first; checking the replies afterwards costs one round trip.
        let mut cookies = Vec::new();
        for (i, (code, mask)) in wanted {
            if !self.held.contains(&(code, mask)) {
                let cookie = conn.grab_key(
                    false,
                    self.root,
                    ModMask::from(mask),
                    code,
                    GrabMode::ASYNC,
                    GrabMode::ASYNC,
                )?;
                cookies.push((i, (code, mask), cookie));
            }
        }
        for (i, grab, cookie) in cookies {
            if cookie.check().is_ok() {
                self.held.insert(grab);
            } else {
                self.bindings[i].conflicts += 1;
            }
        }
        self.schedule_retry(now);
        self.mod_bits = km.mod_bits;
        let was = self.raw.selected();
        self.raw.watch(conn, self.root, self.bindings.iter().any(Binding::takes_raw));
        if !was && self.raw.selected() {
            self.resync_mods(conn);
        } else {
            // The modifier mapping may have changed; the keys held stay what the events said.
            // (The server's state now is ahead of the queued events: a keyboard switch reports a
            // new mapping while presses of that keyboard still wait in the queue.)
            self.recompute_held_mods();
        }
        conn.flush()?;
        Ok(())
    }

    /// Plan the next timed retry when another program holds some of our grabs.
    fn schedule_retry(&mut self, now: Instant) {
        if self.bindings.iter().any(|b| b.conflicts > 0) {
            self.retry_at = grab_retry_at(now, self.retries);
        } else {
            self.retry_at = None;
            self.retries = 0;
        }
    }

    /// When [`Self::retry_grabs`] is due; `None` once every grab is ours or the retries ran out.
    pub fn retry_deadline(&self) -> Option<Instant> {
        self.retry_at
    }

    /// Ask again for the grabs another program held, when that is due.
    pub fn retry_grabs(&mut self, conn: &RustConnection, now: Instant) -> Result<(), Box<dyn std::error::Error>> {
        if self.retry_at.is_none_or(|at| now < at) {
            return Ok(());
        }
        self.retries += 1;
        self.retry_at = None;
        self.regrab_at(conn, now)
    }

    /// A new keyboard mapping (a keyboard was plugged in or another program changed the layout):
    /// the retries start over, a held grab may be free now.
    pub fn on_mapping_change(&mut self, conn: &RustConnection) -> Result<(), Box<dyn std::error::Error>> {
        self.retries = 0;
        self.regrab(conn)
    }

    /// Read which modifier keys are down from the server when raw events start to be watched
    /// (their releases were not seen until now).
    fn resync_mods(&mut self, conn: &RustConnection) {
        if let Some(reply) = conn.query_keymap().ok().and_then(|c| c.reply().ok()) {
            self.sync_held_mods_from_keymap(&reply.keys);
        } else {
            self.held_mod_codes = [0; 4];
            self.held_mods = 0;
            self.raw_down = KeySet::default();
        }
    }

    fn recompute_held_mods(&mut self) {
        let mut mask = 0u16;
        for (word_idx, &word) in self.held_mod_codes.iter().enumerate() {
            let mut w = word;
            while w != 0 {
                let bit = w.trailing_zeros() as usize;
                mask |= self.mod_bits[word_idx * 64 + bit];
                w &= w - 1;
            }
        }
        self.held_mods = mask;
    }

    fn note_mod_press(&mut self, code: u8) {
        let bits = self.mod_bits[usize::from(code)];
        if bits != 0 {
            self.held_mod_codes[usize::from(code >> 6)] |= 1u64 << (code & 63);
            self.held_mods |= bits;
        }
    }

    fn note_mod_release(&mut self, code: u8) {
        let word = &mut self.held_mod_codes[usize::from(code >> 6)];
        let bit = 1u64 << (code & 63);
        if (*word & bit) != 0 {
            *word &= !bit;
            self.recompute_held_mods();
        }
    }

    /// Seed the held modifier keys from a `QueryKeymap` bitmap. Ordinary keys are not seeded: their
    /// presses may still wait in the queue, and would then look like repeats.
    fn sync_held_mods_from_keymap(&mut self, bitmap: &[u8]) {
        self.held_mod_codes = [0; 4];
        self.raw_down = KeySet::default();
        let mut mask = 0u16;
        for code in 0u8..=255 {
            let bits = self.mod_bits[usize::from(code)];
            if bits != 0 {
                let down = bitmap
                    .get(usize::from(code >> 3))
                    .is_some_and(|b| (b & (1u8 << (code & 7))) != 0);
                if down {
                    self.held_mod_codes[usize::from(code >> 6)] |= 1u64 << (code & 63);
                    mask |= bits;
                }
            }
        }
        self.held_mods = mask;
    }

    fn reconcile_held_mods(&mut self, actual_mods: u16) {
        let stale = self.held_mods & !actual_mods;
        if stale == 0 {
            return;
        }
        for (word_idx, word) in self.held_mod_codes.iter_mut().enumerate() {
            let mut w = *word;
            while w != 0 {
                let bit = w.trailing_zeros() as usize;
                let code = word_idx * 64 + bit;
                if (self.mod_bits[code] & stale) != 0 {
                    *word &= !(1u64 << bit);
                }
                w &= w - 1;
            }
        }
        self.recompute_held_mods();
    }

    #[cfg(test)]
    fn should_query_raw(&self, code: u8) -> bool {
        self.raw_candidate(code, self.held_mods)
    }

    /// A raw hotkey on `code` whose modifiers are all part of `mods`.
    fn raw_candidate(&self, code: u8, mods: u16) -> bool {
        self.bindings.iter().any(|b| {
            b.takes_raw() && b.codes.contains(&code) && (mods & b.mask) == b.mask
        })
    }

    /// A raw key press. Nearly all of them are plain typing/gaming and cost no X11 request.
    ///
    /// The modifiers come from the raw event stream itself (modifier keys pressed and released
    /// before this key, in event order), never from the server's state when the press is handled:
    /// by then a quick chord may be released already. `repeat` is the XI2 repeat flag.
    pub fn on_raw(&mut self, conn: &RustConnection, code: u32, time: u32, repeat: bool) {
        let Ok(code) = u8::try_from(code) else { return };
        let Some(state) = self.raw_press(code, time, repeat) else { return };
        // The round trip also makes sure the ordinary event of this press, if there is one, is
        // queued before the raw one is handed out. Its modifier state only prunes modifier keys
        // whose release was missed; it never decides this press.
        if let Some(mask) = self.raw.press(conn, self.root, code, time, state) {
            self.reconcile_held_mods(mask & !self.lock_mask);
        }
    }

    /// Book a raw press. `Some(modifiers)` when it may be a raw hotkey and has to be looked at;
    /// `None` for typing, gaming and held-down keys (unless the hotkey repeats).
    fn raw_press(&mut self, code: u8, time: u32, repeat: bool) -> Option<u16> {
        let state = self.held_mods;
        let was_down = self.raw_down.insert(code);
        let is_super = (self.mod_bits[usize::from(code)] & u16::from(ModMask::M4)) != 0;
        if !repeat && !was_down {
            self.super_tap_armed = is_super && state == 0;
        } else if !is_super {
            self.super_tap_armed = false;
        }
        self.note_mod_press(code);
        if !self.raw_candidate(code, state) {
            return None;
        }
        let repeated = repeat || was_down || self.last_raw_release == Some((code, time));
        if repeated && !self.repeating_raw_hit(code, state) {
            return None;
        }
        Some(state)
    }

    /// The raw hotkey this held-down press belongs to repeats its command (volume, brightness).
    fn repeating_raw_hit(&self, code: u8, state: u16) -> bool {
        self.find(code, state)
            .is_some_and(|b| b.takes_raw() && b.parsed.as_ref().is_some_and(Accel::repeats))
    }

    /// A raw key release: keeps the held modifier keycode set in sync.
    /// Returns `true` when a lone Super key tap completed on release.
    pub fn on_raw_release(&mut self, code: u32, time: u32) -> bool {
        if let Ok(code) = u8::try_from(code) {
            self.raw_down.remove(code);
            self.last_raw_release = Some((code, time));
            let is_super = (self.mod_bits[usize::from(code)] & u16::from(ModMask::M4)) != 0;
            let tap = is_super && std::mem::take(&mut self.super_tap_armed);
            self.note_mod_release(code);
            return tap;
        }
        false
    }

    /// Any mouse button press cancels a pending lone-Super tap (Super+click).
    pub fn on_raw_button(&mut self) {
        self.super_tap_armed = false;
    }

    /// True while a lone Super press is armed and button presses must be observed to cancel it.
    pub fn super_tap_armed(&self) -> bool {
        self.super_tap_armed
    }

    /// True when XI2 raw events are currently selected on root.
    pub fn raw_selected(&self) -> bool {
        self.raw.selected()
    }

    /// The binding of the next press that only came as a raw event, once the event queue is empty.
    /// `None`: no such press is left. `Some(None)`: it belongs to no raw hotkey.
    pub fn next_raw(&mut self) -> Option<Option<&Binding>> {
        let ev = self.raw.take()?;
        let state = self.mods_of(&ev);
        Some(self.find(ev.detail, state).filter(|b| b.takes_raw()))
    }

    fn find(&self, code: u8, state: u16) -> Option<&Binding> {
        self.bindings.iter().find(|b| b.parsed.is_some() && b.mask == state && b.codes.contains(&code))
    }

    fn mods_of(&self, ev: &KeyPressEvent) -> u16 {
        u16::from(ev.state) & 0xff & !self.lock_mask
    }

    /// An ordinary key release. While one of our grabs is active the server sends the release of
    /// that key only this way (no raw release reaches the grabbing client), so the raw key state
    /// is kept here too.
    pub fn on_release(&mut self, ev: &KeyPressEvent) {
        self.note_mod_release(ev.detail);
        self.raw_down.remove(ev.detail);
        self.last_raw_release = Some((ev.detail, ev.time));
        self.last_release = Some((ev.detail, self.mods_of(ev), ev.time));
    }

    /// The binding a key press belongs to. Auto-repeat (a release and a press at the
    /// same time with the same modifiers) only counts for volume and brightness keys.
    pub fn on_press(&mut self, ev: &KeyPressEvent) -> Option<&Binding> {
        self.super_tap_armed = false;
        self.note_mod_press(ev.detail);
        if !self.raw.ordinary(ev.detail, ev.time) {
            return None;
        }
        let state = self.mods_of(ev);
        let hit = self.find(ev.detail, state)?;
        let repeated = self.last_release == Some((ev.detail, state, ev.time));
        (!repeated || hit.parsed.as_ref().is_some_and(Accel::repeats)).then_some(hit)
    }

    /// Select (or drop) the raw events of the layout switcher, next to the hotkeys' raw presses.
    pub fn watch_layout_switch(&mut self, conn: &RustConnection, on: bool) -> bool {
        let was = self.raw.selected();
        self.raw.watch_switch(conn, self.root, on);
        if !was && self.raw.selected() {
            // Raw releases were not seen until now.
            self.resync_mods(conn);
        }
        let _ = conn.flush();
        self.raw.switching() == on
    }

    /// Arm or disarm `XIEventMask::RAW_BUTTON_PRESS` on the shared XI2 raw selection.
    pub fn set_raw_button_armed(&mut self, conn: &RustConnection, armed: bool) {
        self.raw.set_button_armed(conn, self.root, armed);
    }

    /// `--status` section.
    pub fn status(&self) -> Value {
        let failed: Vec<Value> = self
            .bindings
            .iter()
            .filter_map(|b| {
                let why = b.problem()?;
                let partial = b.error.is_none() && b.conflicts < b.tuples;
                Some(json!({"accel": b.accel, "error": why, "partial": partial, "raw": b.takes_raw()}))
            })
            .collect();
        json!({
            "total": self.bindings.len(),
            "grabbed": self.bindings.len() - failed.len(),
            "failed": failed,
            "raw": self.raw.watching(),
            "retrying": self.retry_at.is_some(),
        })
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/hotkeys__tests.rs"]
mod tests;
