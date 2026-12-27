//! `io.github.thanksos.SysProp1`: boot menu, system environment variables, computer name, kexec,
//! CPU security mitigations.
//!
//! Every change: compare the client's `base` hash, back up, write atomically, run `update-grub`
//! where needed, check the result, and put the old files back when anything went wrong.

use super::{alias, args, method, not_supported, Access, Info, Method, Options, Prepared, Reply, Service};
use crate::error::{HelperError, Kind, Result};
use crate::hash::{sha256_file, sha256_hex};
use crate::runner::{Runner, Tool};
use crate::store::{self, Change};
use crate::{read_optional, safety, Config};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use zbus::message::Body;
use zbus::zvariant::OwnedValue;

const READ: &str = "io.github.thanksos.sysprop.read";
const ENV: &str = "io.github.thanksos.sysprop.system-env";
const ENV_RISKY: &str = "io.github.thanksos.sysprop.system-env-risky";
const BOOT: &str = "io.github.thanksos.sysprop.boot";
const HOST: &str = "io.github.thanksos.sysprop.hostname";
const TIDY: &str = "io.github.thanksos.sysprop.hostname-tidy";
const RESTORE: &str = "io.github.thanksos.sysprop.restore";
const PROBE: &str = "io.github.thanksos.sysprop.probe";
const MITIGATIONS: &str = "io.github.thanksos.sysprop.mitigations";

/// Interface version the clients compare (1.1 and up has the os-prober switch).
const SERVICE_VERSION: &str = "1.2";

pub static INFO: Info = Info {
    key: "sysprop",
    iface: "io.github.thanksos.SysProp1",
    path: "/io/github/thanksos/SysProp1",
    state_dir: "thanksos-sysprop",
    methods: METHODS,
    signals: super::CHANGED,
    properties: &[],
};

type Sig = &'static [(&'static str, &'static str)];
const REQUEST: Sig = &[("request", "a{sv}")];
const RESULT: Sig = &[("result", "s")];
const SET_ENV: Sig = &[("set", "a{ss}"), ("remove", "as"), ("confirmed", "as"), ("base", "s")];
const NAME_BASE: Sig = &[("name", "s"), ("base", "s")];

const METHODS: &[Method] = &[
    method("GetBootEntries", &[], &[("state", "s")]),
    method("PreviewBootSettings", REQUEST, &[("diff", "s")]),
    method("SetBootSettings", REQUEST, RESULT),
    method("SetSystemEnvironment", SET_ENV, &[("backup", "s")]),
    method("SetComputerName", NAME_BASE, RESULT),
    method("TidyHosts", &[], &[("changed", "b")]),
    method("ProbeOtherSystems", &[], &[("found", "s")]),
    method("ListBackups", &[], &[("backups", "s")]),
    method("RestoreBackup", &[("kind", "s"), ("name", "s")], &[("backup", "s")]),
    method("GetMitigations", &[], &[("state", "s")]),
    method("SetMitigations", &[("enabled", "b"), ("base", "s")], RESULT),
    // Additions of this helper.
    method("SetKexecDisabled", &[("disabled", "b")], RESULT),
    alias("SetHostname", "SetComputerName", NAME_BASE, RESULT),
    alias("SetGrub", "SetBootSettings", REQUEST, RESULT),
    alias("SetSystemEnv", "SetSystemEnvironment", SET_ENV, &[("backup", "s")]),
];

const GRUB: &str = "/etc/default/grub";
const GRUB_D: &str = "/etc/default/grub.d";
const GRUB_CFG: &str = "/boot/grub/grub.cfg";
const ENVIRONMENT: &str = "/etc/environment";
const HOSTNAME: &str = "/etc/hostname";
const HOSTS: &str = "/etc/hosts";
const KEXEC_CONF: &str = "/etc/sysctl.d/60-thanksos-kexec.conf";
const KEXEC_KEY: &str = "kernel.kexec_load_disabled";

/// The one file that switches the mitigations off: it adds to the kernel parameters of the other
/// files instead of editing them, so switching them on again is removing it.
const MITIGATIONS_CFG: &str = "/etc/default/grub.d/60-thanksos-mitigations.cfg";
const MITIGATIONS_TEXT: &str = "# Managed by THANKSOS System Properties (CPU Security Mitigations)\n\
    GRUB_CMDLINE_LINUX_DEFAULT=\"${GRUB_CMDLINE_LINUX_DEFAULT} mitigations=off\"\n";
const MITIGATIONS_BACKUPS: &str = "/var/backups/thanksos-sysprop";
const CPU_VULNERABILITIES: &str = "/sys/devices/system/cpu/vulnerabilities";
const KEEP_MITIGATIONS_BACKUPS: usize = 20;

/// Backup kind and the files it covers.
const KINDS: &[(&str, &[&str])] =
    &[("environment", &[ENVIRONMENT]), ("grub", &[GRUB]), ("hostname", &[HOSTNAME, HOSTS])];

pub struct SysProp {
    cfg: Config,
    runner: Arc<dyn Runner>,
}

// ---------------------------------------------------------------------------------------------
// Text formats
// ---------------------------------------------------------------------------------------------

/// First shell word of a value: quotes and a trailing comment removed.
fn shell_value(v: &str) -> String {
    let mut out = String::new();
    let mut quote = None;
    let mut it = v.trim().chars();
    while let Some(c) = it.next() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None | Some('"'), '\\') => out.extend(it.next()),
            (None, c) if c.is_whitespace() => break,
            (_, c) => out.push(c),
        }
    }
    out
}

/// `KEY` of a `GRUB_KEY=value` line.
fn grub_key(line: &str) -> Option<&str> {
    let (k, _) = line.trim_start().split_once('=')?;
    let ok = k.starts_with("GRUB_")
        && k.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
    ok.then_some(k)
}

fn grub_values(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|l| Some((grub_key(l)?.to_string(), shell_value(l.split_once('=')?.1))))
        .collect()
}

