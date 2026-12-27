//! Microphone noise filters: PipeWire's builtin noise gate, or WebRTC noise suppression.
//!
//! Each filter runs as its own `pipewire -c <conf>` process in a transient user unit, so turning
//! it on or off never restarts the sound server and never glitches other audio. The filter
//! listens to the real microphone (pinned by name) and offers a new capture device; while it
//! runs, that device is the default input. Nothing is processed while no app records.
//!
//! Shared by the Sound app and the taskbar flyout (`#[path]`), like `routing.rs`. Every program
//! it runs comes from [`Runner`], so tests only ever reach their stand-ins.

use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use thanksos_common_rs::config;
use thanksos_common_rs::paths::{self, XdgKind};
use serde_json::{Map, Value};

/// Which filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Builtin `noisegate` of PipeWire's filter graph: silence below a threshold.
    Gate,
    /// `module-echo-cancel` with the WebRTC engine and its noise suppression. Echo cancellation
    /// cannot be switched off in PipeWire 1.6 (the engine has no such argument), so it uses the
    /// default output's monitor as reference and creates no extra output.
    Suppression,
}

impl Mode {
    pub fn key(self) -> &'static str {
        match self {
            Self::Gate => "gate",
            Self::Suppression => "suppression",
        }
    }

    pub fn from_key(k: &str) -> Self {
        if k == "suppression" {
            Self::Suppression
        } else {
            Self::Gate
        }
    }

    /// Capture device the filter offers.
    pub fn source_node(self) -> &'static str {
        match self {
            Self::Gate => "thanksos_mic_gate.source",
            Self::Suppression => "thanksos_mic_ns.source",
        }
    }

    /// The filter's capture device for `node`, if it is one of ours.
    pub fn from_source_node(node: &str) -> Option<Self> {
        [Self::Gate, Self::Suppression].into_iter().find(|m| m.source_node() == node)
    }

    /// Name the sound server gives the filter's capture device (written into its config).
    pub fn device_description(self) -> &'static str {
        match self {
            Self::Gate => "Microphone (noise gate)",
            Self::Suppression => "Microphone (noise suppression)",
        }
    }

    /// [`Self::device_description`] in `locale` (Ukrainian or English).
    pub fn device_label(self, locale: &str) -> &'static str {
        match (self, locale == "uk") {
            (Self::Gate, true) => "Мікрофон (поріг шуму)",
            (Self::Suppression, true) => "Мікрофон (придушення шуму)",
            (m, false) => m.device_description(),
        }
    }

    /// Transient user unit the filter runs in.
    pub fn unit(self) -> &'static str {
        match self {
            Self::Gate => "thanksos-mic-gate",
            Self::Suppression => "thanksos-mic-ns",
        }
    }

    /// Full unit name, as given to `systemd-run --unit=` and to `systemctl`.
    pub fn unit_service(self) -> String {
        format!("{}.service", self.unit())
    }

    fn conf_name(self) -> &'static str {
        match self {
            Self::Gate => "mic-gate.conf",
            Self::Suppression => "mic-ns.conf",
        }
    }

    /// SPA plugin the filter needs, relative to the `spa-0.2` directory.
    fn plugin(self) -> &'static str {
        match self {
            Self::Gate => "filter-graph/libspa-filter-graph-plugin-builtin.so",
            Self::Suppression => "aec/libspa-aec-webrtc.so",
        }
    }
}

/// User settings (`~/.config/thanksos/sound/micfx.json`).
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub mode: Mode,
    /// Gate opens above this level (dBFS) and closes below `close_db`.
    pub open_db: f32,
    pub close_db: f32,
    /// Default input before the filter took over, restored when it stops.
    pub previous_source: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self { mode: Mode::Gate, open_db: -45.0, close_db: -50.0, previous_source: None }
    }
}

/// Directory of the Sound app's settings (`THANKSOS_SOUND_CONFIG` moves it, as for the routes).
pub fn config_dir() -> PathBuf {
    env::var_os("THANKSOS_SOUND_CONFIG")
        .filter(|v| !v.is_empty())
        .and_then(|v| PathBuf::from(v).parent().map(Path::to_path_buf))
        .unwrap_or_else(|| paths::xdg_base(XdgKind::Config).join("thanksos").join("sound"))
}

