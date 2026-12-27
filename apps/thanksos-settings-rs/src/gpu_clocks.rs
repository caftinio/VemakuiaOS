//! GPU Performance, VRAM Idle Floor (anti-jelly), Core Clock Cap & PowerMizer
//! (Settings → System → GPU Tuning).
//!
//! Reads come from the root helper `io.github.thanksos.Gpu1.GetInfo()` (JSON, no password). When the
//! helper is missing, older (no `telemetry` / `clocks` keys) or unreachable, live numbers come
//! straight from `nvidia-smi` (read-only, no root). Writes:
//! - clocks: `io.github.thanksos.Gpu1.SetClockPolicy(mode, vram_floor_mhz, core_cap_mhz, persist)`
//!   (polkit, run off the UI thread by the caller);
//! - PowerMizer: `nvidia-settings -a [gpu:0]/GpuPowerMizerMode=<n>` (user space, detached) plus
//!   `~/.config/thanksos/settings/gpu.json`.
//!
//! Every writer dry-runs in test / automation sessions (`backends::is_sandboxed`).

use std::path::{Path, PathBuf};

use thanksos_common_rs::config;
use serde_json::{json, Map, Value};

use crate::backends;
use crate::sys_backends::run_capture;

pub const GPU1_DEST: &str = "io.github.thanksos.Gpu1";
pub const GPU1_PATH: &str = "/io/github/thanksos/Gpu1";

/// Default draft for "Cap Max Core" before the card's range is applied.
pub const DEFAULT_CORE_CAP_MHZ: u32 = 2500;
/// The VRAM floor nudge buttons.
pub const FLOOR_STEP_MHZ: u32 = 250;
/// The core cap nudge buttons.
pub const CAP_STEP_MHZ: u32 = 50;

pub const NVSMI_TELEMETRY_QUERY: &str = "--query-gpu=name,pstate,temperature.gpu,fan.speed,power.draw,clocks.gr,clocks.mem,clocks.max.gr,clocks.max.mem";

/// Live numbers of the first GPU.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Telemetry {
    pub name: String,
    pub pstate: String,
    pub temp_c: Option<f64>,
    pub fan_pct: Option<f64>,
    pub power_draw_w: Option<f64>,
    pub cur_gr_mhz: Option<u32>,
    pub cur_mem_mhz: Option<u32>,
    pub max_gr_mhz: Option<u32>,
    pub max_mem_mhz: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockMode {
    Stock,
    Snappy,
    Max,
    Custom,
}

impl ClockMode {
    pub const ALL: [ClockMode; 4] = [ClockMode::Stock, ClockMode::Snappy, ClockMode::Max, ClockMode::Custom];

    pub fn as_str(self) -> &'static str {
        match self {
            ClockMode::Stock => "stock",
            ClockMode::Snappy => "snappy",
            ClockMode::Max => "max",
            ClockMode::Custom => "custom",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "stock" => Some(ClockMode::Stock),
            "snappy" => Some(ClockMode::Snappy),
            "max" => Some(ClockMode::Max),
            "custom" => Some(ClockMode::Custom),
            _ => None,
        }
    }

    /// The preset button text.
    pub fn button_label(self) -> &'static str {
        match self {
            ClockMode::Stock => "Power Saver (Stock)",
            ClockMode::Snappy => "Snappy P3 (Recommended)",
            ClockMode::Max => "Max Perf (No Downclock)",
            ClockMode::Custom => "Custom",
        }
    }

    /// The short name in the telemetry card.
    pub fn short_label(self) -> &'static str {
        match self {
            ClockMode::Stock => "Power Saver (Stock)",
            ClockMode::Snappy => "Snappy P3",
            ClockMode::Max => "Max Perf",
            ClockMode::Custom => "Custom floor",
        }
    }
}