/// Set keys: the last line of a key is replaced, earlier ones go, a new key is added at the end.
fn edit_grub(text: &str, set: &BTreeMap<String, String>) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let last: HashMap<&str, usize> =
        lines.iter().enumerate().filter_map(|(i, l)| Some((grub_key(l)?, i))).collect();
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        match grub_key(l).and_then(|k| Some((k, set.get(k)?))) {
            Some((k, v)) if last[k] == i => out.push(format!("{k}=\"{v}\"")),
            Some(_) => {}
            None => out.push(l.to_string()),
        }
    }
    for (k, v) in set.iter().filter(|(k, _)| !last.contains_key(k.as_str())) {
        out.push(format!("{k}=\"{v}\""));
    }
    out.join("\n") + "\n"
}

/// Words of a `menuentry` / `submenu` line.
fn menu_words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut quote, mut any) = (None, false);
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match (quote, c) {
            (None, '"' | '\'') => {
                quote = Some(c);
                any = true;
            }
            (Some(q), c) if c == q => quote = None,
            (None | Some('"'), '\\') => {
                cur.extend(it.next());
                any = true;
            }
            (None, c) if c.is_whitespace() => {
                if any {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            (_, c) => {
                cur.push(c);
                any = true;
            }
        }
    }
    if any {
        out.push(cur);
    }
    out
}

#[derive(Debug)]
struct Entry {
    title: String,
    id: String,
    path: String,
    value: String,
    os: bool,
}

/// Entries of `grub.cfg` with the value `GRUB_DEFAULT` needs to select each one.
fn parse_grub_cfg(text: &str) -> Vec<Entry> {
    enum Block {
        Submenu(String, String),
        Other,
    }
    let mut out: Vec<Entry> = Vec::new();
    let mut stack: Vec<Block> = Vec::new();
    let mut top = 0;
    for raw in text.lines() {
        let s = raw.trim();
        if s == "}" {
            stack.pop();
            continue;
        }
        if s.starts_with('#') || !s.ends_with('{') {
            continue;
        }
        let words = menu_words(&s[..s.len() - 1]);
        let kind = words.first().map(String::as_str).unwrap_or("");
        let inside = stack.iter().any(|b| matches!(b, Block::Other));
        if inside || !matches!(kind, "menuentry" | "submenu") {
            stack.push(Block::Other);
            continue;
        }
        let title = words.get(1).cloned().unwrap_or_default();
        let after = |names: &[&str]| {
            words.iter().zip(words.iter().skip(1)).find(|(k, _)| names.contains(&k.as_str())).map(|(_, v)| v.clone())
        };
        let id = after(&["$menuentry_id_option", "--id"]).unwrap_or_default();
        let is_top = stack.is_empty();
        if kind == "submenu" {
            stack.push(Block::Submenu(title, id));
        } else {
            let parents: Vec<(&str, &str)> = stack
                .iter()
                .filter_map(|b| match b {
                    Block::Submenu(t, i) => Some((t.as_str(), i.as_str())),
                    Block::Other => None,
                })
                .collect();
            let pick = |t: &str, i: &str| if i.is_empty() { t.to_string() } else { i.to_string() };
            let mut path: Vec<&str> = parents.iter().map(|p| p.0).collect();
            path.push(&title);
            let mut value: Vec<String> = parents.iter().map(|(t, i)| pick(t, i)).collect();
            value.push(pick(&title, &id));
            let memtest = words.iter().zip(words.iter().skip(1)).any(|(k, v)| k == "--class" && v == "memtest");
            out.push(Entry {
                path: path.join(" > "),
                value: if is_top && top == 0 { "0".into() } else { value.join(">") },
                os: id != "uefi-firmware" && !memtest && title != "UEFI Firmware Settings" && !title.starts_with("Memory test"),
                title,
                id,
            });
            stack.push(Block::Other);
        }
        if is_top {
            top += 1;
        }
    }
    out
}

/// The last `mitigations=` word of a kernel command line; without one the kernel protects itself.
fn mitigations_word(cmdline: &str) -> Option<&str> {
    cmdline.split_whitespace().rfind(|w| w.starts_with("mitigations="))
}

fn mitigations_on(cmdline: &str) -> bool {
    mitigations_word(cmdline).is_none_or(|w| !w.eq_ignore_ascii_case("mitigations=off"))
}

/// Replace `$GRUB_X` and `${GRUB_X}`, as the shell that reads these files does.
fn expand_grub(value: &str, vars: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    let mut rest = value;
    while let Some(i) = rest.find("$") {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        let braced = tail.starts_with('{');
        let name = &tail[usize::from(braced)..];
        let len = name.bytes().take_while(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_').count();
        let closed = !braced || name[len..].starts_with('}');
        if name.starts_with("GRUB_") && closed {
            out.push_str(vars.get(&name[..len]).map(String::as_str).unwrap_or(""));
            rest = &name[len + usize::from(braced)..];
        } else {
            out.push('$');
            rest = tail;
        }
    }
    out + rest
}

/// What the first normal entry of a boot menu says about the mitigations.
fn menu_mitigations_on(cfg: &str) -> Option<bool> {
    cfg.lines()
        .map(str::trim)
        .filter(|l| matches!(l.split_whitespace().next(), Some("linux" | "linuxefi" | "linux16")))
        .find(|l| !(l.contains("recovery") && l.contains("single")))
        .map(mitigations_on)
}

/// What is at a path: nothing, a file with its bytes, or a link with its target.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Held {
    Nothing,
    File(Vec<u8>),
    Link(PathBuf),
}

/// Name of a `NAME=value` line of `/etc/environment`.
fn env_key(line: &str) -> Option<&str> {
    let l = line.trim_start();
    let l = l.strip_prefix("export ").map(str::trim_start).unwrap_or(l);
    let k = l.split_once('=')?.0.trim_end();
    safety::check_env_name(k).is_ok().then_some(k)
}

