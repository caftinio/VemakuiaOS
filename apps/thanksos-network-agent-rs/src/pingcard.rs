//! Live multi-server ping & link card for the Network & Internet flyout.
//!
//! Six fixed targets are probed concurrently, and ONLY while the flyout is on screen:
//! a round starts when the flyout opens, on the card's Re-ping button and every
//! [`AUTO_REFRESH`] while it stays open. Closing the flyout bumps the round generation, so
//! the few in-flight probes (each bounded to ~3 s) finish on their own and their late results
//! are dropped: no timers, threads or traffic while the flyout is hidden.
//!
//! - Router / DNS 1.1.1.1 / DNS 8.8.8.8: ICMP (`ping -n -c 3 -i 0.2 -W 1`): RTT, jitter, loss.
//! - Three regional cloud endpoints: TCP connect RTT on port 443 (3 samples, 1.2 s timeout),
//!   which works even where ICMP is filtered.
//!
//! Everything that reads text (`/proc/net/route`, `/sys/class/net/*/speed`, `ping` output) goes
//! through small pure parsers with unit tests.

use std::fs;
use std::net::{Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::state::NetState;

/// Re-probe interval while the flyout stays open.
pub const AUTO_REFRESH: Duration = Duration::from_secs(10);
/// TCP connect timeout per sample.
pub const TCP_TIMEOUT: Duration = Duration::from_millis(1200);
/// Samples per TCP target.
pub const TCP_SAMPLES: usize = 3;

/// Wakes the UI loop after a probe finishes (writes to its self-pipe).
pub type Notify = Arc<dyn Fn() + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Icmp,
    Tcp(u16),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub label: &'static str,
    /// Host name or IP; empty when unknown (no default route for the Router slot).
    pub host: String,
    pub method: Method,
    pub router: bool,
}

/// Grid order: left column = ICMP (Router, two DNS anycast), right column = TCP regions.
pub fn targets(gateway: Option<Ipv4Addr>) -> Vec<Target> {
    let t = |label, host: &str, method, router| Target {
        label,
        host: host.to_string(),
        method,
        router,
    };
    vec![
        t("Router", &gateway.map(|g| g.to_string()).unwrap_or_default(), Method::Icmp, true),
        t("EU Central (FRA)", "ec2.eu-central-1.amazonaws.com", Method::Tcp(443), false),
        t("DNS 1.1.1.1", "1.1.1.1", Method::Icmp, false),
        t("EU West (DUB)", "ec2.eu-west-1.amazonaws.com", Method::Tcp(443), false),
        t("DNS 8.8.8.8", "8.8.8.8", Method::Icmp, false),
        t("US East (VA)", "ec2.us-east-1.amazonaws.com", Method::Tcp(443), false),
    ]
}

/// Index of the probe whose jitter / loss feeds the summary badge (internet path via 1.1.1.1).
pub const PRIMARY: usize = 2;
/// Fallback summary source when the primary has no result yet.
pub const ROUTER: usize = 0;

// ---------------------------------------------------------------------------------------------
// Pure parsers
// ---------------------------------------------------------------------------------------------

/// Default IPv4 route from `/proc/net/route`: `(iface, gateway)`, lowest metric wins.
pub fn parse_default_gateway(text: &str) -> Option<(String, Ipv4Addr)> {
    const RTF_UP: u32 = 0x1;
    const RTF_GATEWAY: u32 = 0x2;
    let mut best: Option<(u32, String, Ipv4Addr)> = None;
    for line in text.lines().skip(1) {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 8 {
            continue;
        }
        let hex = |s: &str| u32::from_str_radix(s, 16).ok();
        let (Some(dest), Some(gw), Some(flags), Some(mask)) = (hex(f[1]), hex(f[2]), hex(f[3]), hex(f[7])) else {
            continue;
        };
        let metric: u32 = f[6].parse().unwrap_or(u32::MAX);
        if dest != 0 || mask != 0 || flags & RTF_UP == 0 || flags & RTF_GATEWAY == 0 || gw == 0 {
            continue;
        }
        // The kernel prints the address in host (little-endian) byte order.
        let ip = Ipv4Addr::from(gw.to_le_bytes());
        if best.as_ref().is_none_or(|(m, _, _)| metric < *m) {
            best = Some((metric, f[0].to_string(), ip));
        }
    }
    best.map(|(_, i, g)| (i, g))
}

