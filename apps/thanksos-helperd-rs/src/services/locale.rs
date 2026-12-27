//! `io.github.thanksos.Locale1`: make one more regional format available.
//!
//! One checked name from the C library's own list becomes the one argument of one fixed program.

use super::{args, brief, method, not_supported, Access, Info, Method, Prepared, Reply, Service};
use crate::error::{HelperError, Kind, Result};
use crate::runner::{Runner, Tool};
use crate::{store, Config};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use zbus::message::Body;

const ACTION: &str = "io.github.thanksos.locale.add";
const SERVICE_VERSION: &str = "1.1";
const SUPPORTED: &str = "/usr/share/i18n/SUPPORTED";
/// Shared with the language step of the package helper and with the old helper.
pub const LOCK: &str = "/run/thanksos-settings-locale.lock";
const LOCK_WAIT: Duration = Duration::from_secs(60);

const METHODS: &[Method] = &[
    method("GetInfo", &[], &[("info", "s")]),
    method("AddLocale", &[("name", "s")], &[("result", "s")]),
];

pub static INFO: Info = Info {
    key: "locale",
    iface: "io.github.thanksos.Locale1",
    path: "/io/github/thanksos/Locale1",
    state_dir: "thanksos-settings",
    methods: METHODS,
    signals: &[],
    properties: &[],
};

/// `uk`, `uk_UA`, `sr_RS@latin`: language, territory and modifier, no codeset.
fn is_name(s: &str) -> bool {
    let lower = |t: &str, min: usize, max: usize| {
        (min..=max).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_lowercase())
    };
    let (base, modifier) = s.split_once('@').map_or((s, None), |(a, b)| (a, Some(b)));
    let (lang, country) = base.split_once('_').map_or((base, None), |(a, b)| (a, Some(b)));
    lower(lang, 2, 3)
        && country.is_none_or(|c| c.len() == 2 && c.bytes().all(|b| b.is_ascii_uppercase()))
        && modifier.is_none_or(|m| lower(m, 2, 10))
}

/// `uk_UA` gives `uk_UA.UTF-8`, `sr_RS@latin` gives `sr_RS.UTF-8@latin`: the spelling of the C
/// library's list, looked up there.
pub fn check_name(cfg: &Config, name: &str) -> Result<String> {
    if !is_name(name) {
        return Err(HelperError::invalid(format!("not a locale name: {:?}", brief(name))));
    }
    let (base, modifier) = name.split_once('@').map_or((name, String::new()), |(a, b)| (a, format!("@{b}")));
    let full = format!("{base}.UTF-8{modifier}");
    let list = std::fs::read(cfg.path(SUPPORTED)).unwrap_or_default();
    let known = String::from_utf8_lossy(&list)
        .lines()
        .any(|l| matches!(l.split_whitespace().collect::<Vec<_>>()[..], [n, "UTF-8"] if n == full));
    if known {
        Ok(full)
    } else {
        Err(HelperError::invalid(format!("{name} is not in the C library's list of locales that can be made")))
    }
}

/// Run `work` while no other locale is being made.
pub fn one_at_a_time<T>(cfg: &Config, work: impl FnOnce() -> Result<T>) -> Result<T> {
    let file = cfg.path(LOCK);
    let lock = store::ensure_dir(file.parent().unwrap_or(Path::new("/")), 0o755)
        .and_then(|()| store::lock(&file, LOCK_WAIT))
        .map_err(|e| HelperError::failed(format!("the lock file cannot be used: {e}")))?;
    match lock {
        Some(_held) => work(),
        None => Err(HelperError::new(Kind::Failed, "another format is being added; try again in a minute")),
    }
}

pub struct Locale {
    cfg: Config,
    runner: Arc<dyn Runner>,
}

impl Locale {
    pub fn new(cfg: Config, runner: Arc<dyn Runner>) -> Self {
        Self { cfg, runner }
    }

    fn installed(&self, full: &str) -> bool {
        // `locale -a` writes uk_UA.utf8.
        let want = full.replace(".UTF-8", ".utf8").to_ascii_lowercase();
        self.runner.run(Tool::Locale, &["-a"]).is_ok_and(|o| {
            o.ok && o.stdout.split_whitespace().any(|l| l.to_ascii_lowercase().replace(".utf-8", ".utf8") == want)
        })
    }

    fn add(&self, full: &str) -> Result<Value> {
        let out = one_at_a_time(&self.cfg, || self.runner.run(Tool::LocaleGen, &[full]).map_err(HelperError::failed))?;
        if !out.ok {
            return Err(HelperError::failed(format!("locale-gen: {}", out.why().lines().last().unwrap_or(""))));
        }
        if !self.installed(full) {
            return Err(HelperError::failed(format!(
                "locale-gen succeeded, but {full} is not present in `locale -a`"
            )));
        }
        let detail: String = out.stdout.trim().lines().last().unwrap_or("done").chars().take(200).collect();
        Ok(json!({"added": full, "already": false, "detail": detail}))
    }
}

impl Service for Locale {
    fn info(&self) -> &'static Info {
        &INFO
    }

    fn prepare(self: Arc<Self>, method: &str, body: &Body) -> Result<Prepared> {
        Ok(match method {
            "GetInfo" => Prepared::new(Access::Open, json!({}), |_| {
                Ok(Reply::Text(json!({"version": SERVICE_VERSION, "generator": Tool::LocaleGen.path()}).to_string()))
            }),
            "AddLocale" => {
                let (name,): (String,) = args(body)?;
                let full = check_name(&self.cfg, &name)?;
                // Whether it is installed is looked at only after polkit said yes, so a refused
                // caller never learns it (the clients ask only for a missing locale anyway).
                Prepared::new(Access::Change(ACTION), json!({"locale": full}), move |_| {
                    if self.installed(&full) {
                        return Ok(Reply::Text(json!({"added": full, "already": true, "detail": "already installed"}).to_string()));
                    }
                    self.add(&full).map(|v| Reply::Text(v.to_string()))
                })
            }
            _ => return Err(not_supported(method)),
        })
    }
}

#[cfg(test)]
#[path = "../../tests/unit/src/services/locale__tests.rs"]
mod tests;