fn edit_environment(text: &str, set: &BTreeMap<String, String>, remove: &[String]) -> String {
    let mut left = set.clone();
    let mut out = Vec::new();
    for l in text.lines() {
        match env_key(l) {
            Some(k) if remove.iter().any(|r| r == k) => {}
            // The first line of a variable is replaced, later ones would win over it: gone.
            Some(k) if set.contains_key(k) => {
                out.extend(left.remove(k).map(|v| format!("{k}=\"{v}\"")));
            }
            _ => out.push(l.to_string()),
        }
    }
    out.extend(left.iter().map(|(k, v)| format!("{k}=\"{v}\"")));
    if out.is_empty() { String::new() } else { out.join("\n") + "\n" }
}

/// Rewrite the `127.0.1.1` line; `names` in order, other names of the line are kept unless dropped.
fn edit_hosts(text: &str, names: &[&str], drop: &[&str]) -> String {
    let mut out = Vec::new();
    let mut done = false;
    for l in text.lines() {
        let (body, comment) = match l.find('#') {
            Some(i) => (&l[..i], Some(&l[i..])),
            None => (l, None),
        };
        let mut words = body.split_whitespace();
        if done || words.next() != Some("127.0.1.1") {
            out.push(l.to_string());
            continue;
        }
        done = true;
        let mut all: Vec<&str> = names.to_vec();
        all.extend(words.filter(|w| !names.contains(w) && !drop.contains(w)));
        let tail = comment.map(|c| format!(" {c}")).unwrap_or_default();
        out.push(format!("127.0.1.1\t{}{tail}", all.join(" ")));
    }
    if !done {
        let at = out.iter().position(|l| l.trim_start().starts_with("127.0.0.1")).map(|i| i + 1).unwrap_or(0);
        out.insert(at, format!("127.0.1.1\t{}", names.join(" ")));
    }
    out.join("\n") + "\n"
}

/// The changed lines, `-` old and `+` new (both files differ only in single lines).
fn line_diff(file: &str, old: &str, new: &str) -> String {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let minus = a.iter().filter(|l| !b.contains(l)).map(|l| format!("-{l}\n"));
    let plus = b.iter().filter(|l| !a.contains(l)).map(|l| format!("+{l}\n"));
    let body: String = minus.chain(plus).collect();
    if body.is_empty() { String::new() } else { format!("--- {file}\n+++ {file}\n{body}") }
}

// ---------------------------------------------------------------------------------------------

impl SysProp {
    pub fn new(cfg: Config, runner: Arc<dyn Runner>) -> Self {
        Self { cfg, runner }
    }

    fn state_dir(&self) -> PathBuf {
        self.cfg.state_dir(INFO.state_dir)
    }

    fn read(&self, path: &str) -> Result<String> {
        read_optional(&self.cfg.path(path))
            .map(Option::unwrap_or_default)
            .map_err(|e| HelperError::failed(format!("{path}: {e}")))
    }

    fn check_base(&self, got: &str, now: &str) -> Result<()> {
        if got == now {
            Ok(())
        } else {
            Err(HelperError::new(
                Kind::Changed,
                "the settings were changed by something else in the meantime: open the window again",
            ))
        }
    }

    fn grub_d(&self) -> Vec<PathBuf> {
        safety::list(&self.cfg.path(GRUB_D))
            .into_iter()
            .filter(|p| p.extension().is_some_and(|e| e == "cfg"))
            .collect()
    }

    fn boot_base(&self) -> String {
        let mut all = sha256_file(&self.cfg.path(GRUB));
        for f in self.grub_d() {
            all.push_str(&f.to_string_lossy());
            all.push_str(&sha256_file(&f));
        }
        sha256_hex(all.as_bytes())
    }

    /// Effective values, and the keys a `grub.d` file sets over `/etc/default/grub`.
    fn grub_effective(&self) -> Result<(BTreeMap<String, String>, BTreeMap<String, String>)> {
        let mut vals = grub_values(&self.read(GRUB)?);
        let mut over = BTreeMap::new();
        for f in self.grub_d() {
            let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
            for (k, v) in grub_values(&std::fs::read_to_string(&f).unwrap_or_default()) {
                if safety::GRUB_KEYS.contains(&k.as_str()) {
                    over.insert(k.clone(), name.clone());
                }
                vals.insert(k, v);
            }
        }
        Ok((vals, over))
    }

    fn boot_state(&self) -> Result<Value> {
        let (vals, over) = self.grub_effective()?;
        let cfg = self.read(GRUB_CFG)?;
        let entries = parse_grub_cfg(&cfg);
        let def = vals.get("GRUB_DEFAULT").cloned().unwrap_or_else(|| "0".into());
        let current = entries.iter().find(|e| e.value == def || e.id == def || e.title == def || e.path == def.replace('>', " > "));
        let other: Vec<&str> =
            entries.iter().filter(|e| e.id.starts_with("osprober-")).map(|e| e.path.as_str()).collect();
        let osp_on = match vals.get("GRUB_DISABLE_OS_PROBER").map(String::as_str) {
            Some("true") => false,
            Some("false") => true,
            _ => !other.is_empty(),
        };
        let shown: BTreeMap<&str, &String> =
            safety::GRUB_KEYS.iter().filter_map(|k| Some((*k, vals.get(*k)?))).collect();
        Ok(json!({
            "service": SERVICE_VERSION,
            "base": self.boot_base(),
            "values": shown,
            "default_entry": current.map(|e| e.value.clone()).unwrap_or(def),
            "entries": entries.iter().map(|e| json!({
                "title": e.title, "id": e.id, "path": e.path, "value": e.value, "os": e.os,
            })).collect::<Vec<_>>(),
            // The boot loader shows its list for 10 seconds when another system is in it.
            "menu_forced": !other.is_empty(),
            "forced_timeout": 10,
            "os_prober": {
                "on": osp_on,
                "installed": self.cfg.path(Tool::OsProber.path()).exists(),
                "in_menu": other,
            },
            "overrides": over,
        }))
    }