/// `/sys/class/net/<iface>/speed` in Mbps; `None` for `-1`, `0`, junk or unreadable.
pub fn parse_link_speed(text: &str) -> Option<u32> {
    let v: i64 = text.trim().parse().ok()?;
    (v > 0 && v < 10_000_000).then_some(v as u32)
}

/// `1000 Mbps`, `2.5 Gbps`, `10 Gbps`.
pub fn format_speed(mbps: u32) -> String {
    if mbps < 2500 {
        return format!("{mbps} Mbps");
    }
    let g = f64::from(mbps) / 1000.0;
    if (g - g.round()).abs() < 1e-9 {
        format!("{} Gbps", g.round() as u64)
    } else {
        format!("{:.1} Gbps", g)
    }
}

/// Header text: `Ethernet · 1000 Mbps`, `Wi-Fi · 72%`, `No default route`.
pub fn link_label(iface: Option<&str>, wifi_signal: Option<u8>, speed: Option<u32>) -> String {
    match (iface, wifi_signal, speed) {
        (None, _, _) => "No default route".into(),
        (Some(_), Some(sig), _) => format!("Wi-Fi \u{b7} {}%", sig.min(100)),
        (Some(_), None, Some(mbps)) => format!("Ethernet \u{b7} {}", format_speed(mbps)),
        (Some(_), None, None) => "Ethernet".into(),
    }
}

/// One finished probe.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProbeResult {
    /// Average RTT; `None` when every sample was lost.
    pub rtt_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub loss_pct: f64,
}

impl ProbeResult {
    pub fn timed_out(&self) -> bool {
        self.rtt_ms.is_none()
    }
}

fn num_before(text: &str, key: &str) -> Option<f64> {
    let idx = text.find(key)?;
    let head = text[..idx].trim_end();
    let start = head
        .rfind(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map_or(0, |i| i + 1);
    head[start..].parse().ok()
}

/// iputils / busybox `ping` summary: loss, avg RTT and jitter (`mdev`, else `(max-min)/2`).
pub fn parse_ping_output(text: &str) -> Option<ProbeResult> {
    let sent = num_before(text, " packets transmitted")?;
    let recv = num_before(text, " received").or_else(|| num_before(text, " packets received"))?;
    let loss = num_before(text, "% packet loss").unwrap_or_else(|| {
        if sent > 0.0 {
            ((sent - recv) / sent * 100.0).max(0.0)
        } else {
            100.0
        }
    });
    if recv <= 0.0 {
        return Some(ProbeResult { rtt_ms: None, jitter_ms: None, loss_pct: 100.0 });
    }
    let stats = text.lines().find_map(|l| {
        let (lhs, rhs) = l.split_once('=')?;
        if !lhs.contains("min/avg/max") {
            return None;
        }
        let nums: Vec<f64> = rhs
            .trim()
            .trim_end_matches("ms")
            .trim()
            .split('/')
            .filter_map(|v| v.trim().parse().ok())
            .collect();
        (nums.len() >= 3).then_some(nums)
    })?;
    let jitter = stats.get(3).copied().unwrap_or((stats[2] - stats[0]) / 2.0);
    Some(ProbeResult { rtt_ms: Some(stats[1]), jitter_ms: Some(jitter), loss_pct: loss })
}

/// TCP samples (`None` = failed / timed out) → average RTT, mean absolute deviation, loss.
pub fn aggregate_tcp(samples: &[Option<f64>]) -> ProbeResult {
    let ok: Vec<f64> = samples.iter().flatten().copied().collect();
    let total = samples.len().max(1) as f64;
    let loss = (samples.len() - ok.len()) as f64 / total * 100.0;
    if ok.is_empty() {
        return ProbeResult { rtt_ms: None, jitter_ms: None, loss_pct: 100.0 };
    }
    let avg = ok.iter().sum::<f64>() / ok.len() as f64;
    let jitter = ok.iter().map(|v| (v - avg).abs()).sum::<f64>() / ok.len() as f64;
    ProbeResult { rtt_ms: Some(avg), jitter_ms: Some(jitter), loss_pct: loss }
}

// ---------------------------------------------------------------------------------------------
// Tiers & text
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Good,
    Fair,
    Bad,
}

impl Tier {
    pub fn as_str(self) -> &'static str {
        match self {
            Tier::Good => "good",
            Tier::Fair => "fair",
            Tier::Bad => "bad",
        }
    }
}