pub fn settings_path(dir: &Path) -> PathBuf {
    dir.join("micfx.json")
}

pub fn load(dir: &Path) -> Settings {
    let m = config::read(&settings_path(dir));
    let d = Settings::default();
    let num = |k: &str, def: f32| {
        m.get(k)
            .and_then(Value::as_f64)
            .map_or(def, |v| (v as f32).clamp(-90.0, 0.0))
    };
    Settings {
        mode: m.get("mode").and_then(Value::as_str).map_or(d.mode, Mode::from_key),
        open_db: num("open_db", d.open_db),
        close_db: num("close_db", d.close_db),
        previous_source: m
            .get("previous_source")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
    }
}

pub fn save(dir: &Path, s: &Settings) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let mut m = Map::new();
    m.insert("mode".into(), Value::from(s.mode.key()));
    m.insert("open_db".into(), Value::from(s.open_db as f64));
    m.insert("close_db".into(), Value::from(s.close_db as f64));
    if let Some(p) = &s.previous_source {
        m.insert("previous_source".into(), Value::from(p.as_str()));
    }
    config::atomic_write_json(&settings_path(dir), &m)
}

/// Linear amplitude of a dBFS level (the gate's thresholds are linear, 0–1).
pub fn db_to_linear(db: f32) -> f32 {
    10f32.powf(db / 20.0).clamp(0.0, 1.0)
}

/// A node or device name safe to put in a PipeWire config string.
fn conf_safe(s: &str) -> Option<&str> {
    (!s.is_empty()
        && s.len() <= 256
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-:@+".contains(&b)))
    .then_some(s)
}

/// The filter's PipeWire config, listening to the capture device `mic`.
pub fn conf_text(s: &Settings, mic: &str) -> Option<String> {
    let mic = conf_safe(mic)?;
    let base = "    { name = libpipewire-module-rt args = { nice.level = -11 } flags = [ ifexists nofail ] }\n    { name = libpipewire-module-protocol-native }\n    { name = libpipewire-module-client-node }\n    { name = libpipewire-module-adapter }\n";
    Some(match s.mode {
        Mode::Gate => {
            let open = db_to_linear(s.open_db);
            let close = db_to_linear(s.close_db.min(s.open_db));
            format!(
                "# Written by the Sound app: microphone noise gate.\ncontext.modules = [\n{base}    {{ name = libpipewire-module-filter-chain\n        args = {{\n            node.description = \"Microphone (noise gate)\"\n            media.name = \"Microphone (noise gate)\"\n            filter.graph = {{\n                nodes = [\n                    {{ type = builtin name = gate label = noisegate\n                      control = {{ \"Open Threshold\" = {open:.6} \"Close Threshold\" = {close:.6} \"Attack (s)\" = 0.005 \"Hold (s)\" = 0.2 \"Release (s)\" = 0.15 }} }}\n                ]\n            }}\n            audio.channels = 1\n            audio.position = [ MONO ]\n            capture.props = {{ node.name = \"thanksos_mic_gate.capture\" node.passive = true target.object = \"{mic}\" }}\n            playback.props = {{ node.name = \"thanksos_mic_gate.source\" media.class = Audio/Source node.description = \"Microphone (noise gate)\" }}\n        }}\n    }}\n]\n"
            )
        }
        Mode::Suppression => format!(
            "# Written by the Sound app: microphone noise suppression.\ncontext.modules = [\n{base}    {{ name = libpipewire-module-echo-cancel\n        args = {{\n            library.name = aec/libspa-aec-webrtc\n            monitor.mode = true\n            audio.channels = 1\n            audio.position = [ MONO ]\n            aec.args = {{ webrtc.noise_suppression = true webrtc.high_pass_filter = true webrtc.gain_control = false webrtc.voice_detection = false }}\n            capture.props = {{ node.name = \"thanksos_mic_ns.capture\" node.passive = true target.object = \"{mic}\" }}\n            source.props = {{ node.name = \"thanksos_mic_ns.source\" media.class = Audio/Source node.description = \"Microphone (noise suppression)\" }}\n            sink.props = {{ node.name = \"thanksos_mic_ns.sink\" node.passive = true }}\n            playback.props = {{ node.name = \"thanksos_mic_ns.playback\" node.passive = true }}\n        }}\n    }}\n]\n"
        ),
    })
}

/// SPA plugin directories (`SPA_PLUGIN_DIR`, then the usual library paths).
fn spa_dirs() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = env::var_os("SPA_PLUGIN_DIR")
        .map(|d| env::split_paths(&d).collect())
        .unwrap_or_default();
    for d in [
        "/usr/lib/x86_64-linux-gnu/spa-0.2",
        "/usr/lib/aarch64-linux-gnu/spa-0.2",
        "/usr/lib64/spa-0.2",
        "/usr/lib/spa-0.2",
    ] {
        v.push(PathBuf::from(d));
    }
    v
}