/// The helper's (or the fallback's) clock policy and the card's clock range.
#[derive(Debug, Clone, PartialEq)]
pub struct ClockInfo {
    pub recommended_vram_floor_mhz: u32,
    pub min_mem_mhz: u32,
    pub max_mem_mhz: u32,
    pub min_gr_mhz: u32,
    pub max_gr_mhz: u32,
    pub supported_mem_clocks: Vec<u32>,
    pub mode: ClockMode,
    pub vram_floor_mhz: Option<u32>,
    pub core_cap_mhz: Option<u32>,
    pub follow_power_plan: bool,
    pub boot_persisted: bool,
    pub on_battery: bool,
}

/// What `GetInfo()` answered.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HelperInfo {
    pub card: String,
    /// The legacy power-limit part is there (`limits`).
    pub has_limits: bool,
    pub telemetry: Option<Telemetry>,
    pub clocks: Option<ClockInfo>,
}

/// Where the shown numbers came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Helper,
    NvidiaSmi,
}

/// PowerMizer preference in `~/.config/thanksos/settings/gpu.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerMizerConfig {
    /// 0 = Adaptive, 1 = Prefer maximum performance, 2 = Auto.
    pub mode: u8,
    pub follow_plan: bool,
}

impl Default for PowerMizerConfig {
    fn default() -> Self {
        Self { mode: 2, follow_plan: true }
    }
}

/// Everything the GPU Performance section draws.
#[derive(Debug, Clone, PartialEq)]
pub struct GpuClocksState {
    pub telemetry: Option<Telemetry>,
    pub clocks: Option<ClockInfo>,
    pub telemetry_source: Source,
    pub clocks_source: Source,
    /// `io.github.thanksos.Gpu1` answered `GetInfo` with a `clocks` part: Apply can work.
    pub helper_clocks: bool,
    pub powermizer: PowerMizerConfig,
    /// The driver's current PowerMizer mode, when `nvidia-settings` could tell.
    pub powermizer_live: Option<u8>,
}

impl GpuClocksState {
    /// The PowerMizer pill shown as active.
    pub fn powermizer_active(&self) -> u8 {
        self.powermizer_live.unwrap_or(self.powermizer.mode)
    }
}

// ---------------------------------------------------------------------------
// Parsers
// ---------------------------------------------------------------------------

fn num_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64().filter(|f| f.is_finite()),
        Value::String(s) => s.trim().parse::<f64>().ok().filter(|f| f.is_finite()),
        _ => None,
    }
}

fn num_u32(v: &Value) -> Option<u32> {
    let f = num_f64(v)?;
    (f >= 0.0 && f <= f64::from(u32::MAX)).then(|| f.round() as u32)
}

fn obj_u32(o: &Map<String, Value>, k: &str) -> Option<u32> {
    o.get(k).and_then(num_u32)
}

fn obj_f64(o: &Map<String, Value>, k: &str) -> Option<f64> {
    o.get(k).and_then(num_f64)
}

fn obj_bool(o: &Map<String, Value>, k: &str) -> bool {
    match o.get(k) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
        Some(Value::String(s)) => matches!(s.trim(), "1" | "true" | "yes"),
        _ => false,
    }
}

/// `0`, `null` or a missing value = stock / unlimited.
fn obj_opt_mhz(o: &Map<String, Value>, k: &str) -> Option<u32> {
    obj_u32(o, k).filter(|v| *v > 0)
}

/// The JSON string inside a `gdbus call` answer: `('{...}',)` or `("{...}",)`.
pub fn unwrap_gvariant_string(out: &str) -> Option<String> {
    let t = out.trim();
    let t = t.strip_prefix('(').unwrap_or(t);
    let t = t.strip_suffix(')').unwrap_or(t).trim_end();
    let t = t.strip_suffix(',').unwrap_or(t).trim();
    let t = t.strip_prefix("@s ").unwrap_or(t);
    let q = t.chars().next()?;
    if q != '\'' && q != '"' {
        return None;
    }
    let inner = t.strip_prefix(q)?.strip_suffix(q)?;
    let mut s = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => s.push('\n'),
                Some('t') => s.push('\t'),
                Some(o) => s.push(o),
                None => s.push('\\'),
            }
        } else {
            s.push(c);
        }
    }
    Some(s)
}

