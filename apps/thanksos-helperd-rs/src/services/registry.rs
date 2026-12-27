//! One request pipeline for every service, the list of services, and the main loop with the
//! idle exit that D-Bus activation expects.

use super::{
    accounts, chargelimit, diskmgmt, firewall, gpu, hwsetup, install, locale, memory, restore,
    sysprop, Access, Bus, Event, Info, Reply, Service,
};
use crate::error::{HelperError, Kind};
use crate::polkit::{authorize_with_details, build_details, identify, AuditLog, Authority, AutomationGate, BusAuthority, Gate};
use crate::runner::{Runner, SystemRunner};
use crate::Config;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, MessageIterator};
use zbus::fdo::RequestNameFlags;
use zbus::message::{Flags, Message, Type};
use zbus::zvariant::Value as ZValue;

/// Seconds without a request after which the helper exits; the bus starts it again on demand.
pub const IDLE_EXIT: Duration = Duration::from_secs(60);
/// Requests handled at the same time, overall and per caller (each may wait for a prompt).
const MAX_CALLS: usize = 32;
const MAX_CALLS_PER_SENDER: usize = 4;
/// `Access::Probe` calls per service, all callers together, in `PROBE_WINDOW`.
const PROBE_MAX: usize = 20;
const PROBE_WINDOW: Duration = Duration::from_secs(10);

/// In the order of `docs/MIGRATION-MAP.md`.
pub const SERVICES: &[&Info] = &[
    &firewall::INFO,
    &sysprop::INFO,
    &install::INFO,
    &restore::INFO,
    &accounts::INFO,
    &diskmgmt::INFO,
    &hwsetup::INFO,
    &gpu::INFO,
    &chargelimit::INFO,
    &locale::INFO,
    &memory::INFO,
];

/// Build one service by its key, or `all` of them.
pub fn create(which: &str, cfg: &Config, runner: Arc<dyn Runner>) -> Option<Vec<Arc<dyn Service>>> {
    let out: Vec<Arc<dyn Service>> = SERVICES
        .iter()
        .filter(|i| which == "all" || which == i.key)
        .filter_map(|i| {
            let (c, r) = (cfg.clone(), runner.clone());
            Some(match i.key {
                "firewall" => Arc::new(firewall::Firewall::new(c, r)) as Arc<dyn Service>,
                "sysprop" => Arc::new(sysprop::SysProp::new(c, r)),
                "accounts" => Arc::new(accounts::Accounts::new(c, r)),
                "restore" => Arc::new(restore::Restore::new(c, r)),
                "install" => Arc::new(install::Install::new(c, r)),
                "diskmgmt" => Arc::new(diskmgmt::DiskMgmt::new(c, r)),
                "hwsetup" => Arc::new(hwsetup::HwSetup::new(c, r)),
                "gpu" => Arc::new(gpu::Gpu::new(c, r)),
                "chargelimit" => Arc::new(chargelimit::ChargeLimit::new(c, r)),
                "locale" => Arc::new(locale::Locale::new(c, r)),
                "memory" => Arc::new(memory::Memory::new(c)),
                _ => return None,
            })
        })
        .collect();
    (!out.is_empty()).then_some(out)
}