/// Green < 30 ms (Router < 5 ms), amber up to 75 ms (Router up to 30 ms), crimson above,
/// on any loss and on timeout.
pub fn rtt_tier(r: &ProbeResult, router: bool) -> Tier {
    let Some(rtt) = r.rtt_ms else {
        return Tier::Bad;
    };
    if r.loss_pct > 0.0 {
        return Tier::Bad;
    }
    let (good, fair) = if router { (5.0, 30.0) } else { (30.0, 75.0) };
    if rtt < good {
        Tier::Good
    } else if rtt <= fair {
        Tier::Fair
    } else {
        Tier::Bad
    }
}

/// Summary badge tier: any loss is crimson; jitter < 5 ms green, < 15 ms amber.
pub fn jitter_tier(r: &ProbeResult) -> Tier {
    if r.timed_out() {
        return Tier::Bad;
    }
    match (r.loss_pct > 0.0, r.jitter_ms) {
        (true, _) | (false, None) => Tier::Bad,
        (false, Some(j)) if j < 5.0 => Tier::Good,
        (false, Some(j)) if j < 15.0 => Tier::Fair,
        _ => Tier::Bad,
    }
}

/// `<0.1 ms`, `0.4 ms`, `9.5 ms`, `12 ms`, `116 ms`.
pub fn format_ms(ms: f64) -> String {
    if ms < 0.05 {
        "<0.1 ms".into()
    } else if ms < 10.0 {
        format!("{ms:.1} ms")
    } else {
        format!("{} ms", ms.round() as i64)
    }
}

fn format_pct(p: f64) -> String {
    format!("{}%", p.round() as i64)
}

/// Value column text for a finished probe.
pub fn value_text(r: &ProbeResult) -> String {
    match r.rtt_ms {
        None => "timeout".into(),
        Some(ms) if r.loss_pct > 0.0 => format!("{} \u{b7} {}", format_ms(ms), format_pct(r.loss_pct)),
        Some(ms) => format_ms(ms),
    }
}

/// Badge text: `Jitter 0.8 ms · 0% loss`.
pub fn summary_text(r: &ProbeResult) -> String {
    match r.jitter_ms {
        Some(j) => format!("Jitter {} \u{b7} {} loss", format_ms(j), format_pct(r.loss_pct)),
        None => format!("Jitter \u{2014} \u{b7} {} loss", format_pct(r.loss_pct)),
    }
}

// ---------------------------------------------------------------------------------------------
// Probe runners (worker threads)
// ---------------------------------------------------------------------------------------------

fn run_icmp(host: &str) -> Result<ProbeResult, &'static str> {
    let out = Command::new("ping")
        .args(["-n", "-c", "3", "-i", "0.2", "-W", "1", "-w", "3", host])
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|_| "no ping")?;
    parse_ping_output(&String::from_utf8_lossy(&out.stdout)).ok_or("n/a")
}

fn resolve(host: &str, port: u16) -> Option<SocketAddr> {
    let addrs: Vec<SocketAddr> = (host, port).to_socket_addrs().ok()?.collect();
    addrs.iter().find(|a| a.is_ipv4()).or(addrs.first()).copied()
}

fn run_tcp(host: &str, port: u16) -> Result<ProbeResult, &'static str> {
    let addr = resolve(host, port).ok_or("no DNS")?;
    let samples: Vec<Option<f64>> = (0..TCP_SAMPLES)
        .map(|_| {
            let t0 = Instant::now();
            TcpStream::connect_timeout(&addr, TCP_TIMEOUT)
                .ok()
                .map(|_s| t0.elapsed().as_secs_f64() * 1000.0)
        })
        .collect();
    Ok(aggregate_tcp(&samples))
}