fn parse_telemetry_obj(o: &Map<String, Value>) -> Telemetry {
    Telemetry {
        name: o.get("name").and_then(Value::as_str).unwrap_or("").trim().to_string(),
        pstate: o.get("pstate").and_then(Value::as_str).unwrap_or("").trim().to_string(),
        temp_c: obj_f64(o, "temp_c"),
        fan_pct: obj_f64(o, "fan_pct"),
        power_draw_w: obj_f64(o, "power_draw_w"),
        cur_gr_mhz: obj_u32(o, "cur_gr_mhz"),
        cur_mem_mhz: obj_u32(o, "cur_mem_mhz"),
        max_gr_mhz: obj_u32(o, "max_gr_mhz"),
        max_mem_mhz: obj_u32(o, "max_mem_mhz"),
    }
}

fn parse_clocks_obj(o: &Map<String, Value>) -> Option<ClockInfo> {
    let mut mems: Vec<u32> = o
        .get("supported_mem_clocks")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(num_u32).filter(|v| *v > 0).collect())
        .unwrap_or_default();
    mems.sort_unstable_by(|a, b| b.cmp(a));
    mems.dedup();
    let max_mem = obj_u32(o, "max_mem_mhz").filter(|v| *v > 0).or_else(|| mems.first().copied())?;
    let min_mem = obj_u32(o, "min_mem_mhz").or_else(|| mems.last().copied()).unwrap_or(0).min(max_mem);
    let max_gr = obj_u32(o, "max_gr_mhz").filter(|v| *v > 0)?;
    let min_gr = obj_u32(o, "min_gr_mhz").unwrap_or(0).min(max_gr);
    let rec = obj_u32(o, "recommended_vram_floor_mhz")
        .filter(|v| *v > 0)
        .unwrap_or_else(|| recommend_floor(&mems, max_mem))
        .clamp(min_mem, max_mem);
    let mode = o.get("mode").and_then(Value::as_str).and_then(ClockMode::parse).unwrap_or(ClockMode::Stock);
    Some(ClockInfo {
        recommended_vram_floor_mhz: rec,
        min_mem_mhz: min_mem,
        max_mem_mhz: max_mem,
        min_gr_mhz: min_gr,
        max_gr_mhz: max_gr,
        supported_mem_clocks: mems,
        mode,
        vram_floor_mhz: obj_opt_mhz(o, "vram_floor_mhz"),
        core_cap_mhz: obj_opt_mhz(o, "core_cap_mhz"),
        follow_power_plan: obj_bool(o, "follow_power_plan"),
        boot_persisted: obj_bool(o, "boot_persisted"),
        on_battery: obj_bool(o, "on_battery"),
    })
}

/// Parse `GetInfo()`'s JSON: the legacy power-limit-only form gives `telemetry` / `clocks` = None.
pub fn parse_get_info(json_text: &str) -> Option<HelperInfo> {
    let v: Value = serde_json::from_str(json_text.trim()).ok()?;
    let o = v.as_object()?;
    let card = match o.get("card") {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Object(c)) => c.get("name").and_then(Value::as_str).unwrap_or("").trim().to_string(),
        _ => String::new(),
    };
    let mut telemetry = o.get("telemetry").and_then(Value::as_object).map(parse_telemetry_obj);
    if let Some(t) = telemetry.as_mut() {
        if t.name.is_empty() {
            t.name = card.clone();
        }
    }
    let clocks = o.get("clocks").and_then(Value::as_object).and_then(parse_clocks_obj);
    Some(HelperInfo {
        card,
        has_limits: o.get("limits").is_some_and(|l| !l.is_null()),
        telemetry,
        clocks,
    })
}

fn csv_f64(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|f| f.is_finite() && *f >= 0.0)
}

fn csv_u32(s: &str) -> Option<u32> {
    csv_f64(s).map(|f| f.round() as u32)
}