/// What goes back to the caller when a request is not carried out.
#[derive(Debug)]
pub enum CallError {
    /// A standard `org.freedesktop.DBus.Error.*` error.
    Bus(&'static str, String),
    /// `<interface>.Error.<Kind>`.
    Helper(&'static str, HelperError),
}

impl CallError {
    pub fn name(&self) -> String {
        match self {
            CallError::Bus(n, _) => format!("org.freedesktop.DBus.Error.{n}"),
            CallError::Helper(iface, e) => format!("{iface}.Error.{}", e.kind.name()),
        }
    }
    pub fn message(&self) -> &str {
        match self {
            CallError::Bus(_, m) => m,
            CallError::Helper(_, e) => &e.message,
        }
    }
}

/// A finished request, and the service whose `Changed` signal is due.
#[derive(Debug)]
pub struct Done {
    pub reply: Reply,
    pub changed: Option<(&'static Info, &'static str)>,
}

impl Done {
    fn text(s: String) -> Self {
        Self { reply: Reply::Text(s), changed: None }
    }
}

struct Entry {
    service: Arc<dyn Service>,
    audit: AuditLog,
    /// One change at a time per service. Not held while a password prompt is open.
    lock: Mutex<()>,
    /// Shared budget of the `Access::Probe` queries of this service.
    probe: super::RateLimit,
}

pub struct Dispatcher {
    entries: Vec<Entry>,
    authority: Arc<dyn Authority>,
    gate: Arc<dyn Gate>,
    proc_dir: PathBuf,
}

impl Dispatcher {
    pub fn new(
        cfg: &Config,
        services: Vec<Arc<dyn Service>>,
        authority: Arc<dyn Authority>,
        gate: Arc<dyn Gate>,
    ) -> Self {
        let entries = services
            .into_iter()
            .map(|service| Entry {
                audit: AuditLog::new(&cfg.state_dir(service.info().state_dir)),
                service,
                lock: Mutex::new(()),
                probe: super::RateLimit::new(PROBE_MAX, PROBE_WINDOW),
            })
            .collect();
        Self { entries, authority, gate, proc_dir: cfg.path("/proc") }
    }

    pub fn infos(&self) -> impl Iterator<Item = &'static Info> + '_ {
        self.entries.iter().map(|e| e.service.info())
    }

    pub fn busy(&self) -> bool {
        self.entries.iter().any(|e| e.service.busy())
    }

    /// Carry out one method call from start to end.
    pub fn handle(&self, msg: &Message) -> Result<Done, CallError> {
        let h = msg.header();
        let path = h.path().map(|p| p.as_str()).unwrap_or("/");
        let member = h.member().map(|m| m.as_str()).unwrap_or("");
        let iface = h.interface().map(|i| i.as_str());
        let entry = self.entries.iter().find(|e| e.service.info().path == path);

        match (iface, member) {
            (Some("org.freedesktop.DBus.Peer"), "Ping") => {
                return Ok(Done { reply: Reply::Empty, changed: None })
            }
            (Some("org.freedesktop.DBus.Introspectable"), "Introspect") => {
                return introspect(self.infos(), path)
                    .map(Done::text)
                    .ok_or_else(|| CallError::Bus("UnknownObject", format!("no object at {path}")))
            }
            _ => {}
        }
        let entry = entry
            .ok_or_else(|| CallError::Bus("UnknownObject", format!("no object at {path}")))?;
        let info = entry.service.info();
        if iface == Some("org.freedesktop.DBus.Properties") {
            return property(info, member, msg);
        }
        if iface.is_some_and(|i| i != info.iface) {
            return Err(CallError::Bus("UnknownInterface", format!("only {} is here", info.iface)));
        }
        let spec = info
            .find(member)
            .ok_or_else(|| CallError::Bus("UnknownMethod", format!("no method {member}")))?;
        let body = msg.body();
        let want: String = spec.input.iter().map(|(_, t)| *t).collect();
        let got = body.signature().to_string_no_parens();
        if want != got {
            return Err(CallError::Bus(
                "InvalidArgs",
                format!("{member} takes ({want}), not ({got})"),
            ));
        }
        let helper = |e| CallError::Helper(info.iface, e);
        let name = spec.alias_of.unwrap_or(spec.name);
        let prepared = entry.service.clone().prepare(name, &body).map_err(helper)?;
        let sender = h.sender().map(|s| s.as_str());
        let caller = identify(&*self.authority, sender).map_err(helper)?;

        let log = |event: &str, action: &str, detail: &str| {
            entry.audit.write(event, &caller, name, action, &prepared.request, detail)
        };
        let details = build_details(&self.proc_dir, &caller, &[("thanksos.method", name)]);
        let ask = |action: &str| authorize_with_details(&*self.authority, &caller.sender, action, true, &details);
        // Both are refusals; they stand whether or not they can be recorded.
        let denied = |action: &str, e: HelperError| {
            let _ = log("denied", action, &e.to_string());
            helper(e)
        };
        let action = match prepared.access {
            Access::Open => {
                let reply = (prepared.run)(&caller).map_err(helper)?;
                return Ok(Done { reply, changed: None });
            }
            Access::Probe(action) => {
                // Polkit first, so callers that may not ask never use up the budget of those who may.
                if let Some(action) = action {
                    authorize_with_details(&*self.authority, &caller.sender, action, false, &details).map_err(helper)?;
                }
                entry.probe.check(name).map_err(helper)?;
                let reply = (prepared.run)(&caller).map_err(helper)?;
                return Ok(Done { reply, changed: None });
            }
            Access::Read(action) => {
                authorize_with_details(&*self.authority, &caller.sender, action, false, &details).map_err(helper)?;
                let _one = entry.lock.lock().unwrap_or_else(PoisonError::into_inner);
                let reply = (prepared.run)(&caller).map_err(helper)?;
                return Ok(Done { reply, changed: None });
            }
            Access::Watch(action) => {
                authorize_with_details(&*self.authority, &caller.sender, action, false, &details).map_err(helper)?;
                let reply = (prepared.run)(&caller).map_err(helper)?;
                return Ok(Done { reply, changed: None });
            }
            Access::ReadAsk(action) => {
                ask(action).map_err(|e| denied(action, e))?;
                log("read", action, "").map_err(|e| helper(unlogged(e)))?;
                let _one = entry.lock.lock().unwrap_or_else(PoisonError::into_inner);
                let reply = (prepared.run)(&caller).map_err(helper)?;
                return Ok(Done { reply, changed: None });
            }
            Access::Ask(action) => {
                self.gate.check(&caller).map_err(|e| denied(action, e))?;
                let yes = match ask(action) {
                    Ok(()) => true,
                    Err(e) if e.kind == Kind::NotAuthorized => false,
                    Err(e) => return Err(denied(action, e)),
                };
                let _ = log(if yes { "allowed" } else { "denied" }, action, "");
                return Ok(Done { reply: Reply::Bool(yes), changed: None });
            }
            Access::Stop => {
                self.gate.check(&caller).map_err(|e| denied("", e))?;
                let _ = log("stop", "", "");
                let reply = (prepared.run)(&caller).map_err(helper)?;
                return Ok(Done { reply, changed: None });
            }
            Access::Change(action) => {
                let service = &entry.service;
                self.gate.check(&caller).map_err(|e| denied(action, e))?;
                service.asking(name, &prepared.request, &caller, true);
                if let Err(e) = ask(action) {
                    service.asking(name, &prepared.request, &caller, false);
                    return Err(denied(action, e));
                }
                action
            }
            Access::Owner => "",
        };
        let _one = (!entry.service.locks_itself())
            .then(|| entry.lock.lock().unwrap_or_else(PoisonError::into_inner));
        // No record, no change.
        if let Err(e) = log("begin", action, "") {
            entry.service.asking(name, &prepared.request, &caller, false);
            return Err(helper(unlogged(e)));
        }
        let result = (prepared.run)(&caller);
        let (event, detail) = match &result {
            Ok(_) => ("done", String::new()),
            Err(e) => ("failed", e.to_string()),
        };
        let _ = entry.audit.write(event, &caller, name, action, &prepared.request, &detail);
        result
            .map(|reply| Done { reply, changed: info.sends_changed().then_some((info, name)) })
            .map_err(helper)
    }
}

fn unlogged(e: std::io::Error) -> HelperError {
    HelperError::failed(format!("the change log cannot be written, so nothing was changed: {e}"))
}

/// `org.freedesktop.DBus.Properties` over the fixed values of a service.
fn property(info: &'static Info, member: &str, msg: &Message) -> Result<Done, CallError> {
    let body = msg.body();
    let bad = || CallError::Bus("InvalidArgs", format!("wrong arguments for {member}"));
    let here = |iface: &str| {
        if iface == info.iface || iface.is_empty() {
            Ok(())
        } else {
            Err(CallError::Bus("UnknownInterface", format!("only {} is here", info.iface)))
        }
    };
    let reply = match member {
        "Get" => {
            let (iface, name): (String, String) = body.deserialize().map_err(|_| bad())?;
            here(&iface)?;
            let p = info.properties.iter().find(|p| p.0 == name);
            Reply::Property(p.ok_or_else(|| CallError::Bus("UnknownProperty", format!("no property {name}")))?.1)
        }
        "GetAll" => {
            let (iface,): (String,) = body.deserialize().map_err(|_| bad())?;
            here(&iface)?;
            Reply::Properties(info.properties)
        }
        "Set" => return Err(CallError::Bus("PropertyReadOnly", "nothing can be set here".into())),
        _ => return Err(CallError::Bus("UnknownMethod", format!("no method {member}"))),
    };
    Ok(Done { reply, changed: None })
}

/// Introspection data for an object, or for the folders above it.
pub fn introspect(mut infos: impl Iterator<Item = &'static Info>, path: &str) -> Option<String> {
    let mut xml = String::from("<node>\n");
    let all: Vec<&Info> = infos.by_ref().collect();
    if let Some(info) = all.iter().find(|i| i.path == path) {
        let _ = writeln!(xml, " <interface name=\"{}\">", info.iface);
        // The old contract of one service has arguments without names.
        let arg = |name: &str| if name.is_empty() { String::new() } else { format!(" name=\"{name}\"") };
        for m in info.methods {
            let _ = write!(xml, "  <method name=\"{}\">", m.name);
            for (dir, list) in [("in", m.input), ("out", m.output)] {
                for (name, ty) in list {
                    let _ = write!(xml, "<arg type=\"{ty}\"{} direction=\"{dir}\"/>", arg(name));
                }
            }
            xml.push_str("</method>\n");
        }
        for (signal, list) in info.signals {
            let _ = write!(xml, "  <signal name=\"{signal}\">");
            for (name, ty) in *list {
                let _ = write!(xml, "<arg type=\"{ty}\"{}/>", arg(name));
            }
            xml.push_str("</signal>\n");
        }
        for (name, _) in info.properties {
            let _ = writeln!(xml, "  <property name=\"{name}\" type=\"s\" access=\"read\"/>");
        }
        xml.push_str(" </interface>\n");
    } else {
        let prefix = format!("{}/", path.trim_end_matches('/'));
        let mut children: Vec<&str> = all
            .iter()
            .filter_map(|i| i.path.strip_prefix(&prefix))
            .filter_map(|r| r.split('/').next())
            .collect();
        children.sort_unstable();
        children.dedup();
        if children.is_empty() {
            return None;
        }
        for c in children {
            let _ = writeln!(xml, " <node name=\"{c}\"/>");
        }
    }
    xml.push_str("</node>\n");
    Some(xml)
}

fn answer(conn: &Connection, msg: &Message, result: Result<Done, CallError>) {
    let h = msg.header();
    let silent = h.primary().flags().contains(Flags::NoReplyExpected);
    // A caller that went away is not an error of the helper.
    let _ = match &result {
        Ok(d) => {
            let sent = match &d.reply {
                _ if silent => Ok(()),
                Reply::Empty => conn.reply(&h, &()),
                Reply::Text(s) => conn.reply(&h, s),
                Reply::Bool(b) => conn.reply(&h, b),
                Reply::U32(n) => conn.reply(&h, n),
                Reply::U64(n) => conn.reply(&h, n),
                Reply::Property(v) => conn.reply(&h, &ZValue::from(*v)),
                Reply::Properties(all) => {
                    let map: HashMap<&str, ZValue<'_>> = all.iter().map(|(k, v)| (*k, ZValue::from(*v))).collect();
                    conn.reply(&h, &map)
                }
            };
            if let Some((info, what)) = d.changed {
                let _ = conn.emit_signal(None::<&str>, info.path, info.iface, "Changed", &(what,));
            }
            sent
        }
        Err(_) if silent => Ok(()),
        Err(e) => conn.reply_error(&h, e.name(), &e.message()),
    };
}

/// The connection as a running job sees it.
struct Line(Connection);

impl Bus for Line {
    fn emit(&self, info: &'static Info, event: Event<'_>) {
        let cut = |s: &str, n: usize| s.chars().take(n).collect::<String>();
        let (c, to) = (&self.0, None::<&str>);
        // A client that went away is not an error of the job.
        let _ = match event {
            Event::Progress { token, phase, percent, text } => {
                c.emit_signal(to, info.path, info.iface, "Progress", &(token, phase, percent, cut(text, 300)))
            }
            Event::Output { token, line } => {
                c.emit_signal(to, info.path, info.iface, "Output", &(token, cut(line, 2000)))
            }
            Event::Step { token, phase, package, percent, text } => {
                c.emit_signal(to, info.path, info.iface, "Step", &(token, phase, package, percent, cut(text, 300)))
            }
            Event::Transfer { token, data } => {
                c.emit_signal(to, info.path, info.iface, "Transfer", &(token, cut(data, 8000)))
            }
            Event::Question { destination, token, qid, questions } => {
                let dest = destination.filter(|s| s.starts_with(':'));
                c.emit_signal(dest, info.path, info.iface, "Question", &(token, qid, questions))
            }
        };
    }

    fn has_name(&self, name: &str) -> bool {
        let bus = "org.freedesktop.DBus";
        self.0
            .call_method(Some(bus), "/org/freedesktop/DBus", Some(bus), "NameHasOwner", &(name,))
            .and_then(|m| m.body().deserialize::<bool>())
            .unwrap_or(false)
    }
}

static STOP: AtomicBool = AtomicBool::new(false);
static STOP_PIPE_WR: AtomicI32 = AtomicI32::new(-1);

extern "C" fn on_signal(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
    let fd = STOP_PIPE_WR.load(Ordering::Relaxed);
    if fd >= 0 {
        let byte = 1u8;
        // SAFETY: `write(2)` of 1 byte to a non-blocking pipe fd is async-signal-safe.
        unsafe {
            let _ = libc::write(fd, (&byte as *const u8).cast(), 1);
        }
    }
}

enum Control {
    Call(Message),
    Stop,
}

/// Self-pipe bridge turning async-signal-safe `on_signal` into an immediate `Control::Stop`
/// message on the main loop's channel so `serve()` sleeps with 0.0 wakeups/s at idle.
struct StopPipe {
    pipe_wr: &'static AtomicI32,
    wr: libc::c_int,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl StopPipe {
    fn install(tx: Sender<Control>) -> Option<Self> {
        Self::install_on(&STOP_PIPE_WR, &STOP, tx)
    }

    fn install_on(pipe_wr: &'static AtomicI32, stop_flag: &AtomicBool, tx: Sender<Control>) -> Option<Self> {
        let mut fds = [-1 as libc::c_int; 2];
        // SAFETY: `fds` is a valid 2-int buffer; O_CLOEXEC prevents leaking to child commands.
        if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
            return None;
        }
        let (rd, wr) = (fds[0], fds[1]);
        // Make only the write end non-blocking so `on_signal` never blocks; `rd` blocks with 0 wakeups.
        // SAFETY: `wr` is a valid open pipe fd.
        let fl = unsafe { libc::fcntl(wr, libc::F_GETFL) };
        if fl < 0 || unsafe { libc::fcntl(wr, libc::F_SETFL, fl | libc::O_NONBLOCK) } != 0 {
            unsafe {
                libc::close(rd);
                libc::close(wr);
            }
            return None;
        }
        if pipe_wr
            .compare_exchange(-1, wr, Ordering::AcqRel, Ordering::Relaxed)
            .is_err()
        {
            unsafe {
                libc::close(rd);
                libc::close(wr);
            }
            return None;
        }
        if stop_flag.load(Ordering::Acquire) {
            let _ = tx.send(Control::Stop);
        }
        let thread = std::thread::Builder::new()
            .name("helperd-sig".into())
            .spawn(move || {
                let mut buf = [0u8; 16];
                loop {
                    // SAFETY: `rd` is owned by this thread until exit; `buf` is valid writable memory.
                    let n = unsafe { libc::read(rd, buf.as_mut_ptr().cast(), buf.len()) };
                    if n > 0 {
                        if tx.send(Control::Stop).is_err() {
                            break;
                        }
                    } else if n == 0
                        || std::io::Error::last_os_error().raw_os_error() != Some(libc::EINTR)
                    {
                        break;
                    }
                }
                // SAFETY: `rd` is exclusively owned by this thread.
                unsafe {
                    libc::close(rd);
                }
            })
            .ok();
        if thread.is_none() {
            let _ = pipe_wr.compare_exchange(wr, -1, Ordering::AcqRel, Ordering::Relaxed);
            unsafe {
                libc::close(rd);
                libc::close(wr);
            }
            return None;
        }
        Some(Self { pipe_wr, wr, thread })
    }
}

impl Drop for StopPipe {
    fn drop(&mut self) {
        let _ = self.pipe_wr.compare_exchange(self.wr, -1, Ordering::AcqRel, Ordering::Relaxed);
        // Closing the write end wakes the blocking reader with EOF so it exits cleanly.
        // SAFETY: `self.wr` is owned by `StopPipe` and no longer published in `pipe_wr`.
        unsafe {
            libc::close(self.wr);
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct InFlight {
    running: Arc<(Mutex<HashMap<String, usize>>, Condvar)>,
    sender: String,
}

impl Drop for InFlight {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.running;
        let mut map = lock.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(n) = map.get_mut(&self.sender) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                map.remove(&self.sender);
            }
        }
        if map.is_empty() {
            cvar.notify_all();
        }
    }
}

/// Answer requests until nothing was asked for `idle`, or the connection ends.
/// `claim` is false on a direct (non-bus) connection, which has no names to own.
pub fn serve(conn: &Connection, disp: Arc<Dispatcher>, idle: Duration, claim: bool) -> Result<(), String> {
    // Listen before the names are ours: the first request may arrive right after.
    let messages = MessageIterator::from(conn);
    let (tx, rx) = channel::<Control>();
    let _stop_pipe = StopPipe::install(tx.clone());
    std::thread::spawn(move || {
        for m in messages.map_while(Result::ok) {
            if m.message_type() == Type::MethodCall && tx.send(Control::Call(m)).is_err() {
                break;
            }
        }
    });
    if claim {
        for info in disp.infos() {
            conn.request_name_with_flags(info.iface, RequestNameFlags::DoNotQueue.into())
                .map_err(|e| format!("the bus name {} is not available: {e}", info.iface))?;
        }
    }
    let bus: Arc<dyn Bus> = Arc::new(Line(conn.clone()));
    for e in &disp.entries {
        e.service.connect(bus.clone());
        e.service.start();
    }
    let running: Arc<(Mutex<HashMap<String, usize>>, Condvar)> = Arc::new((Mutex::default(), Condvar::new()));
    let count = |r: &(Mutex<HashMap<String, usize>>, Condvar)| {
        r.0.lock().unwrap_or_else(PoisonError::into_inner).values().sum::<usize>()
    };
    let mut last = Instant::now();
    let mut leaving = false;
    // Give the names back first, then answer what was already on its way.
    let release = || {
        if claim {
            for info in disp.infos() {
                let _ = conn.release_name(info.iface);
            }
        }
    };
    loop {
        // Checked on every turn, not only when the line is quiet: a steady stream of requests
        // must not keep a stop signal waiting.
        if STOP.load(Ordering::Relaxed) {
            if !leaving {
                release();
                leaving = true;
            }
            if count(&running) == 0 {
                break;
            }
        }
        // Sleep for the exact remaining idle window (0.0 wakeups/s while idle); signals wake
        // `rx` immediately via `StopPipe` sending `Control::Stop`.
        let wait = if leaving {
            Duration::from_millis(200)
        } else {
            idle.saturating_sub(last.elapsed())
        };
        match rx.recv_timeout(wait) {
            Ok(Control::Stop) => {
                if !leaving {
                    release();
                    leaving = true;
                }
                if count(&running) == 0 {
                    break;
                }
            }
            Ok(Control::Call(msg)) => {
                last = Instant::now();
                let sender = msg.header().sender().map(|s| s.to_string()).unwrap_or_default();
                {
                    let mut map = running.0.lock().unwrap_or_else(PoisonError::into_inner);
                    let total: usize = map.values().sum();
                    let own = map.entry(sender.clone()).or_default();
                    if total >= MAX_CALLS || *own >= MAX_CALLS_PER_SENDER {
                        if *own == 0 {
                            map.remove(&sender);
                        }
                        drop(map);
                        let e = CallError::Bus("LimitsExceeded", "too many open requests".into());
                        answer(conn, &msg, Err(e));
                        continue;
                    }
                    *own += 1;
                }
                let guard = InFlight { running: running.clone(), sender };
                let (w_conn, w_disp, w_msg) = (conn.clone(), disp.clone(), msg.clone());
                if std::thread::Builder::new()
                    .spawn(move || {
                        let _guard = guard;
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            w_disp.handle(&w_msg)
                        }))
                        .unwrap_or_else(|_| {
                            Err(CallError::Bus("Failed", "internal helper error".into()))
                        });
                        answer(&w_conn, &w_msg, result);
                    })
                    .is_err()
                {
                    let e = CallError::Bus("LimitsExceeded", "worker thread unavailable".into());
                    answer(conn, &msg, Err(e));
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if count(&running) > 0 || disp.busy() {
                    last = Instant::now();
                } else if leaving {
                    break;
                } else if last.elapsed() >= idle {
                    release();
                    leaving = true;
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    // A change may still be writing (the connection ended under it): wait on Condvar (0 polling).
    {
        let (lock, cvar) = &*running;
        let mut map = lock.lock().unwrap_or_else(PoisonError::into_inner);
        while !map.is_empty() {
            map = cvar.wait(map).unwrap_or_else(PoisonError::into_inner);
        }
    }
    for e in &disp.entries {
        e.service.stop();
    }
    Ok(())
}

/// Linux capability bit positions (`<linux/capability.h>`).
pub mod cap {
    pub const CHOWN: u32 = 0;
    pub const DAC_OVERRIDE: u32 = 1;
    pub const DAC_READ_SEARCH: u32 = 2;
    pub const FOWNER: u32 = 3;
    pub const FSETID: u32 = 4;
    pub const SETGID: u32 = 6;
    pub const SETUID: u32 = 7;
    pub const NET_ADMIN: u32 = 12;
    pub const IPC_LOCK: u32 = 14;
    pub const SYS_PTRACE: u32 = 19;
    pub const SYS_ADMIN: u32 = 21;
    pub const SYS_RESOURCE: u32 = 24;
    pub const AUDIT_WRITE: u32 = 29;
    pub const PERFMON: u32 = 38;
    pub const BPF: u32 = 39;

    pub const fn mask(caps: &[u32]) -> u64 {
        let mut m = 0u64;
        let mut i = 0;
        while i < caps.len() {
            m |= 1u64 << caps[i];
            i += 1;
        }
        m
    }
}

/// Minimal capability set retained by each `--service <key>` worker before D-Bus registration.
/// Package/system services (`install`, `cleanup`, `restore`) run dpkg maintainer scripts and full
/// btrfs restores under `thanksos-helperd-pkg@.service`, so they return `None` (no extra drop).
pub fn service_cap_mask(key: &str) -> Option<u64> {
    use cap::*;
    match key {
        "firewall" => Some(mask(&[
            NET_ADMIN,
            BPF,
            PERFMON,
            SYS_RESOURCE,
            DAC_READ_SEARCH,
            SYS_PTRACE,
        ])),
        "sysprop" => Some(mask(&[
            SYS_ADMIN,
            IPC_LOCK,
            DAC_OVERRIDE,
            DAC_READ_SEARCH,
            CHOWN,
            FOWNER,
            SYS_PTRACE,
        ])),
        "accounts" => Some(mask(&[
            DAC_OVERRIDE,
            DAC_READ_SEARCH,
            CHOWN,
            FOWNER,
            FSETID,
            SETUID,
            SETGID,
            AUDIT_WRITE,
            SYS_PTRACE,
        ])),
        "diskmgmt" => Some(mask(&[
            SYS_ADMIN,
            DAC_OVERRIDE,
            DAC_READ_SEARCH,
            FOWNER,
            SYS_PTRACE,
        ])),
        "hwsetup" => Some(mask(&[NET_ADMIN, DAC_OVERRIDE, SYS_PTRACE])),
        "gpu" => Some(mask(&[SYS_ADMIN, DAC_OVERRIDE, SYS_PTRACE])),
        "chargelimit" => Some(mask(&[DAC_OVERRIDE, SYS_PTRACE])),
        "locale" => Some(mask(&[DAC_OVERRIDE, CHOWN, FOWNER, SYS_PTRACE])),
        "memory" => Some(mask(&[DAC_OVERRIDE, SYS_PTRACE])),
        "install" | "restore" | "all" => None,
        _ => Some(0),
    }
}

#[repr(C)]
struct CapHeader {
    version: u32,
    pid: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct CapData {
    effective: u32,
    permitted: u32,
    inheritable: u32,
}

const LINUX_CAPABILITY_VERSION_3: u32 = 0x2008_0522;

fn narrow_cap_data(cur: [CapData; 2], keep: u64) -> [CapData; 2] {
    let lo = keep as u32;
    let hi = (keep >> 32) as u32;
    [
        CapData {
            effective: cur[0].effective & lo,
            permitted: cur[0].permitted & lo,
            inheritable: cur[0].inheritable & lo,
        },
        CapData {
            effective: cur[1].effective & hi,
            permitted: cur[1].permitted & hi,
            inheritable: cur[1].inheritable & hi,
        },
    ]
}

/// Drop bounding (best-effort when `CAP_SETPCAP` is present) and effective/permitted/inheritable
/// capability sets to `keep` before spawning worker threads or connecting to D-Bus.
pub fn drop_caps_to(keep: u64) -> Result<(), String> {
    let hdr = CapHeader { version: LINUX_CAPABILITY_VERSION_3, pid: 0 };
    let mut data = [CapData::default(); 2];
    // SAFETY: valid v3 capget header + 2-element CapData buffer for current thread.
    if unsafe { libc::syscall(libc::SYS_capget, &hdr as *const CapHeader, data.as_mut_ptr()) } != 0 {
        return Err(format!("capget failed: {}", std::io::Error::last_os_error()));
    }
    // Best-effort bounding set drop (only succeeds when CAP_SETPCAP is currently effective).
    for c in 0u32..64 {
        if (keep & (1u64 << c)) == 0 {
            // SAFETY: PR_CAPBSET_DROP takes a capability index and returns EINVAL past CAP_LAST_CAP.
            let rc = unsafe { libc::prctl(libc::PR_CAPBSET_DROP, c as libc::c_ulong, 0, 0, 0) };
            if rc != 0 {
                let err = std::io::Error::last_os_error().raw_os_error();
                if err == Some(libc::EINVAL) || err == Some(libc::EPERM) {
                    break;
                }
            }
        }
    }
    let next = narrow_cap_data(data, keep);
    // SAFETY: valid v3 capset header + 2-element narrowed CapData buffer.
    if unsafe { libc::syscall(libc::SYS_capset, &hdr as *const CapHeader, next.as_ptr()) } != 0 {
        return Err(format!("capset failed: {}", std::io::Error::last_os_error()));
    }
    Ok(())
}

/// Connect to the system bus and serve.
pub fn run_system(which: &str, cfg: Config) -> Result<(), String> {
    if which == "accounts" {
        accounts::harden_process_memory();
    }
    if let Some(keep) = service_cap_mask(which) {
        drop_caps_to(keep)?;
    }
    let services = create(which, &cfg, Arc::new(SystemRunner))
        .ok_or_else(|| format!("unknown service {which:?}"))?;
    // SAFETY: `on_signal` is an `extern "C"` handler that only stores to an atomic, which is
    // async-signal-safe.
    unsafe {
        let handler = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
        libc::signal(libc::SIGTERM, handler);
        libc::signal(libc::SIGINT, handler);
    }
    let conn = Connection::system().map_err(|e| format!("no system bus: {e}"))?;
    let authority = Arc::new(BusAuthority::new(conn.clone()));
    let gate = Arc::new(AutomationGate::new(&cfg));
    let disp = Arc::new(Dispatcher::new(&cfg, services, authority, gate));
    serve(&conn, disp, IDLE_EXIT, true)
}

#[cfg(test)]
#[path = "../../tests/unit/src/services/registry__tests.rs"]
mod tests;