// ---------------------------------------------------------------------------------------------
// Board: shared state between UI loop and probe threads
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Probe {
    Idle,
    Probing,
    Done(ProbeResult),
    Failed(&'static str),
}

#[derive(Debug, Clone)]
struct Slot {
    probe: Probe,
    /// Last finished result, kept on screen while a re-probe runs (no flicker to `...`).
    last: Option<ProbeResult>,
}

#[derive(Debug)]
struct Shared {
    gen: u64,
    slots: Vec<Slot>,
    inflight: usize,
    dirty: bool,
}

/// One row of the rendered grid.
#[derive(Debug, Clone, PartialEq)]
pub struct PingRow {
    pub label: String,
    pub value: String,
    /// `None` = neutral colour (probing / unavailable).
    pub tier: Option<Tier>,
}

/// Everything the flyout needs to paint the card.
#[derive(Debug, Clone, PartialEq)]
pub struct PingCardData {
    pub link: String,
    pub button: &'static str,
    pub running: bool,
    pub summary: Option<(String, Tier)>,
    pub rows: Vec<PingRow>,
}

pub const BTN_FIRST: &str = "Ping All";
pub const BTN_AGAIN: &str = "Re-ping";
pub const BTN_RUNNING: &str = "Pinging\u{2026}";

pub struct PingBoard {
    shared: Arc<Mutex<Shared>>,
    targets: Vec<Target>,
    link_iface: Option<String>,
    link_speed: Option<u32>,
    next_auto: Option<Instant>,
    active: bool,
    /// Rounds started since launch (status / tests).
    rounds: u64,
    /// Fenced / test mode: fixed sample results, no network, no threads.
    mock: bool,
}

impl PingBoard {
    pub fn new(mock: bool) -> Self {
        let targets = targets(None);
        let slots = targets.iter().map(|_| Slot { probe: Probe::Idle, last: None }).collect();
        Self {
            shared: Arc::new(Mutex::new(Shared { gen: 0, slots, inflight: 0, dirty: false })),
            targets,
            link_iface: None,
            link_speed: None,
            next_auto: None,
            active: false,
            rounds: 0,
            mock,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Probes still running for the current round.
    pub fn running(&self) -> bool {
        self.lock().inflight > 0
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Take the "new result arrived" flag.
    pub fn take_dirty(&self) -> bool {
        std::mem::take(&mut self.lock().dirty)
    }

    fn read_link(&mut self) {
        let route = fs::read_to_string("/proc/net/route").unwrap_or_default();
        let gw = parse_default_gateway(&route);
        self.link_iface = gw.as_ref().map(|(i, _)| i.clone());
        self.link_speed = self.link_iface.as_deref().and_then(|i| {
            fs::read_to_string(Path::new("/sys/class/net").join(i).join("speed"))
                .ok()
                .and_then(|t| parse_link_speed(&t))
        });
        self.targets = targets(gw.map(|(_, g)| g));
    }

    fn mock_results() -> [ProbeResult; 6] {
        let r = |rtt: f64, jit: f64| ProbeResult { rtt_ms: Some(rtt), jitter_ms: Some(jit), loss_pct: 0.0 };
        [r(0.4, 0.1), r(26.6, 0.9), r(9.4, 0.8), r(45.9, 0.7), r(16.1, 0.2), r(116.0, 0.3)]
    }

    /// Start a probe round (flyout opened, button, auto refresh). Returns `false` when a round
    /// is already running.
    pub fn start_round(&mut self, notify: &Notify) -> bool {
        if self.running() {
            return false;
        }
        self.active = true;
        self.rounds += 1;
        self.next_auto = if self.mock { None } else { Some(Instant::now() + AUTO_REFRESH) };
        if self.mock {
            self.link_iface = Some("enp5s0".into());
            self.link_speed = Some(1000);
            self.targets = targets(Some(Ipv4Addr::new(192, 168, 1, 1)));
            let mut g = self.lock();
            g.gen += 1;
            for (slot, res) in g.slots.iter_mut().zip(Self::mock_results()) {
                slot.probe = Probe::Done(res);
                slot.last = Some(res);
            }
            g.dirty = true;
            return true;
        }
        self.read_link();
        self.launch(notify);
        true
    }

    /// Spawn one worker per target of the current round.
    fn launch(&mut self, notify: &Notify) {
        self.active = true;
        let gen = {
            let mut g = self.lock();
            g.gen += 1;
            g.inflight = self.targets.iter().filter(|t| !t.host.is_empty()).count();
            for (slot, t) in g.slots.iter_mut().zip(&self.targets) {
                slot.probe = if t.host.is_empty() { Probe::Failed("no route") } else { Probe::Probing };
            }
            g.gen
        };
        for (idx, t) in self.targets.iter().enumerate() {
            if t.host.is_empty() {
                continue;
            }
            let shared = Arc::clone(&self.shared);
            let notify = Arc::clone(notify);
            let target = t.clone();
            let spawned = thread::Builder::new()
                .name("thanksos-ping".into())
                .stack_size(128 * 1024)
                .spawn(move || {
                    let res = match target.method {
                        Method::Icmp => run_icmp(&target.host),
                        Method::Tcp(port) => run_tcp(&target.host, port),
                    };
                    let mut g = shared.lock().unwrap_or_else(|p| p.into_inner());
                    if g.gen != gen {
                        return; // the flyout closed or a newer round started
                    }
                    g.inflight = g.inflight.saturating_sub(1);
                    let slot = &mut g.slots[idx];
                    match res {
                        Ok(r) => {
                            slot.probe = Probe::Done(r);
                            slot.last = Some(r);
                        }
                        Err(why) => slot.probe = Probe::Failed(why),
                    }
                    g.dirty = true;
                    drop(g);
                    notify();
                });
            if spawned.is_err() {
                let mut g = self.lock();
                g.inflight = g.inflight.saturating_sub(1);
                g.slots[idx].probe = Probe::Failed("n/a");
            }
        }
    }

    /// Flyout closed: forget the round so late results are dropped; no auto refresh.
    pub fn stop(&mut self) {
        let mut g = self.lock();
        g.gen += 1;
        g.inflight = 0;
        g.dirty = false;
        drop(g);
        self.next_auto = None;
        self.active = false;
    }

    /// Auto refresh due now (only between rounds).
    pub fn auto_due(&self, now: Instant) -> bool {
        self.active && !self.running() && self.next_auto.is_some_and(|t| now >= t)
    }

    /// Poll timeout until the next auto refresh; `None` when nothing is scheduled. While a round
    /// runs the worker threads wake the loop themselves.
    pub fn wait_ms(&self, now: Instant) -> Option<i32> {
        if !self.active || self.running() {
            return None;
        }
        let t = self.next_auto?;
        Some(t.saturating_duration_since(now).as_millis().min(i32::MAX as u128) as i32)
    }

    fn wifi_signal(&self, state: &NetState) -> Option<u8> {
        let iface = self.link_iface.as_deref()?;
        if let Some(ap) = state.aps.iter().find(|a| a.active && a.device == iface) {
            return Some(ap.signal);
        }
        None
    }

    pub fn card(&self, state: &NetState) -> PingCardData {
        let g = self.lock();
        let running = g.inflight > 0;
        let any_result = g.slots.iter().any(|s| s.last.is_some());
        let rows = self
            .targets
            .iter()
            .zip(&g.slots)
            .map(|(t, s)| {
                let shown = match (&s.probe, s.last) {
                    (Probe::Done(r), _) => Some(*r),
                    (Probe::Probing, Some(r)) => Some(r),
                    _ => None,
                };
                let (value, tier) = match (shown, &s.probe) {
                    (Some(r), _) => (value_text(&r), Some(rtt_tier(&r, t.router))),
                    (None, Probe::Probing) => ("...".to_string(), None),
                    (None, Probe::Failed(why)) => ((*why).to_string(), None),
                    (None, _) => ("\u{2014}".to_string(), None),
                };
                PingRow { label: t.label.to_string(), value, tier }
            })
            .collect();
        let pick = |i: usize| {
            let slot = g.slots.get(i)?;
            match (&slot.probe, slot.last) {
                (Probe::Done(r), _) => Some(*r),
                (Probe::Probing, Some(r)) => Some(r),
                _ => None,
            }
        };
        let summary = pick(PRIMARY)
            .or_else(|| pick(ROUTER))
            .map(|r| (summary_text(&r), jitter_tier(&r)));
        PingCardData {
            link: link_label(self.link_iface.as_deref(), self.wifi_signal(state), self.link_speed),
            button: if running {
                BTN_RUNNING
            } else if any_result {
                BTN_AGAIN
            } else {
                BTN_FIRST
            },
            running,
            summary,
            rows,
        }
    }

    pub fn status_json(&self, state: &NetState) -> Value {
        let c = self.card(state);
        json!({
            "active": self.active,
            "rounds": self.rounds,
            "running": c.running,
            "link": c.link,
            "iface": self.link_iface,
            "button": c.button,
            "summary": c.summary.as_ref().map(|(t, tier)| json!({"text": t, "tier": tier.as_str()})),
            "rows": c.rows.iter().zip(&self.targets).map(|(r, t)| json!({
                "label": r.label,
                "host": t.host,
                "method": match t.method { Method::Icmp => "icmp".to_string(), Method::Tcp(p) => format!("tcp:{p}") },
                "value": r.value,
                "tier": r.tier.map(Tier::as_str),
            })).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/pingcard__tests.rs"]
mod tests;