/// One `nvidia-smi --query-gpu=name,pstate,temperature.gpu,fan.speed,power.draw,clocks.gr,
/// clocks.mem,clocks.max.gr,clocks.max.mem --format=csv,noheader,nounits` line. `[N/A]` /
/// `[Not Supported]` fields (a laptop's fan) become None; the name may itself hold commas.
pub fn parse_smi_telemetry_csv(line: &str) -> Option<Telemetry> {
    let parts: Vec<&str> = line.split(',').collect();
    if parts.len() < 9 {
        return None;
    }
    let n = parts.len();
    let name = parts[..n - 8].join(",").trim().to_string();
    let f = &parts[n - 8..];
    let pstate = f[0].trim();
    if name.is_empty() || !(pstate.starts_with('P') || pstate.starts_with('[')) {
        return None;
    }
    Some(Telemetry {
        name,
        pstate: if pstate.starts_with('[') { String::new() } else { pstate.to_string() },
        temp_c: csv_f64(f[1]),
        fan_pct: csv_f64(f[2]),
        power_draw_w: csv_f64(f[3]),
        cur_gr_mhz: csv_u32(f[4]),
        cur_mem_mhz: csv_u32(f[5]),
        max_gr_mhz: csv_u32(f[6]),
        max_mem_mhz: csv_u32(f[7]),
    })
}

/// Distinct clocks (highest first) from `nvidia-smi --query-supported-clocks=<one field>`.
pub fn parse_supported_clocks(out: &str) -> Vec<u32> {
    let mut v: Vec<u32> = out.lines().filter_map(|l| csv_u32(l.split(',').next().unwrap_or(""))).filter(|v| *v > 0).collect();
    v.sort_unstable_by(|a, b| b.cmp(a));
    v.dedup();
    v
}

/// The anti-jelly floor: the P3 memory clock, i.e. the highest supported clock between a quarter
/// and 60 % of the maximum (skips P2's near-maximum compute clock, e.g. 10251 of 10501 MHz, and
/// the 405 / 810 MHz idle clocks); else the maximum itself.
pub fn recommend_floor(mem_clocks_desc: &[u32], max_mem: u32) -> u32 {
    let hi = u64::from(max_mem) * 6 / 10;
    let lo = u64::from(max_mem) / 4;
    mem_clocks_desc
        .iter()
        .copied()
        .find(|v| (lo..=hi).contains(&u64::from(*v)))
        .unwrap_or(max_mem)
}

/// A read-only `ClockInfo` for a card without the clocks part of the helper.
pub fn fallback_clock_info(t: &Telemetry, mems_desc: &[u32], grs_desc: &[u32]) -> Option<ClockInfo> {
    let max_mem = mems_desc.first().copied().or(t.max_mem_mhz).filter(|v| *v > 0)?;
    let max_gr = grs_desc.first().copied().or(t.max_gr_mhz).filter(|v| *v > 0)?;
    let min_mem = mems_desc.last().copied().unwrap_or(max_mem).min(max_mem);
    let min_gr = grs_desc.last().copied().unwrap_or(max_gr).min(max_gr);
    Some(ClockInfo {
        recommended_vram_floor_mhz: recommend_floor(mems_desc, max_mem).clamp(min_mem, max_mem),
        min_mem_mhz: min_mem,
        max_mem_mhz: max_mem,
        min_gr_mhz: min_gr,
        max_gr_mhz: max_gr,
        supported_mem_clocks: mems_desc.to_vec(),
        mode: ClockMode::Stock,
        vram_floor_mhz: None,
        core_cap_mhz: None,
        follow_power_plan: false,
        boot_persisted: false,
        on_battery: false,
    })
}

// ---------------------------------------------------------------------------
// Draft (what the controls show before Apply)
// ---------------------------------------------------------------------------

/// The clock controls' unsaved state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockDraft {
    pub mode: ClockMode,
    /// The Custom slider value.
    pub vram_floor: u32,
    pub cap_on: bool,
    pub core_cap: u32,
    pub persist: bool,
}