    /// Request options to `GRUB_*` values. The default entry must exist in the current menu.
    fn boot_request(&self, o: &mut Options) -> Result<BTreeMap<String, String>> {
        let mut set = BTreeMap::new();
        let mut put = |k: &str, v: String| -> Result<()> {
            safety::check_grub(k, &v)?;
            set.insert(k.to_string(), v);
            Ok(())
        };
        let seconds = |v: Option<i64>, what: &str| match v {
            Some(n) if !(0..=999).contains(&n) => {
                Err(HelperError::invalid(format!("{what} must be 0 to 999 seconds")))
            }
            v => Ok(v),
        };
        if let Some(d) = o.text("default")? {
            let known = parse_grub_cfg(&self.read(GRUB_CFG)?).iter().any(|e| e.value == d);
            if !known {
                return Err(HelperError::invalid("this boot entry does not exist"));
            }
            put("GRUB_DEFAULT", d)?;
        }
        if let Some(menu) = o.flag("menu")? {
            put("GRUB_TIMEOUT_STYLE", if menu { "menu" } else { "hidden" }.into())?;
        }
        if let Some(n) = seconds(o.number("timeout")?, "the time to show the list")? {
            put("GRUB_TIMEOUT", n.to_string())?;
        }
        if let Some(n) = seconds(o.number("recordfail_timeout")?, "the time after a failed start")? {
            put("GRUB_RECORDFAIL_TIMEOUT", n.to_string())?;
        }
        if let Some(on) = o.flag("os_prober")? {
            put("GRUB_DISABLE_OS_PROBER", (!on).to_string())?;
        }
        if set.is_empty() {
            return Err(HelperError::invalid("no boot setting was given"));
        }
        Ok(set)
    }

    fn check_overrides(&self, set: &BTreeMap<String, String>) -> Result<()> {
        let (_, over) = self.grub_effective()?;
        match set.keys().find_map(|k| over.get_key_value(k)) {
            None => Ok(()),
            Some((k, f)) => Err(HelperError::failed(format!(
                "{k} is set in {GRUB_D}/{f}, which wins over {GRUB}: the change would have no effect"
            ))),
        }
    }

    /// Run `update-grub` and look at what it made.
    fn rebuild_boot_menu(&self) -> std::result::Result<(), String> {
        let out = self.runner.run(Tool::UpdateGrub, &[])?;
        if !out.ok {
            return Err(format!("update-grub failed: {}", out.why()));
        }
        match self.read(GRUB_CFG) {
            Ok(t) if parse_grub_cfg(&t).iter().any(|e| e.os) => Ok(()),
            Ok(_) => Err("update-grub made a boot menu without any system in it".into()),
            Err(e) => Err(e.message),
        }
    }

    /// Back up, write, rebuild the boot menu when asked; everything comes back on a problem.
    fn change(&self, kind: &str, changes: &[Change], rebuild: bool) -> Result<String> {
        let pairs: Vec<(Change, Option<store::FileMeta>)> = changes.iter().cloned().map(|c| (c, None)).collect();
        self.change_with_meta(kind, &pairs, rebuild)
    }

    fn change_with_meta(
        &self,
        kind: &str,
        changes: &[(Change, Option<store::FileMeta>)],
        rebuild: bool,
    ) -> Result<String> {
        let files = KINDS.iter().find(|k| k.0 == kind).map(|k| k.1).unwrap_or(&[]);
        let files: Vec<PathBuf> = files.iter().map(|f| self.cfg.path(f)).collect();
        let name = store::backup(&self.state_dir(), kind, &files)?;
        let cfg_path = self.cfg.path(GRUB_CFG);
        let old_cfg = if rebuild {
            let old = read_optional(&cfg_path)
                .map_err(|e| HelperError::failed(format!("{GRUB_CFG}: {e}")))?;
            Some(old.ok_or_else(|| HelperError::failed(format!("{GRUB_CFG} is missing")))?)
        } else {
            None
        };
        let applied = store::apply_with_meta(changes)?;
        let Some(old_cfg) = old_cfg else { return Ok(name) };
        if let Err(why) = self.rebuild_boot_menu() {
            let mut back = store::undo(&applied, why);
            // The menu that worked before is put back as it was, byte for byte.
            let same = std::fs::read(&cfg_path).is_ok_and(|b| b == old_cfg.as_bytes());
            if !same {
                if let Err(e) = store::write_atomic(&cfg_path, old_cfg.as_bytes(), 0o600) {
                    back.message.push_str(&format!(" The old boot menu could not be put back: {e}"));
                }
            }
            return Err(back);
        }
        Ok(name)
    }

    fn set_boot(&self, set: &BTreeMap<String, String>, base: &str) -> Result<Value> {
        self.check_base(base, &self.boot_base())?;
        self.check_overrides(set)?;
        let old = self.read(GRUB)?;
        let new = edit_grub(&old, set);
        if grub_values(&old) == grub_values(&new) {
            return Ok(json!({"changed": false, "backup": "", "base": self.boot_base()}));
        }
        let name = self.change("grub", &[Change::write(self.cfg.path(GRUB), new)], true)?;
        Ok(json!({"changed": true, "backup": name, "base": self.boot_base()}))
    }

    fn set_environment(
        &self,
        set: &BTreeMap<String, String>,
        remove: &[String],
        base: &str,
    ) -> Result<String> {
        self.check_base(base, &sha256_file(&self.cfg.path(ENVIRONMENT)))?;
        let new = edit_environment(&self.read(ENVIRONMENT)?, set, remove);
        self.change("environment", &[Change::write(self.cfg.path(ENVIRONMENT), new)], false)
    }

    fn name_base(&self) -> String {
        let h = |p: &str| sha256_file(&self.cfg.path(p));
        sha256_hex(format!("{}{}", h(HOSTNAME), h(HOSTS)).as_bytes())
    }

