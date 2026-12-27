//! `io.github.thanksos.Restore1`: restore points, on the user's click only.
//!
//! The list of points is not part of the interface: clients read the index below
//! `/var/lib/thanksos-restore/points`. A restore is scheduled here and carried out by the boot step of the
//! restore package at the next start.
//!
//! The one job slot is taken only after polkit said yes: a caller who leaves the password prompt open
//! holds nothing.

use super::{args, method, not_supported, Access, Bus, Event, Info, Method, Prepared, Reply, Service};
use crate::error::{HelperError, Kind, Result};
use crate::points::{self, Disk, JobLock, Points};
use crate::polkit::Caller;
use crate::runner::Runner;
use crate::Config;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use zbus::message::Body;

const CREATE: &str = "io.github.thanksos.restore.create";
const DELETE: &str = "io.github.thanksos.restore.delete";
const PIN: &str = "io.github.thanksos.restore.pin";
const CONFIGURE: &str = "io.github.thanksos.restore.configure";
const RESTORE: &str = "io.github.thanksos.restore.restore";
const BOOT_ONCE: &str = "io.github.thanksos.restore.bootonce";

const SERVICE_VERSION: &str = "1.1";
/// What this helper can do beyond 1.0; clients feature-detect, never compare versions.
const FEATURES: &[&str] = &["btrfs-v2", "instant-restore", "boot-once", "boot-entries", "apt-tx", "keep-identity"];

type Sig = &'static [(&'static str, &'static str)];
const REQUEST: Sig = &[("request", "s")];
const RESULT: Sig = &[("result", "s")];
const TOKEN: Sig = &[("token", "s")];

const METHODS: &[Method] = &[
    method("GetInfo", &[], &[("info", "s")]),
    method("Create", REQUEST, RESULT),
    method("Delete", REQUEST, RESULT),
    method("Pin", REQUEST, RESULT),
    method("Restore", REQUEST, RESULT),
    method("Describe", REQUEST, RESULT),
    method("BootOnce", REQUEST, RESULT),
    method("Configure", REQUEST, RESULT),
    method("CancelRestore", TOKEN, &[("cancelled", "b")]),
    method("Cancel", TOKEN, &[("stopping", "b")]),
];

pub static INFO: Info = Info {
    key: "restore",
    iface: "io.github.thanksos.Restore1",
    path: "/io/github/thanksos/Restore1",
    state_dir: points::STATE,
    methods: METHODS,
    signals: &[("Progress", &[("token", "s"), ("phase", "s"), ("percent", "d"), ("text", "s")])],
    properties: &[],
};

/// Methods that need the job slot.
const JOBS: &[&str] = &["Create", "Delete", "Restore", "BootOnce"];
const MAX_REQUEST: usize = 64 * 1024;
/// How long a short change waits for a job of the timer or the package manager.
const SHORT_WAIT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone)]
struct Job {
    token: String,
    uid: u32,
    op: String,
    cancelled: bool,
    phase: String,
    percent: f64,
}

#[derive(Default)]
struct Jobs {
    running: Option<Job>,
    /// Polkit is still being asked about these.
    waiting: Vec<Job>,
}

pub struct Restore {
    cfg: Config,
    runner: Arc<dyn Runner>,
    disk: Disk,
    jobs: Mutex<Jobs>,
    bus: Mutex<Option<Arc<dyn Bus>>>,
    /// `Describe` is open to everybody and may run `lsinitramfs`: rate-limited.
    describe_limit: super::RateLimit,
}

/// Open `Describe` calls: at most this many in `DESCRIBE_WINDOW`.
const DESCRIBE_MAX: usize = 8;
const DESCRIBE_WINDOW: Duration = Duration::from_secs(10);

/// Gives the job slot back, whatever happens.
struct Slot<'a>(&'a Restore, String);

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        self.0.jobs().running = None;
    }
}

impl Slot<'_> {
    fn emit(&self, phase: &str, percent: f64, text: &str) {
        self.0.emit(&self.1, phase, percent, text);
    }
}