/// `(mode, vram_floor_mhz, core_cap_mhz, persist)` as `SetClockPolicy` takes it.
pub type ClockRequest = (ClockMode, u32, u32, bool);

impl ClockDraft {
    /// The draft matching what is applied now.
    pub fn from_info(c: &ClockInfo) -> Self {
        let mode = c.mode;
        Self {
            mode,
            vram_floor: c.vram_floor_mhz.unwrap_or(c.recommended_vram_floor_mhz).clamp(c.min_mem_mhz, c.max_mem_mhz),
            cap_on: c.core_cap_mhz.is_some(),
            core_cap: c.core_cap_mhz.unwrap_or(DEFAULT_CORE_CAP_MHZ).clamp(c.min_gr_mhz, c.max_gr_mhz),
            persist: if mode == ClockMode::Stock && c.core_cap_mhz.is_none() { true } else { c.boot_persisted },
        }
    }

    /// The call this draft makes.
    pub fn request(&self, c: &ClockInfo) -> ClockRequest {
        let floor = match self.mode {
            ClockMode::Stock => 0,
            ClockMode::Snappy => c.recommended_vram_floor_mhz,
            ClockMode::Max => c.max_mem_mhz,
            ClockMode::Custom => self.vram_floor.clamp(c.min_mem_mhz, c.max_mem_mhz),
        };
        let cap = if self.cap_on { self.core_cap.clamp(c.min_gr_mhz, c.max_gr_mhz) } else { 0 };
        (self.mode, floor, cap, self.persist)
    }

    /// Apply would change something.
    pub fn differs(&self, c: &ClockInfo) -> bool {
        self.request(c) != Self::from_info(c).request(c)
    }

    pub fn nudge_floor(&mut self, c: &ClockInfo, up: bool) {
        self.mode = ClockMode::Custom;
        self.vram_floor = nudge(self.vram_floor, FLOOR_STEP_MHZ, up, c.min_mem_mhz, c.max_mem_mhz);
    }

    pub fn nudge_cap(&mut self, c: &ClockInfo, up: bool) {
        self.cap_on = true;
        self.core_cap = nudge(self.core_cap, CAP_STEP_MHZ, up, c.min_gr_mhz, c.max_gr_mhz);
    }
}

fn nudge(v: u32, step: u32, up: bool, lo: u32, hi: u32) -> u32 {
    let n = if up { v.saturating_add(step) } else { v.saturating_sub(step) };
    n.clamp(lo, hi.max(lo))
}

// ---------------------------------------------------------------------------
// Card text
// ---------------------------------------------------------------------------

fn opt_num(v: Option<f64>, dec: usize) -> Option<String> {
    v.map(|f| format!("{f:.dec$}"))
}