    /// `/etc/hostname` without comments.
    fn static_name(&self) -> Result<String> {
        let t = self.read(HOSTNAME)?;
        Ok(t.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or("").into())
    }

    fn set_name(&self, name: &str, base: &str) -> Result<Value> {
        self.check_base(base, &self.name_base())?;
        let old = self.static_name()?;
        if old == name {
            return Ok(json!({"changed": false, "name": name, "old": old, "backup": ""}));
        }
        // Accumulate all pending hostname aliases across repeated renames before reboot so
        // TidyHosts removes every intermediate name, not just the most recent one.
        let journal_path = self.state_dir().join("hostname.json");
        let prev_journal: Value = std::fs::read(&journal_path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let mut pending: Vec<String> = Vec::new();
        let mut push_alias = |s: &str| {
            if !s.is_empty() && s != name && safety::check_hostname(s).is_ok() && !pending.iter().any(|x| x == s) {
                pending.push(s.to_string());
            }
        };
        if let Some(arr) = prev_journal["pending"].as_array() {
            for item in arr.iter().filter_map(Value::as_str) {
                push_alias(item);
            }
        }
        if let Some(prev_old) = prev_journal["old"].as_str() {
            push_alias(prev_old);
        }
        push_alias(&old);
        if let Ok(running) = self.read("/proc/sys/kernel/hostname") {
            push_alias(running.trim());
        }
        // The running name stays resolvable until the restart; TidyHosts removes all pending aliases later.
        let mut names: Vec<&str> = vec![name];
        for p in &pending {
            names.push(p.as_str());
        }
        let hosts = edit_hosts(&self.read(HOSTS)?, &names, &[]);
        store::ensure_dir(&self.state_dir(), 0o755)
            .map_err(|e| HelperError::failed(e.to_string()))?;
        let journal = json!({"old": old, "pending": pending, "new": name, "time": store::unix_now()}).to_string();
        let backup = self.change(
            "hostname",
            &[
                Change::write(self.cfg.path(HOSTS), hosts),
                Change::write(journal_path, journal),
                Change::write(self.cfg.path(HOSTNAME), format!("{name}\n")),
            ],
            false,
        )?;
        Ok(json!({"changed": true, "name": name, "old": old, "backup": backup, "restart": true}))
    }

    fn tidy_hosts(&self) -> Result<bool> {
        let journal = self.state_dir().join("hostname.json");
        let v: Value = std::fs::read(&journal)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let name = self.static_name()?;
        let running = self.read("/proc/sys/kernel/hostname")?;
        if running.trim() != name {
            return Ok(false);
        }
        let mut stale: Vec<String> = Vec::new();
        let mut add_stale = |s: &str| {
            if !s.is_empty() && s != name && !stale.iter().any(|x| x == s) {
                stale.push(s.to_string());
            }
        };
        if let Some(arr) = v["pending"].as_array() {
            for item in arr.iter().filter_map(Value::as_str) {
                add_stale(item);
            }
        }
        if let Some(old) = v["old"].as_str() {
            add_stale(old);
        }
        if stale.is_empty() {
            return Ok(false);
        }
        let hosts = self.read(HOSTS)?;
        let remove_refs: Vec<&str> = stale.iter().map(String::as_str).collect();
        let new = edit_hosts(&hosts, &[&name], &remove_refs);
        if new == hosts {
            return Ok(false);
        }
        self.change(
            "hostname",
            &[Change::write(self.cfg.path(HOSTS), new), Change { path: journal, content: None }],
            false,
        )?;
        Ok(true)
    }

    fn restore_backup(&self, kind: &str, files: &[&str], name: &str) -> Result<String> {
        let dir = self.state_dir().join("backups").join(kind).join(name);
        let real = std::fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir());
        if !real {
            return Err(HelperError::invalid("this backup does not exist"));
        }
        let mut changes = Vec::new();
        for f in files {
            let fname = f.rsplit('/').next().unwrap_or(f);
            let from = dir.join(fname);
            // A file that did not exist then is left alone rather than deleted.
            if let Some(t) = read_optional(&from).map_err(|e| HelperError::failed(e.to_string()))? {
                let meta = store::read_backup_meta(&dir, fname);
                changes.push((Change::write(self.cfg.path(f), t), meta));
            }
        }
        if changes.is_empty() {
            return Err(HelperError::failed("this backup is empty"));
        }
        self.change_with_meta(kind, &changes, kind == "grub")
    }

    fn probe(&self) -> Result<Value> {
        let out = self.runner.run(Tool::OsProber, &[]).map_err(HelperError::failed)?;
        if !out.ok {
            return Err(HelperError::failed(format!("os-prober: {}", out.why())));
        }
        // DEVICE:LONG NAME:SHORT:TYPE
        let rows = out.stdout.lines().filter_map(|l| {
            let mut f = l.split(':');
            let (device, name) = (f.next()?, f.next()?);
            let short = f.next().unwrap_or("");
            Some(json!({"device": device, "name": if name.is_empty() { short } else { name }}))
        });
        Ok(Value::Array(rows.collect()))
    }