impl Restore {
    pub fn new(cfg: Config, runner: Arc<dyn Runner>) -> Self {
        let disk = points::real_disk(&cfg);
        Self { cfg, runner, disk, jobs: Mutex::default(), bus: Mutex::default(), describe_limit: super::RateLimit::new(DESCRIBE_MAX, DESCRIBE_WINDOW) }
    }

    fn jobs(&self) -> MutexGuard<'_, Jobs> {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn points(&self) -> Points {
        Points::new(&self.cfg, self.runner.clone(), self.disk.clone())
    }

    fn emit(&self, token: &str, phase: &str, percent: f64, text: &str) {
        if let Some(j) = self.jobs().running.as_mut().filter(|j| j.token == token) {
            j.phase = phase.into();
            j.percent = percent;
        }
        let bus = self.bus.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(bus) = bus {
            bus.emit(&INFO, Event::Progress { token, phase, percent, text });
        }
    }

    /// Permission was given: take the slot, unless the caller cancelled or someone was faster.
    fn claim(&self, token: &str, uid: u32, op: &str) -> Result<Slot<'_>> {
        let mut jobs = self.jobs();
        let at = jobs.waiting.iter().position(|j| j.token == token && j.uid == uid && j.op == op);
        let Some(mut job) = at.map(|i| jobs.waiting.remove(i)) else {
            return Err(HelperError::failed("this request is not known any more"));
        };
        if job.cancelled {
            return Err(HelperError::new(Kind::Cancelled, "cancelled before it started; nothing was made"));
        }
        if jobs.running.is_some() {
            return points::busy();
        }
        job.phase = "prepare".into();
        jobs.running = Some(job);
        Ok(Slot(self, token.to_string()))
    }

    /// Only a running or waiting Create, and only the caller's own.
    fn cancel(&self, token: &str, uid: u32) -> bool {
        let mut jobs = self.jobs();
        let Jobs { running, waiting } = &mut *jobs;
        let mine = |j: &&mut Job| j.token == token && j.op == "Create" && (j.uid == uid || uid == 0);
        match running.iter_mut().chain(waiting.iter_mut()).find(mine) {
            Some(j) => {
                j.cancelled = true;
                true
            }
            None => false,
        }
    }

    fn info_json(&self) -> Value {
        let p = self.points();
        let job = self.jobs().running.clone();
        let esp_env = crate::bootmenu::esp_env_path(&self.cfg).is_some();
        let failed = points::read_json(&self.cfg.path(&format!("{}/failed.json", crate::trial::RUN_DIR)));
        json!({
            "version": SERVICE_VERSION,
            "engine": p.kind.name(),
            "engine_why": p.why,
            "methods": ["Create", "Delete", "Pin", "Restore", "Describe", "BootOnce", "Configure", "CancelRestore", "Cancel"],
            "busy": job.is_some(),
            "job": job.map(|j| json!({"op": j.op, "phase": j.phase, "percent": j.percent})),
            "pending": p.pending(),
            "layout": p.layout.name(),
            "trial": p.trial.as_ref().map(|t| json!({"id": t.id, "mode": t.mode})),
            "trial_failed": failed,
            "boot": {
                "grub": self.cfg.path("/boot/grub/grub.cfg").is_file(),
                "esp_env": esp_env,
                "tries": crate::bootmenu::esp_env(&self.cfg).map(|e| thanksos_btrfs::bootcount::tries(&e)),
                "previous_working": p.previous_working().and_then(|m| m["id"].as_str().map(str::to_string)),
                "trial_entries": p.kind == points::Kind::Btrfs && !p.separate_boot(),
                "trial_why_not": (p.kind == points::Kind::Btrfs && p.separate_boot()).then_some(crate::bootmenu::SEPARATE_BOOT),
            },
            "features": FEATURES,
        })
    }

    fn create(&self, c: &Caller, token: &str, text: &str, kind: &str, pinned: bool) -> Result<Value> {
        let slot = self.claim(token, c.uid, "Create")?;
        let p = self.points();
        if !p.enabled() {
            return Err(HelperError::new(
                Kind::ProtectionOff,
                "system protection is off: turn it on in Configure first",
            ));
        }
        let _lock = JobLock::take(&self.cfg, Duration::ZERO)?;
        slot.emit("prepare", 0.0, "Getting ready");
        let stop = || self.jobs().running.as_ref().is_some_and(|j| j.cancelled);
        let meta = p.create(text, kind, pinned, &|ph, pc, t| slot.emit(ph, pc, t), &stop)?;
        self.menu(&p);
        slot.emit("done", 100.0, meta["id"].as_str().unwrap_or(""));
        Ok(meta)
    }

    fn delete(&self, c: &Caller, token: &str, ids: &[String], elevated: bool) -> Result<Value> {
        let _slot = self.claim(token, c.uid, "Delete")?;
        let p = self.points();
        let _lock = JobLock::take(&self.cfg, Duration::ZERO)?;
        if !elevated {
            let pending_id = p.pending().and_then(|x| x["id"].as_str().map(str::to_string));
            for id in ids {
                if pending_id.as_deref() == Some(id.as_str()) {
                    return Err(HelperError::new(
                        Kind::Refused,
                        format!("restore point {id} is scheduled for restore: administrator authorization is required"),
                    ));
                }
                if p.get(id).is_some_and(|m| m["pinned"] == true) {
                    return Err(HelperError::new(
                        Kind::Refused,
                        format!("restore point {id} is pinned: administrator authorization is required"),
                    ));
                }
            }
        }
        let (mut gone, mut missing) = (Vec::new(), Vec::new());
        for id in ids {
            if p.get(id).is_none() && !p.exists(id)? {
                missing.push(id);
                continue;
            }
            if p.pending().is_some_and(|x| x["id"] == id.as_str()) {
                p.cancel_pending()?;
            }
            p.delete(id)?;
            gone.push(id);
        }
        if !gone.is_empty() {
            p.measure();
            // A deleted snapshot never stays in the boot menu.
            self.menu(&p);
        }
        Ok(json!({"deleted": gone, "missing": missing}))
    }

    fn restore(&self, c: &Caller, token: &str, id: &str, now: bool, keep_identity: Option<bool>) -> Result<Value> {
        let slot = self.claim(token, c.uid, "Restore")?;
        let mut p = self.points();
        if let Some(k) = keep_identity {
            p.settings.insert("keep_identity".into(), k.into());
        }
        let _lock = JobLock::take(&self.cfg, Duration::ZERO)?;
        if !now {
            return Ok(json!({"pending": p.schedule(id, c.uid, keep_identity)?, "restart_needed": true}));
        }
        // apt's and dpkg's own locks stay held for the whole swap: no package run can start in between.
        let _package_locks = self.instant_ok(&p)?;
        slot.emit("restore", 0.0, "Restoring the system");
        let log = |t: &str| slot.emit("restore", 50.0, t);
        let out = p.restore(id, None, &|ph, pc, t| slot.emit(ph, pc, t), &log)?;
        let mut res = out.result;
        res["finished"] = crate::store::unix_now_f64().into();
        res["by_uid"] = c.uid.into();
        res["requested"] = res["finished"].clone();
        if let Some(next) = &out.next_state_dir {
            points::write_json(&next.join("last-result.json"), &res, 0o644)?;
        }
        if res["ok"] != true {
            return Err(HelperError::failed(res["message"].as_str().unwrap_or("the restore did not finish").to_string()));
        }
        // The menu file of the running (old) root is the undo point's now: the restored system writes
        // its own at its first start (thanksos-snapshot-sync), never into the undo point.
        slot.emit("done", 100.0, id);
        let undo = res["undo_id"].as_str().map(str::to_string);
        Ok(json!({
            "done": true, "result": res, "undo_id": undo,
            "undo_label": undo.as_ref().map(|u| format!("@broken-{u}")), "restart_needed": true,
        }))
    }

    /// Rewrite the boot menu's snapshot entries after a change (best-effort: the next package run or
    /// start rewrites them too).
    fn menu(&self, p: &Points) {
        if let Err(e) = crate::bootmenu::refresh(p, &self.runner) {
            eprintln!("thanksos-helperd: the boot menu snapshot entries were not refreshed: {}", e.message);
        }
    }

    /// `when: "now"` only where it is safe at once: a btrfs system with `/boot` inside the root, no
    /// package manager at work (its locks are taken and returned, so none can start), and no container
    /// data in nested subvolumes that is in use. Anything that cannot be told refuses (the restore then
    /// runs at the next start, before the desktop).
    fn instant_ok(&self, p: &Points) -> Result<crate::store::PackageLocks> {
        let refuse = |why: &str| HelperError::new(Kind::Refused, format!("{why}; restore at the next start instead"));
        if p.kind != points::Kind::Btrfs {
            return Err(refuse("an instant restore needs a btrfs system"));
        }
        if p.separate_boot() {
            return Err(refuse("/boot is a separate partition, which a running system cannot swap safely"));
        }
        let locks = crate::store::PackageLocks::take(&self.cfg).map_err(|why| refuse(&why))?;
        let nested = p
            .nested(&self.cfg.path("/").to_string_lossy())
            .ok_or_else(|| refuse("the nested subvolumes could not be listed"))?;
        if !nested.is_empty() && p.trial.is_none() {
            return Err(refuse(&format!("nested subvolumes are in use ({})", nested.join(", "))));
        }
        Ok(locks)
    }

    /// The record of one snapshot for the window: what it holds, whether the boot menu can start it,
    /// and what changed since.
    /// Read-only: nothing is written (the initrd answers are not saved; only the authorized paths
    /// that rewrite the menu keep them).
    fn describe(&self, id: &str) -> Result<Value> {
        self.describe_limit.check("Describe")?;
        let p = self.points();
        let Some(meta) = p.info(id).or_else(|| p.get(id)) else {
            return Err(HelperError::new(Kind::NotFound, format!("there is no restore point {id}")));
        };
        let tree = p.tree(id)?;
        let bootable = match crate::bootmenu::menu_input_with(&p, &self.runner, crate::bootmenu::Cache::ReadOnly) {
            Ok(m) if m.all.iter().any(|s| s.id == id) => json!({"grub": true, "why_not": null}),
            Ok(m) if m.unsupported.is_some() => json!({"grub": false, "why_not": m.unsupported, "supported": false}),
            Ok(_) if p.kind != points::Kind::Btrfs => json!({"grub": false, "why_not": "only btrfs snapshots can be started"}),
            Ok(_) => json!({"grub": false, "why_not": "no kernel of this snapshot can start it as a trial"}),
            Err(e) => json!({"grub": false, "why_not": e.message}),
        };
        let diff = match meta["apt"]["changed"].clone() {
            Value::Null => crate::snapshot_modes::diff(&points::packages(&tree), &points::packages(&self.cfg.path("/"))),
            d => d,
        };
        let mut info = meta.clone();
        if let Some(o) = info.as_object_mut() {
            o.remove("planned");
        }
        Ok(json!({"info": info, "bootable": bootable, "diff": diff}))
    }

    /// Start a snapshot once at the next start (`id`), or go back to the current system (`"current"`).
    fn boot_once(&self, c: &Caller, token: &str, id: &str) -> Result<Value> {
        let _slot = self.claim(token, c.uid, "BootOnce")?;
        let _lock = JobLock::take(&self.cfg, Duration::ZERO)?;
        if crate::bootmenu::esp_env_path(&self.cfg).is_none() {
            return Err(HelperError::new(Kind::NotSupported, "this computer starts without an EFI system partition; use the boot menu instead"));
        }
        if id == "current" {
            crate::bootmenu::esp_reset(&self.cfg)?;
            return Ok(json!({"loader": "grub", "entry": null, "restart_needed": true}));
        }
        let p = self.points();
        let menu = crate::bootmenu::menu_input(&p, &self.runner)?;
        if let Some(why) = &menu.unsupported {
            return Err(HelperError::new(Kind::NotSupported, why.clone()));
        }
        if !menu.all.iter().any(|s| s.id == id) {
            return Err(HelperError::new(Kind::Refused, format!("snapshot {id} cannot be started from the boot menu")));
        }
        // The entry must be in the menu file the next start reads.
        crate::bootmenu::refresh(&p, &self.runner)?;
        let entry = format!("thanksos-snap-{id}");
        crate::bootmenu::esp_boot_once(&self.cfg, &entry)?;
        Ok(json!({"loader": "grub", "entry": entry, "restart_needed": true}))
    }

    fn configure(&self, settings: &serde_json::Map<String, Value>) -> Result<Value> {
        let _lock = JobLock::take(&self.cfg, SHORT_WAIT)?;
        let conf_path = self.cfg.path(points::CONF);
        let prev_conf = std::fs::read(&conf_path).ok();
        let now = points::save_settings(&self.cfg, settings)?;
        let timer = if settings.contains_key("schedule") || settings.contains_key("enabled") {
            match self.points().apply_schedule(&now) {
                Ok(t) => t,
                Err(e) => {
                    match &prev_conf {
                        Some(old) => {
                            let _ = crate::store::write_atomic(&conf_path, old, 0o644);
                        }
                        None => {
                            let _ = std::fs::remove_file(&conf_path);
                        }
                    }
                    return Err(e);
                }
            }
        } else {
            Value::Null
        };
        self.menu(&self.points());
        Ok(json!({"settings": now, "timer": timer}))
    }
}