/// The filter's plugin is installed.
pub fn installed(mode: Mode) -> bool {
    spa_dirs().iter().any(|d| d.join(mode.plugin()).is_file())
}

/// RNNoise's LADSPA plugin (shown as "Not installed" until present; never installed for you).
#[cfg(feature = "sound_ops")]
pub fn rnnoise_installed() -> bool {
    let mut dirs: Vec<PathBuf> = env::var_os("LADSPA_PATH")
        .map(|d| env::split_paths(&d).collect())
        .unwrap_or_default();
    dirs.extend(["/usr/lib/ladspa", "/usr/local/lib/ladspa", "/usr/lib/x86_64-linux-gnu/ladspa"].map(PathBuf::from));
    dirs.iter().any(|d| d.join("librnnoise_ladspa.so").is_file())
}

/// What starting a filter needs from the sound server.
pub trait Sources {
    /// The capture device `name` is listed.
    fn has_source(&mut self, name: &str) -> bool;
    /// Make `name` the default input.
    fn make_default(&mut self, name: &str) -> Result<(), String>;
}

impl Sources for thanksos_common_rs::pulse::Client {
    fn has_source(&mut self, name: &str) -> bool {
        self.snapshot().is_ok_and(|s| s.sources.iter().any(|d| d.name == name))
    }

    fn make_default(&mut self, name: &str) -> Result<(), String> {
        self.act(thanksos_common_rs::pulse::Request::SetDefaultSource(name.to_string()))
            .map_err(|e| e.to_string())
    }
}

/// Commands run so far by a recording [`Runner`] (`systemctl --user stop …`).
pub type Calls = Arc<Mutex<Vec<String>>>;

/// Programs that start and stop the filter: `systemd-run` and `systemctl`.
#[derive(Clone)]
pub struct Runner {
    pub systemd_run: PathBuf,
    pub systemctl: PathBuf,
    /// Record the commands instead of running them (tests).
    record: Option<Calls>,
}

impl std::fmt::Debug for Runner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runner")
            .field("systemd_run", &self.systemd_run)
            .field("systemctl", &self.systemctl)
            .field("recording", &self.record.is_some())
            .finish()
    }
}

impl PartialEq for Runner {
    fn eq(&self, o: &Self) -> bool {
        self.systemd_run == o.systemd_run && self.systemctl == o.systemctl && self.record.is_some() == o.record.is_some()
    }
}

/// Stand-in directory holding `systemd-run` and `systemctl` for tests.
pub const RUNNER_STANDIN: &str = "THANKSOS_MICFX_BIN_DIR";

/// How long [`Runner::start_ready`] waits for the filter's capture device.
pub const READY_TRIES: u32 = 50;
pub const READY_PAUSE: Duration = Duration::from_millis(60);

impl Runner {
    /// The stand-ins of `THANKSOS_MICFX_BIN_DIR`, else the real programs, but never in a test,
    /// harness or automated session, or when the caller does not allow it (dry run).
    pub fn find(allow_real: bool) -> Option<Self> {
        if let Some(d) = env::var_os(RUNNER_STANDIN).filter(|v| !v.is_empty()) {
            let d = PathBuf::from(d);
            return Some(Self::with_programs(d.join("systemd-run"), d.join("systemctl")));
        }
        if !allow_real || cfg!(test) || paths::in_test() || paths::in_automation() {
            return None;
        }
        Some(Self::with_programs("systemd-run".into(), "systemctl".into()))
    }