    /// What the managed file is now, without following a link.
    fn mitigations_held(&self) -> Result<Held> {
        let file = self.cfg.path(MITIGATIONS_CFG);
        let fail = |e: std::io::Error| HelperError::failed(format!("{MITIGATIONS_CFG}: {e}"));
        match std::fs::symlink_metadata(&file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Held::Nothing),
            Err(e) => Err(fail(e)),
            Ok(m) if m.file_type().is_symlink() => std::fs::read_link(&file).map(Held::Link).map_err(fail),
            Ok(m) if m.is_file() => std::fs::read(&file).map(Held::File).map_err(fail),
            Ok(_) => Err(HelperError::invalid(format!("{MITIGATIONS_CFG} is not a regular file"))),
        }
    }

    /// Kernel parameters of the next start, and the files after which they had the mitigations off.
    fn next_cmdline(&self, with_ours: bool) -> Result<(String, Vec<String>)> {
        let ours = self.cfg.path(MITIGATIONS_CFG);
        let mut files = vec![self.cfg.path(GRUB)];
        files.extend(self.grub_d().into_iter().filter(|f| with_ours || *f != ours));
        let mut vars = BTreeMap::new();
        let mut off = Vec::new();
        const KEYS: [&str; 2] = ["GRUB_CMDLINE_LINUX", "GRUB_CMDLINE_LINUX_DEFAULT"];
        for f in files {
            let text = read_optional(&f).map_err(|e| HelperError::failed(format!("{}: {e}", f.display())))?;
            for l in text.unwrap_or_default().lines() {
                let Some(k) = grub_key(l) else { continue };
                let v = expand_grub(&shell_value(l.split_once('=').map_or("", |x| x.1)), &vars);
                let name = f.to_string_lossy().into_owned();
                if KEYS.contains(&k) && !mitigations_on(&v) && !off.contains(&name) {
                    off.push(name);
                }
                vars.insert(k.to_string(), v);
            }
        }
        Ok((KEYS.iter().filter_map(|k| vars.get(*k)).cloned().collect::<Vec<_>>().join(" "), off))
    }

    /// `base` of the mitigations: which managed file the client saw.
    fn mitigations_base(held: &Held) -> String {
        match held {
            Held::Nothing => "absent".into(),
            Held::Link(_) => "symlink".into(),
            Held::File(b) => sha256_hex(b),
        }
    }

    fn mitigations_state(&self) -> Result<Value> {
        let cmdline = self.read("/proc/cmdline")?.trim().to_string();
        let now = mitigations_on(&cmdline);
        let held = self.mitigations_held()?;
        let next = mitigations_on(&self.next_cmdline(true)?.0);
        let (others, off) = self.next_cmdline(false)?;
        let mut count = BTreeMap::from(
            ["total", "mitigated", "vulnerable", "not_affected", "unknown"].map(|k| (k, 0)),
        );
        let mut rows = Vec::new();
        for f in safety::list(&self.cfg.path(CPU_VULNERABILITIES)) {
            let Ok(t) = std::fs::read_to_string(&f) else { continue };
            let low = t.trim().to_lowercase();
            let state = if low.starts_with("vulnerable") {
                "vulnerable"
            } else if low.starts_with("not affected") {
                "not_affected"
            } else if low.starts_with("mitigation:") {
                "mitigated"
            } else {
                "unknown"
            };
            for k in ["total", state] {
                *count.entry(k).or_default() += 1;
            }
            let name = f.file_name().unwrap_or_default().to_string_lossy();
            rows.push(json!({"name": name, "status": t.trim(), "state": state}));
        }
        let label = |on| if on { "On \u{2014} Safe Default" } else { "Off \u{2014} Max Performance" };
        let ours_off = matches!(&held, Held::File(b) if String::from_utf8_lossy(b)
            .lines()
            .any(|l| grub_key(l).is_some_and(|k| k.starts_with("GRUB_CMDLINE_LINUX"))
                && !mitigations_on(&shell_value(l.split_once('=').map_or("", |x| x.1)))));
        Ok(json!({
            "service": SERVICE_VERSION,
            "current_boot": now, "current_label": label(now),
            "cmdline": cmdline, "cmdline_token": mitigations_word(&cmdline),
            "next_boot": next, "next_label": label(next),
            "pending_reboot": now != next,
            "managed_file": self.cfg.path(MITIGATIONS_CFG),
            "managed_exists": matches!(held, Held::File(_)),
            "managed_is_link": matches!(held, Held::Link(_)),
            "managed_off": ours_off,
            "external_off": if mitigations_on(&others) { Vec::new() } else { off },
            "vulnerabilities": rows, "summary": count,
            "base": Self::mitigations_base(&held),
        }))
    }

    /// Put the managed file into a given state in one step.
    fn put_mitigations(&self, to: &Held) -> std::io::Result<()> {
        let file = self.cfg.path(MITIGATIONS_CFG);
        let remove = || match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
        match to {
            Held::Nothing => remove(),
            Held::Link(target) => remove().and_then(|()| std::os::unix::fs::symlink(target, &file)),
            Held::File(b) => {
                store::ensure_dir(&self.cfg.path(GRUB_D), 0o755)?;
                store::write_atomic(&file, b, 0o644)
            }
        }
    }

    /// Root's own copy of the managed file and the boot menu, with a note of what it was for.
    fn backup_mitigations(&self, held: &Held, menu: &[u8], enabled: bool) -> Result<PathBuf> {
        use std::os::unix::fs::DirBuilderExt;
        let fail = |e: std::io::Error| HelperError::failed(format!("the backup could not be made: {e}"));
        let top = self.cfg.path(MITIGATIONS_BACKUPS);
        store::ensure_dir(&top, 0o700).map_err(fail)?;
        let base = format!("mitigations-{}", store::local_stamp(store::unix_now()));
        let mut n = 1;
        let dir = loop {
            let d = top.join(if n == 1 { base.clone() } else { format!("{base}-{n}") });
            match std::fs::DirBuilder::new().mode(0o700).create(&d) {
                Ok(()) => break d,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 999 => n += 1,
                Err(e) => return Err(fail(e)),
            }
        };
        let note = json!({
            "time": store::unix_now(), "target": self.cfg.path(MITIGATIONS_CFG),
            "existed": matches!(held, Held::File(_)), "enabled": enabled,
        });
        let name = MITIGATIONS_CFG.rsplit('/').next().unwrap_or("");
        store::write_atomic(&dir.join("manifest.json"), note.to_string().as_bytes(), 0o600).map_err(fail)?;
        store::write_atomic(&dir.join("grub.cfg"), menu, 0o600).map_err(fail)?;
        if let Held::File(b) = held {
            store::write_atomic(&dir.join(name), b, 0o600).map_err(fail)?;
        }
        let mut all: Vec<PathBuf> = safety::list(&top);
        all.retain(|p| {
            p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("mitigations-"))
                && std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
        });
        while all.len() > KEEP_MITIGATIONS_BACKUPS {
            let _ = std::fs::remove_dir_all(all.remove(0));
        }
        Ok(dir)
    }

    fn set_mitigations(&self, enabled: bool, base: &str) -> Result<Value> {
        let held = self.mitigations_held()?;
        if matches!(held, Held::Link(_)) && !enabled {
            return Err(HelperError::invalid(format!("{MITIGATIONS_CFG} must not be a link")));
        }
        self.check_base(base, &Self::mitigations_base(&held))?;
        let want = if enabled { Held::Nothing } else { Held::File(MITIGATIONS_TEXT.into()) };
        if held == want {
            let state = self.mitigations_state()?;
            return Ok(json!({"changed": false, "backup": null, "output": "", "state": state}));
        }
        let menu_file = self.cfg.path(GRUB_CFG);
        let menu = std::fs::read(&menu_file).map_err(|e| HelperError::failed(format!("{GRUB_CFG}: {e}")))?;
        let backup = self.backup_mitigations(&held, &menu, enabled)?;
        let changed = self
            .put_mitigations(&want)
            .map_err(|e| format!("{MITIGATIONS_CFG} was not changed: {e}"))
            .and_then(|()| self.rebuild_boot_menu())
            .and_then(|()| {
                // The menu must really say what the files say now (another file may still win).
                let expected = mitigations_on(&self.next_cmdline(true).map_err(|e| e.message)?.0);
                match menu_mitigations_on(&self.read(GRUB_CFG).map_err(|e| e.message)?) {
                    Some(on) if on != expected => {
                        Err("update-grub did not put the setting into the boot menu".to_string())
                    }
                    _ => Ok(()),
                }
            });
        if let Err(why) = changed {
            let mut bad = Vec::new();
            bad.extend(self.put_mitigations(&held).err().map(|e| format!("{MITIGATIONS_CFG}: {e}")));
            if std::fs::read(&menu_file).ok().as_ref() != Some(&menu) {
                bad.extend(store::write_atomic(&menu_file, &menu, 0o600).err().map(|e| format!("{GRUB_CFG}: {e}")));
            }
            let end = if bad.is_empty() {
                "Nothing was changed (the old file and boot menu are back).".to_string()
            } else {
                format!("Putting the old state back also failed: {}", bad.join("; "))
            };
            return Err(HelperError::failed(format!("{why}. {end} Backup: {}", backup.display())));
        }
        Ok(json!({"changed": true, "backup": backup, "output": "", "state": self.mitigations_state()?}))
    }

    /// Files under `/etc/default/grub` and `/etc/default/grub.d/*.cfg` whose kernel cmdline
    /// effectively sets `sysctl.kernel.kexec_load_disabled=1`.
    fn kexec_locked_by_bootloader(&self) -> Result<Vec<String>> {
        let mut files = vec![self.cfg.path(GRUB)];
        files.extend(self.grub_d());
        let mut vars = BTreeMap::new();
        let mut locked_files = Vec::new();
        const KEYS: [&str; 2] = ["GRUB_CMDLINE_LINUX", "GRUB_CMDLINE_LINUX_DEFAULT"];
        for f in files {
            let text = read_optional(&f)
                .map_err(|e| HelperError::failed(format!("{}: {e}", f.display())))?;
            for l in text.unwrap_or_default().lines() {
                let Some(k) = grub_key(l) else { continue };
                let v = expand_grub(&shell_value(l.split_once('=').map_or("", |x| x.1)), &vars);
                vars.insert(k.to_string(), v);
                if KEYS.contains(&k) {
                    let combined = KEYS
                        .iter()
                        .filter_map(|kk| vars.get(*kk))
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(" ");
                    let last = combined
                        .split_whitespace()
                        .filter_map(|w| w.strip_prefix("sysctl.kernel.kexec_load_disabled="))
                        .next_back();
                    if last == Some("1") {
                        let name = f.to_string_lossy().into_owned();
                        if !locked_files.contains(&name) {
                            locked_files.push(name);
                        }
                    } else if last == Some("0") {
                        locked_files.clear();
                    }
                }
            }
        }
        Ok(locked_files)
    }

    fn set_kexec(&self, disabled: bool) -> Result<Value> {
        safety::check_sysctl_key(KEXEC_KEY)?;
        if !disabled {
            let locked_grub = self.kexec_locked_by_bootloader()?;
            if !locked_grub.is_empty() {
                return Err(HelperError::blocked(format!(
                    "kexec cannot be re-enabled because sysctl.kernel.kexec_load_disabled=1 is set in the boot loader configuration ({})",
                    locked_grub.join(", ")
                )));
            }
            let cmdline = read_optional(&self.cfg.path("/proc/cmdline"))
                .unwrap_or(None)
                .unwrap_or_default();
            let cmdline_locked = cmdline
                .split_whitespace()
                .filter_map(|w| w.strip_prefix("sysctl.kernel.kexec_load_disabled="))
                .next_back()
                == Some("1");
            if cmdline_locked && !self.cfg.path(GRUB).exists() && self.grub_d().is_empty() {
                return Err(HelperError::blocked(
                    "kexec cannot be re-enabled because this kernel booted with sysctl.kernel.kexec_load_disabled=1 and no GRUB configuration was found to override it",
                ));
            }
        }
        let fail = |e: std::io::Error| HelperError::failed(e.to_string());
        let conf = self.cfg.path(KEXEC_CONF);
        let content = disabled.then(|| format!("{KEXEC_KEY} = 1\n").into_bytes());
        if disabled {
            store::ensure_dir(&self.cfg.path("/etc/sysctl.d"), 0o755).map_err(fail)?;
        }
        let applied = store::apply(&[Change { path: conf, content }])?;
        let live = self.cfg.path("/proc/sys/kernel/kexec_load_disabled");
        // The kernel only lets this go from 0 to 1; going back needs a restart.
        if disabled {
            if let Err(e) = store::write_attr(&live, "1\n") {
                return Err(store::undo(&applied, format!("the kernel did not take the setting: {e}")));
            }
        }
        let now = std::fs::read_to_string(&live).unwrap_or_default().trim() == "1";
        Ok(json!({"disabled": disabled, "active_now": now, "restart": now != disabled}))
    }
}