/// The JSON object of a job request, and its token.
fn request(body: &Body) -> Result<(Value, String)> {
    let (text,): (String,) = args(body)?;
    if text.len() > MAX_REQUEST {
        return Err(HelperError::invalid("the request is too large"));
    }
    let v: Value = serde_json::from_str(&text)
        .ok()
        .filter(Value::is_object)
        .ok_or_else(|| HelperError::invalid("request must be a JSON object"))?;
    let token = check_token(v["token"].as_str().unwrap_or(""))?;
    Ok((v, token))
}

fn check_token(t: &str) -> Result<String> {
    if points::is_token(t) { Ok(t.into()) } else { Err(HelperError::invalid("token missing or not valid")) }
}

fn flag(v: &Value) -> Result<bool> {
    match v {
        Value::Null => Ok(false),
        Value::Bool(b) => Ok(*b),
        _ => Err(HelperError::invalid("pinned must be true or false")),
    }
}

fn text(v: Value) -> Reply {
    Reply::Text(v.to_string())
}

impl Service for Restore {
    fn info(&self) -> &'static Info {
        &INFO
    }

    /// A second job answers `Busy` at once, and `Cancel` must get through while one runs.
    fn locks_itself(&self) -> bool {
        true
    }

    fn connect(&self, bus: Arc<dyn Bus>) {
        *self.bus.lock().unwrap_or_else(PoisonError::into_inner) = Some(bus);
    }

    fn asking(&self, method: &str, request: &Value, caller: &Caller, open: bool) {
        let Some(token) = request["token"].as_str().filter(|_| JOBS.contains(&method)) else { return };
        if open {
            self.jobs().waiting.push(Job {
                token: token.into(),
                uid: caller.uid,
                op: method.into(),
                cancelled: false,
                phase: "authorize".into(),
                percent: 0.0,
            });
            self.emit(token, "authorize", 0.0, "Waiting for permission");
        } else {
            let mut jobs = self.jobs();
            let at = jobs.waiting.iter().position(|j| j.token == token && j.uid == caller.uid && j.op == method);
            at.map(|i| jobs.waiting.remove(i));
        }
    }

    fn prepare(self: Arc<Self>, method: &str, body: &Body) -> Result<Prepared> {
        // No password for nothing.
        if JOBS.contains(&method) && self.jobs().running.is_some() {
            return points::busy();
        }
        Ok(match method {
            "GetInfo" => Prepared::new(Access::Probe(None), json!({}), move |_| Ok(text(self.info_json()))),
            "Create" => {
                let (v, token) = request(body)?;
                let kind = match &v["type"] {
                    Value::Null => "Manual",
                    t => points::TYPES
                        .iter()
                        .find(|k| t == **k && **k != "Undo")
                        .ok_or_else(|| HelperError::invalid("unknown restore point type"))?,
                };
                let about = points::clean_description(&v["description"])?;
                let pinned = flag(&v["pinned"])?;
                let log = json!({"token": token, "type": kind, "description": about, "pinned": pinned});
                Prepared::new(Access::Change(CREATE), log, move |c| {
                    self.create(c, &token, &about, kind, pinned).map(text)
                })
            }
            "Delete" => {
                let (v, token) = request(body)?;
                let list = v["ids"].as_array().filter(|l| (1..=500).contains(&l.len()));
                let mut ids = list
                    .ok_or_else(|| HelperError::invalid("ids must be a list of restore point ids"))?
                    .iter()
                    .map(points::check_id)
                    .collect::<Result<Vec<_>>>()?;
                ids.sort();
                ids.dedup();
                let p = self.points();
                let pending_id = p.pending().and_then(|x| x["id"].as_str().map(str::to_string));
                let elevated = ids.iter().any(|id| {
                    pending_id.as_deref() == Some(id.as_str())
                        || p.get(id).is_some_and(|m| m["pinned"] == true)
                });
                let action = if elevated { RESTORE } else { DELETE };
                Prepared::new(Access::Change(action), json!({"token": token, "ids": ids}), move |c| {
                    self.delete(c, &token, &ids, elevated).map(text)
                })
            }
            "Pin" => {
                let (v, _) = request(body)?;
                let (id, pinned) = (points::check_id(&v["id"])?, flag(&v["pinned"])?);
                Prepared::new(Access::Change(PIN), json!({"id": id, "pinned": pinned}), move |_| {
                    let _lock = JobLock::take(&self.cfg, SHORT_WAIT)?;
                    self.points().set_pinned(&id, pinned).map(text)
                })
            }
            "Restore" => {
                let (v, token) = request(body)?;
                let id = points::check_id(&v["id"])?;
                let now = match v["when"].as_str() {
                    None if v["when"].is_null() => false,
                    Some("next_start") => false,
                    Some("now") => true,
                    _ => return Err(HelperError::invalid("when must be now or next_start")),
                };
                let keep = match &v["keep_identity"] {
                    Value::Null => None,
                    Value::Bool(b) => Some(*b),
                    _ => return Err(HelperError::invalid("keep_identity must be true or false")),
                };
                let log = json!({"token": token, "id": id, "when": if now { "now" } else { "next_start" }, "keep_identity": keep});
                Prepared::new(Access::Change(RESTORE), log, move |c| self.restore(c, &token, &id, now, keep).map(text))
            }
            "Describe" => {
                let (text_in,): (String,) = args(body)?;
                let v: Value = serde_json::from_str(&text_in).map_err(|_| HelperError::invalid("request must be a JSON object"))?;
                let id = points::check_id(&v["id"])?;
                Prepared::new(Access::Open, json!({"id": id}), move |_| self.describe(&id).map(text))
            }
            "BootOnce" => {
                let (v, token) = request(body)?;
                let id = match v["id"].as_str() {
                    Some("current") => "current".to_string(),
                    _ => points::check_id(&v["id"])?,
                };
                Prepared::new(Access::Change(BOOT_ONCE), json!({"token": token, "id": id}), move |c| {
                    self.boot_once(c, &token, &id).map(text)
                })
            }
            "Configure" => {
                let (v, _) = request(body)?;
                let settings = points::check_settings(&v["settings"])?;
                Prepared::new(Access::Change(CONFIGURE), json!({"settings": settings}), move |_| {
                    self.configure(&settings).map(text)
                })
            }
            "CancelRestore" => {
                let (token,): (String,) = args(body)?;
                check_token(&token)?;
                Prepared::new(Access::Change(RESTORE), json!({}), move |_| {
                    let _lock = JobLock::take(&self.cfg, SHORT_WAIT)?;
                    self.points().cancel_pending().map(Reply::Bool)
                })
            }
            "Cancel" => {
                let (token,): (String,) = args(body)?;
                let shown = super::brief(&token);
                Prepared::new(Access::Stop, json!({"token": shown}), move |c| {
                    Ok(Reply::Bool(self.cancel(&token, c.uid)))
                })
            }
            _ => return Err(not_supported(method)),
        })
    }
}

#[cfg(test)]
#[path = "../../tests/unit/src/services/restore__tests.rs"]
mod tests;