/// The telemetry card rows.
pub fn telemetry_rows(st: &GpuClocksState) -> Vec<(&'static str, String)> {
    let t = st.telemetry.clone().unwrap_or_default();
    let c = st.clocks.as_ref();
    let mut rows = Vec::with_capacity(6);
    let name = if t.name.is_empty() { "NVIDIA GPU".to_string() } else { t.name.clone() };
    rows.push((
        "GPU & P-State",
        if t.pstate.is_empty() { name } else { format!("{name} · {}", t.pstate) },
    ));
    let temp = opt_num(t.temp_c, 0).map(|v| format!("{v} °C")).unwrap_or_else(|| "— °C".into());
    let fan = opt_num(t.fan_pct, 0).map(|v| format!("Fan {v}%")).unwrap_or_else(|| "Fan n/a".into());
    let pw = opt_num(t.power_draw_w, 1).map(|v| format!("{v} W")).unwrap_or_else(|| "— W".into());
    rows.push(("Thermals & Power", format!("{temp} · {fan} · {pw}")));

    let mhz = |v: Option<u32>| v.map(|m| format!("{m} MHz")).unwrap_or_else(|| "—".into());
    let max_gr = t.max_gr_mhz.or(c.map(|c| c.max_gr_mhz));
    let cap = match c.and_then(|c| c.core_cap_mhz) {
        Some(m) => format!("cap {m} MHz"),
        None => "Unlimited".into(),
    };
    rows.push(("Core Clock", format!("{} live (max {} · {cap})", mhz(t.cur_gr_mhz), mhz(max_gr))));
    let max_mem = t.max_mem_mhz.or(c.map(|c| c.max_mem_mhz));
    let floor = match c.and_then(|c| c.vram_floor_mhz) {
        Some(m) => format!("floor {m} MHz"),
        None => "floor stock".into(),
    };
    rows.push(("VRAM Clock", format!("{} live ({floor} · max {})", mhz(t.cur_mem_mhz), mhz(max_mem))));

    if let Some(c) = c {
        let mut parts = vec![c.mode.short_label().to_string()];
        parts.push(if c.follow_power_plan { "Follows Power Plan".into() } else { "Manual".into() });
        parts.push(if c.boot_persisted { "Boot enabled (AC only)".into() } else { "Not applied at boot".into() });
        if c.on_battery {
            parts.push("On battery (boot step skipped)".into());
        }
        rows.push(("Mode & Boot", parts.join(" · ")));
    }
    if st.telemetry_source == Source::NvidiaSmi || st.clocks_source == Source::NvidiaSmi {
        rows.push((
            "Source",
            if st.helper_clocks {
                "nvidia-smi (live numbers) + GPU helper (clock policy)".into()
            } else {
                "nvidia-smi, read-only (the GPU helper does not report clocks yet)".into()
            },
        ));
    }
    rows
}

// ---------------------------------------------------------------------------
// PowerMizer config (~/.config/thanksos/settings/gpu.json)
// ---------------------------------------------------------------------------

pub fn powermizer_cfg_path() -> PathBuf {
    backends::app_cfg_path("settings", "gpu.json")
}

pub fn load_powermizer_from(path: &Path) -> PowerMizerConfig {
    let map = config::read(path);
    let def = PowerMizerConfig::default();
    let mode = map
        .get("powermizer_mode")
        .and_then(num_u32)
        .filter(|m| *m <= 2)
        .map_or(def.mode, |m| m as u8);
    let follow_plan = match map.get("powermizer_follow_plan") {
        Some(Value::Bool(b)) => *b,
        _ => def.follow_plan,
    };
    PowerMizerConfig { mode, follow_plan }
}

/// Save both keys, keeping anything else the file holds.
pub fn save_powermizer_to(path: &Path, cfg: PowerMizerConfig) -> Result<(), String> {
    let mut changes = Map::new();
    changes.insert("powermizer_mode".into(), json!(cfg.mode.min(2)));
    changes.insert("powermizer_follow_plan".into(), json!(cfg.follow_plan));
    config::merge_write(path, &changes, &[], true).map(|_| ()).map_err(|e| e.to_string())
}

pub fn powermizer_label(mode: u8) -> &'static str {
    match mode {
        0 => "Adaptive (0)",
        1 => "Max Performance (1)",
        _ => "Auto (2)",
    }
}

/// Set PowerMizer at once (user space, detached so the UI never waits) and remember it.
pub fn set_powermizer(mode: u8, follow_plan: bool) -> Result<String, String> {
    let mode = mode.min(2);
    let cfg = PowerMizerConfig { mode, follow_plan };
    let label = powermizer_label(mode);
    if backends::is_sandboxed() {
        return Ok(format!("Dry-run: would run nvidia-settings -a [gpu:0]/GpuPowerMizerMode={mode} ({label})"));
    }
    save_powermizer_to(&powermizer_cfg_path(), cfg)?;
    if !crate::sys_backends::has_tool("nvidia-settings") {
        return Err("PowerMizer: nvidia-settings is not installed (the choice is saved).".into());
    }
    backends::run_detached_owned(
        "nvidia-settings".into(),
        vec!["-a".into(), format!("[gpu:0]/GpuPowerMizerMode={mode}")],
    );
    Ok(format!("PowerMizer set to {label}."))
}