fn text(v: Value) -> Reply {
    Reply::Text(v.to_string())
}

impl Service for SysProp {
    fn info(&self) -> &'static Info {
        &INFO
    }

    fn prepare(self: Arc<Self>, method: &str, body: &Body) -> Result<Prepared> {
        Ok(match method {
            "GetBootEntries" => {
                Prepared::new(Access::Read(READ), json!({}), move |_| self.boot_state().map(text))
            }
            "PreviewBootSettings" => {
                let (raw,): (HashMap<String, OwnedValue>,) = args(body)?;
                Prepared::new(Access::Read(READ), json!({}), move |_| {
                    let mut o = Options::new(raw);
                    let _ = o.text("base")?;
                    let set = self.boot_request(&mut o)?;
                    o.finish()?;
                    self.check_overrides(&set)?;
                    let old = self.read(GRUB)?;
                    Ok(Reply::Text(line_diff(GRUB, &old, &edit_grub(&old, &set))))
                })
            }
            "SetBootSettings" => {
                let (raw,): (HashMap<String, OwnedValue>,) = args(body)?;
                let mut o = Options::new(raw);
                let base = o.text("base")?.unwrap_or_default();
                let set = self.boot_request(&mut o)?;
                o.finish()?;
                Prepared::new(Access::Change(BOOT), json!(set), move |_| {
                    self.set_boot(&set, &base).map(text)
                })
            }
            "SetSystemEnvironment" => {
                type Env = (HashMap<String, String>, Vec<String>, Vec<String>, String);
                let (set, remove, confirmed, base): Env = args(body)?;
                let set: BTreeMap<String, String> = set.into_iter().collect();
                if set.len() + remove.len() == 0 || set.len() + remove.len() > 200 {
                    return Err(HelperError::invalid("1 to 200 variables can be changed at once"));
                }
                let mut risky = false;
                let all = set
                    .iter()
                    .map(|(k, v)| (k, Some(v.as_str())))
                    .chain(remove.iter().map(|k| (k, None)));
                for (k, v) in all {
                    safety::check_env_name(k)?;
                    if let Some(v) = v {
                        safety::check_env_value(k, v)?;
                        if remove.contains(k) {
                            return Err(HelperError::invalid(format!("{k} is both set and removed")));
                        }
                    }
                    if let Some(why) = safety::env_risk(k, v) {
                        if !confirmed.contains(k) {
                            return Err(HelperError::new(
                                Kind::NeedsConfirmation,
                                format!("{k} needs a confirmation: {why}"),
                            ));
                        }
                    }
                    risky |= !safety::env_is_plain(k);
                }
                let log = json!({"set": set.keys().collect::<Vec<_>>(), "remove": remove, "confirmed": confirmed});
                let action = if risky { ENV_RISKY } else { ENV };
                Prepared::new(Access::Change(action), log, move |_| {
                    self.set_environment(&set, &remove, &base).map(Reply::Text)
                })
            }
            "SetComputerName" => {
                let (name, base): (String, String) = args(body)?;
                safety::check_hostname(&name)?;
                Prepared::new(Access::Change(HOST), json!({"name": name}), move |_| {
                    self.set_name(&name, &base).map(text)
                })
            }
            "TidyHosts" => Prepared::new(Access::Change(TIDY), json!({}), move |_| {
                self.tidy_hosts().map(Reply::Bool)
            }),
            "ProbeOtherSystems" => Prepared::new(Access::Change(PROBE), json!({}), move |_| {
                self.probe().map(text)
            }),
            "ListBackups" => Prepared::new(Access::Read(READ), json!({}), move |_| {
                let v: BTreeMap<&str, Vec<String>> = KINDS
                    .iter()
                    .map(|(k, _)| (*k, store::list_backups(&self.state_dir(), k)))
                    .collect();
                Ok(text(json!(v)))
            }),
            "RestoreBackup" => {
                let (kind, name): (String, String) = args(body)?;
                safety::check_backup_name(&name)?;
                let (kind, files) = *KINDS
                    .iter()
                    .find(|k| k.0 == kind)
                    .ok_or_else(|| HelperError::invalid("unknown kind of backup"))?;
                Prepared::new(Access::Change(RESTORE), json!({"kind": kind, "name": name}), move |_| {
                    self.restore_backup(kind, files, &name).map(Reply::Text)
                })
            }
            "GetMitigations" => Prepared::new(Access::Read(READ), json!({}), move |_| {
                self.mitigations_state().map(text)
            }),
            "SetMitigations" => {
                let (enabled, base): (bool, String) = args(body)?;
                if base.is_empty() {
                    return Err(HelperError::invalid("base is missing"));
                }
                Prepared::new(Access::Change(MITIGATIONS), json!({"enabled": enabled}), move |_| {
                    self.set_mitigations(enabled, &base).map(text)
                })
            }
            "SetKexecDisabled" => {
                let (disabled,): (bool,) = args(body)?;
                Prepared::new(Access::Change(BOOT), json!({"disabled": disabled}), move |_| {
                    self.set_kexec(disabled).map(text)
                })
            }
            _ => return Err(not_supported(method)),
        })
    }
}

#[cfg(test)]
#[path = "../../tests/unit/src/services/sysprop__tests.rs"]
mod tests;