    pub fn with_programs(systemd_run: PathBuf, systemctl: PathBuf) -> Self {
        Self { systemd_run, systemctl, record: None }
    }

    /// A runner that only writes down what it would run.
    #[cfg(test)]
pub fn recording() -> (Self, Calls) {
        let calls = Calls::default();
        let r = Self { systemd_run: "systemd-run".into(), systemctl: "systemctl".into(), record: Some(Arc::clone(&calls)) };
        (r, calls)
    }

    fn run(&self, prog: &Path, args: &[&str]) -> Result<(), String> {
        if let Some(rec) = &self.record {
            let name = prog.file_name().map_or_else(|| prog.to_string_lossy(), |n| n.to_string_lossy());
            rec.lock().unwrap_or_else(|e| e.into_inner()).push(format!("{name} {}", args.join(" ")));
            return Ok(());
        }
        let st = Command::new(prog)
            .args(args)
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| format!("{} did not start ({e})", prog.display()))?;
        if st.success() {
            Ok(())
        } else {
            Err(format!("{} failed ({st})", prog.display()))
        }
    }

    /// Write the config for `mic` and start the filter in its own user unit; returns the unit.
    pub fn start(&self, dir: &Path, s: &Settings, mic: &str) -> Result<String, String> {
        let text = conf_text(s, mic).ok_or_else(|| format!("unusable input device name {mic:?}"))?;
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let conf = dir.join(s.mode.conf_name());
        config::atomic_write_text(&conf, &text).map_err(|e| e.to_string())?;
        let conf_s = conf.to_string_lossy().into_owned();
        let unit = s.mode.unit_service();
        // A unit left over (failed, or running without its device) would block the name.
        self.clear(&unit);
        self.run(
            &self.systemd_run,
            &[
                "--user",
                "--collect",
                "--quiet",
                "--expand-environment=no",
                &format!("--unit={unit}"),
                "-p",
                "Restart=no",
                "--",
                "pipewire",
                "-c",
                &conf_s,
            ],
        )?;
        Ok(unit)
    }

    /// Start the filter, wait for its capture device (`tries` × `pause`) and make it the default
    /// input. When it does not show up or cannot become the default, the unit is stopped again.
    pub fn start_ready(
        &self,
        dir: &Path,
        s: &Settings,
        mic: &str,
        srv: &mut dyn Sources,
        tries: u32,
        pause: Duration,
    ) -> Result<(), String> {
        let unit = self.start(dir, s, mic)?;
        let node = s.mode.source_node();
        for _ in 0..tries {
            std::thread::sleep(pause);
            if srv.has_source(node) {
                return srv.make_default(node).inspect_err(|_| self.clear(&unit));
            }
        }
        self.clear(&unit);
        Err(format!("{node} did not appear"))
    }

    /// Stop `unit` and forget its failed state; nothing to do is fine.
    fn clear(&self, unit: &str) {
        let _ = self.run(&self.systemctl, &["--user", "stop", unit]);
        let _ = self.run(&self.systemctl, &["--user", "reset-failed", unit]);
    }

    /// Stop the filter by its unit name (also one whose device never showed up).
    pub fn stop(&self, mode: Mode) -> Result<(), String> {
        let unit = mode.unit_service();
        let r = self.run(&self.systemctl, &["--user", "stop", &unit]);
        let _ = self.run(&self.systemctl, &["--user", "reset-failed", &unit]);
        r
    }

    /// Stop every filter unit; errors only for `running` (the ones with a visible device).
    pub fn stop_all(&self, running: &[Mode]) -> Result<(), String> {
        let mut res = Ok(());
        for m in [Mode::Gate, Mode::Suppression] {
            if let Err(e) = self.stop(m) {
                if running.contains(&m) && res.is_ok() {
                    res = Err(e);
                }
            }
        }
        res
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/micfx__tests.rs"]
mod tests;