/// Save only the "Follow Power Plan" switch.
pub fn set_powermizer_follow(cfg: PowerMizerConfig) -> Result<String, String> {
    let msg = if cfg.follow_plan {
        "PowerMizer follows the power plan."
    } else {
        "PowerMizer stays on the chosen mode."
    };
    if backends::is_sandboxed() {
        return Ok(format!("Dry-run: would save powermizer_follow_plan={} to gpu.json", cfg.follow_plan));
    }
    save_powermizer_to(&powermizer_cfg_path(), cfg)?;
    Ok(msg.into())
}

/// `nvidia-settings -t -q [gpu:0]/GpuPowerMizerMode` → 0 / 1 / 2.
pub fn parse_powermizer_query(out: &str) -> Option<u8> {
    let v = out.lines().map(str::trim).find(|l| !l.is_empty())?.parse::<u8>().ok()?;
    (v <= 2).then_some(v)
}

// ---------------------------------------------------------------------------
// Live readers and the clock writer
// ---------------------------------------------------------------------------

fn gdbus_args(method: &str, timeout_s: u32) -> Vec<String> {
    [
        "call",
        "--system",
        "--timeout",
        &timeout_s.to_string(),
        "--dest",
        GPU1_DEST,
        "--object-path",
        GPU1_PATH,
        "--method",
        &format!("{GPU1_DEST}.{method}"),
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

fn helper_get_info() -> Option<HelperInfo> {
    let args = gdbus_args("GetInfo", 5);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (rc, out, _) = run_capture("gdbus", &refs)?;
    if rc != 0 {
        return None;
    }
    parse_get_info(&unwrap_gvariant_string(&out)?)
}

fn smi_telemetry() -> Option<Telemetry> {
    let (rc, out, _) = run_capture("nvidia-smi", &[NVSMI_TELEMETRY_QUERY, "--format=csv,noheader,nounits"])?;
    if rc != 0 {
        return None;
    }
    out.lines().find(|l| !l.trim().is_empty()).and_then(parse_smi_telemetry_csv)
}

fn smi_supported(field: &str) -> Vec<u32> {
    let q = format!("--query-supported-clocks={field}");
    match run_capture("nvidia-smi", &["-i", "0", &q, "--format=csv,noheader,nounits"]) {
        Some((0, out, _)) => parse_supported_clocks(&out),
        _ => Vec::new(),
    }
}

fn live_powermizer() -> Option<u8> {
    if std::env::var_os("DISPLAY").is_none() || !crate::sys_backends::has_tool("nvidia-settings") {
        return None;
    }
    match run_capture("nvidia-settings", &["-t", "-q", "[gpu:0]/GpuPowerMizerMode"]) {
        Some((0, out, _)) => parse_powermizer_query(&out),
        _ => None,
    }
}

/// Merge the helper's answer with the nvidia-smi fallback; None = no NVIDIA card reported at all.
pub fn combine(
    helper: Option<HelperInfo>,
    smi: impl FnOnce() -> Option<Telemetry>,
    supported: impl FnOnce() -> (Vec<u32>, Vec<u32>),
    powermizer: PowerMizerConfig,
    powermizer_live: Option<u8>,
) -> Option<GpuClocksState> {
    let helper = helper.unwrap_or_default();
    let helper_clocks = helper.clocks.is_some();
    let (telemetry, telemetry_source) = match helper.telemetry {
        Some(t) => (Some(t), Source::Helper),
        None => (smi(), Source::NvidiaSmi),
    };
    let (clocks, clocks_source) = match helper.clocks {
        Some(c) => (Some(c), Source::Helper),
        None => {
            let t = telemetry.as_ref()?;
            let (mems, grs) = supported();
            (fallback_clock_info(t, &mems, &grs), Source::NvidiaSmi)
        }
    };
    if telemetry.is_none() && clocks.is_none() {
        return None;
    }
    Some(GpuClocksState { telemetry, clocks, telemetry_source, clocks_source, helper_clocks, powermizer, powermizer_live })
}

/// Read everything (slow: runs gdbus / nvidia-smi; call off the UI thread).
pub fn load() -> Option<GpuClocksState> {
    // A sleeping (RTD3) card is never woken up just to be shown.
    if !crate::adv_display::nvidia_driver_present() || crate::gpu_tuning::all_nvidia_suspended() {
        return None;
    }
    combine(
        helper_get_info(),
        smi_telemetry,
        || (smi_supported("mem"), smi_supported("gr")),
        load_powermizer_from(&powermizer_cfg_path()),
        live_powermizer(),
    )
}

/// The helper's `{"ok": false, "message": "..."}` / `{"error": "..."}` answer, if it says so.
pub fn parse_set_answer(json_text: &str) -> Option<Result<String, String>> {
    let v: Value = serde_json::from_str(json_text.trim()).ok()?;
    let o = v.as_object()?;
    let msg = o
        .get("message")
        .or_else(|| o.get("error"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let ok = o.get("ok").and_then(Value::as_bool).unwrap_or(!o.contains_key("error"));
    Some(if ok {
        Ok(msg.unwrap_or_else(|| "GPU clocks applied.".into()))
    } else {
        Err(msg.unwrap_or_else(|| "The GPU helper refused the change.".into()))
    })
}

pub fn describe_request(req: ClockRequest) -> String {
    let (mode, floor, cap, persist) = req;
    let floor_s = if floor == 0 { "stock VRAM".into() } else { format!("VRAM floor {floor} MHz") };
    let cap_s = if cap == 0 { "core unlimited".into() } else { format!("core cap {cap} MHz") };
    let boot = if persist { ", at boot (AC only)" } else { "" };
    format!("{}: {floor_s}, {cap_s}{boot}", mode.short_label())
}

/// `SetClockPolicy` through the helper (polkit may ask for a password: blocks, run in a thread).
pub fn set_clock_policy(req: ClockRequest) -> Result<String, String> {
    let (mode, floor, cap, persist) = req;
    if backends::is_sandboxed() {
        return Ok(format!(
            "Dry-run: would call {GPU1_DEST}.SetClockPolicy('{}', {floor}, {cap}, {persist})",
            mode.as_str()
        ));
    }
    let mut args = gdbus_args("SetClockPolicy", 180);
    args.push(format!("'{}'", mode.as_str()));
    args.push(floor.to_string());
    args.push(cap.to_string());
    args.push(persist.to_string());
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let Some((rc, out, err)) = run_capture("gdbus", &refs) else {
        return Err("gdbus is not installed".into());
    };
    if rc != 0 {
        let src = if err.trim().is_empty() { &out } else { &err };
        let line = src.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
        let line = line.rsplit("GDBus.Error:").next().unwrap_or(line).trim();
        let hint = if line.contains("UnknownMethod") || line.contains("No such method") {
            " (the installed GPU helper is older: update it to change clocks)"
        } else if line.contains("ServiceUnknown") || line.contains("not provided by any .service") {
            " (the GPU helper is not installed)"
        } else if line.contains("NotAuthorized") || line.contains("dismissed") {
            " (authentication was cancelled)"
        } else {
            ""
        };
        return Err(format!("GPU clocks: {}{hint}", if line.is_empty() { "failed" } else { line }));
    }
    match unwrap_gvariant_string(&out).as_deref().and_then(parse_set_answer) {
        Some(r) => r,
        None => Ok(format!("GPU clocks applied — {}.", describe_request(req))),
    }
}

/// A filled-in state (RTX 4070 Ti class numbers) for render tests.
#[cfg(test)]
pub(crate) fn sample_state() -> GpuClocksState {
    combine(parse_get_info(tests::EXTENDED), || None, || (Vec::new(), Vec::new()), PowerMizerConfig::default(), None)
        .expect("sample state")
}

#[cfg(test)]
#[path = "../tests/unit/src/gpu_clocks__tests.rs"]
mod tests;
