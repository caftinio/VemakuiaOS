//! Remembered per-app output devices (`~/.config/thanksos/sound/app-routing.json`).
//!
//! The file is one flat JSON object: normalized app key -> sink name. The Sound app writes it from
//! `Apps & Mixer`, the taskbar volume flyout from its output selector; this one module is compiled
//! into both (`#[path]` in the taskbar) so they always agree on keys and file format.
//!
//! Every function that talks to the sound server takes its link from the caller ([`MixerOps`]:
//! [`PactlOps`] with a `pactl` program or [`NativeOps`] with a native protocol client), so a test
//! can only ever reach the stand-in it passes in.

use std::collections::BTreeMap;
use std::env;
use std::fs::{self, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
#[cfg(any(feature = "sound_ops", test))]
use std::process::{Command, Stdio};

use thanksos_common_rs::config;
use thanksos_common_rs::paths::{self, XdgKind};
use thanksos_common_rs::pulse::{self, Proplist};
use serde_json::{Map, Value};

/// `pactl`'s name for whatever output is the default one.
pub const DEFAULT_SINK: &str = "@DEFAULT_SINK@";

/// App key -> sink name.
pub type Routes = BTreeMap<String, String>;

/// Runtimes that host many different apps: their binary name says nothing about the app.
const HOST_BINARIES: &[&str] = &[
    "bash", "dotnet", "electron", "gjs", "java", "mono", "node", "perl", "python", "ruby", "sh",
    "wine", "wine64", "wine-preloader", "wine64-preloader",
];

// ---------------------------------------------------------------------------
// App keys
// ---------------------------------------------------------------------------

/// Whether `binary` is a shared runtime (interpreter, compatibility layer) and not an app itself.
pub fn is_host_binary(binary: &str) -> bool {
    let b = binary.trim().to_lowercase();
    HOST_BINARIES.contains(&b.as_str())
        || b.strip_prefix("python")
            .is_some_and(|v| v.chars().all(|c| c.is_ascii_digit() || c == '.'))
}

/// Stable key of an app across restarts: its binary's file name, or its name when the binary is
/// missing or a shared runtime. Always lower case; empty when the stream names no app at all.
pub fn app_key(binary: &str, app_name: &str, node_name: &str) -> String {
    let norm = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let base = binary.trim().trim_end_matches(" (deleted)");
    let bin = norm(base.rsplit('/').next().unwrap_or(base));
    if !bin.is_empty() && !is_host_binary(&bin) {
        return bin;
    }
    [norm(app_name), norm(node_name), bin]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or_default()
}

/// String property of a sink-input's JSON (`""` when missing).
#[cfg(any(feature = "sound_ops", test))]
pub fn prop<'a>(stream: &'a Value, name: &str) -> &'a str {
    stream
        .get("properties")
        .and_then(|p| p.get(name))
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// [`app_key`] of one entry of `pactl -f json list sink-inputs`.
#[cfg(any(feature = "sound_ops", test))]
pub fn stream_key(stream: &Value) -> String {
    key_from(|n| prop(stream, n))
}

/// [`app_key`] of a stream's native property list (the same keys `pactl` shows).
pub fn stream_key_props(props: &Proplist) -> String {
    key_from(|n| props.str(n))
}

fn key_from<'a>(get: impl Fn(&str) -> &'a str) -> String {
    let node = ["node.name", "media.name"].map(&get);
    app_key(
        get("application.process.binary"),
        get("application.name"),
        if node[0].is_empty() { node[1] } else { node[0] },
    )
}

// ---------------------------------------------------------------------------
// Remembered routes file
// ---------------------------------------------------------------------------

/// `app-routing.json` next to the Sound app's settings (`THANKSOS_SOUND_CONFIG` moves both).
pub fn routes_path() -> PathBuf {
    env::var_os("THANKSOS_SOUND_CONFIG")
        .filter(|v| !v.is_empty())
        .and_then(|v| PathBuf::from(v).parent().map(Path::to_path_buf))
        .unwrap_or_else(|| paths::xdg_base(XdgKind::Config).join("thanksos").join("sound"))
        .join("app-routing.json")
}

/// Remembered routes; a missing or unreadable file means none.
pub fn load(path: &Path) -> Routes {
    config::read(path)
        .into_iter()
        .filter_map(|(k, v)| match v {
            Value::String(s) if !k.is_empty() && !s.is_empty() => Some((k, s)),
            _ => None,
        })
        .collect()
}

/// Remember `sink` for `key`, or forget the route with `None`.
///
/// Not `config::merge_write`: it splits keys at dots, and app keys contain dots (`game.exe`).
pub fn remember(path: &Path, key: &str, sink: Option<&str>) -> io::Result<()> {
    if key.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "this stream names no app"));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(format!("{}.lock", path.display()))?;
    // SAFETY: `lock` is an open file descriptor until the end of this function.
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut data: Map<String, Value> = match config::read_checked(path) {
        Ok(d) => d,
        Err(_) => {
            fs::rename(path, format!("{}.broken", path.display()))?;
            Map::new()
        }
    };
    match sink {
        Some(s) => data.insert(key.to_string(), Value::String(s.to_string())),
        None => data.remove(key),
    };
    config::atomic_write_json(path, &data)
}

// ---------------------------------------------------------------------------
// Applying routes
// ---------------------------------------------------------------------------

/// One `pactl move-sink-input`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    pub index: i64,
    pub sink: String,
}

/// A playback stream as routing sees it, whichever way it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamRef {
    pub index: i64,
    /// [`app_key`] of the stream.
    pub key: String,
    /// Output it plays on now.
    pub sink: Option<i64>,
}

/// An output: index and name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SinkRef {
    pub index: i64,
    pub name: String,
}

/// `pactl -f json list sink-inputs` as [`StreamRef`]s.
#[cfg(any(feature = "sound_ops", test))]
pub fn json_streams(streams: &Value) -> Vec<StreamRef> {
    streams
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|st| {
            Some(StreamRef {
                index: st.get("index")?.as_i64()?,
                key: stream_key(st),
                sink: st.get("sink").and_then(Value::as_i64),
            })
        })
        .collect()
}

/// `pactl -f json list sinks` as [`SinkRef`]s.
#[cfg(any(feature = "sound_ops", test))]
pub fn json_sinks(sinks: &Value) -> Vec<SinkRef> {
    sinks
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            Some(SinkRef {
                index: s.get("index")?.as_i64()?,
                name: s.get("name")?.as_str()?.to_string(),
            })
        })
        .collect()
}

/// Native sink-input records as [`StreamRef`]s.
pub fn native_streams(inputs: &[pulse::SinkInputInfo]) -> Vec<StreamRef> {
    inputs
        .iter()
        .map(|si| StreamRef {
            index: si.index as i64,
            key: stream_key_props(&si.props),
            sink: Some(si.sink as i64),
        })
        .collect()
}

/// Native sink records as [`SinkRef`]s.
pub fn native_sinks(sinks: &[pulse::SinkInfo]) -> Vec<SinkRef> {
    sinks
        .iter()
        .map(|s| SinkRef { index: s.index as i64, name: s.name.clone() })
        .collect()
}

/// Moves that put every stream on its remembered output. Streams already there and routes whose
/// sink does not exist right now (unplugged) need none. `only` limits it to one stream.
pub fn plan_refs(routes: &Routes, streams: &[StreamRef], sinks: &[SinkRef], only: Option<i64>) -> Vec<Move> {
    let mut out = Vec::new();
    for st in streams {
        if only.is_some_and(|o| o != st.index) {
            continue;
        }
        let Some(sink) = routes.get(&st.key) else {
            continue;
        };
        let Some(target) = sinks.iter().find(|s| &s.name == sink).map(|s| s.index) else {
            continue;
        };
        if st.sink != Some(target) {
            out.push(Move { index: st.index, sink: sink.clone() });
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Links to the sound server
// ---------------------------------------------------------------------------

/// What routing needs from the sound server.
#[cfg(any(feature = "sound_ops", test))]
pub trait MixerOps {
    fn list_inputs(&mut self) -> Result<Vec<StreamRef>, String>;
    fn list_sinks(&mut self) -> Result<Vec<SinkRef>, String>;
    /// Move stream `index` to the sink named `sink` (or [`DEFAULT_SINK`]).
    fn move_input(&mut self, index: i64, sink: &str) -> Result<(), String>;
}

/// Through a `pactl` program (the real one or a test's stand-in).
#[cfg(any(feature = "sound_ops", test))]
pub struct PactlOps<'a>(pub &'a Path);

#[cfg(any(feature = "sound_ops", test))]
impl MixerOps for PactlOps<'_> {
    fn list_inputs(&mut self) -> Result<Vec<StreamRef>, String> {
        list(self.0, "sink-inputs").map(|v| json_streams(&v))
    }

    fn list_sinks(&mut self) -> Result<Vec<SinkRef>, String> {
        list(self.0, "sinks").map(|v| json_sinks(&v))
    }

    fn move_input(&mut self, index: i64, sink: &str) -> Result<(), String> {
        run(self.0, &["move-sink-input", &index.to_string(), sink]).map(|_| ())
    }
}

/// Through a native protocol connection.
#[cfg(any(feature = "sound_ops", test))]
pub struct NativeOps<'a>(pub &'a mut pulse::Client);

#[cfg(any(feature = "sound_ops", test))]
impl MixerOps for NativeOps<'_> {
    fn list_inputs(&mut self) -> Result<Vec<StreamRef>, String> {
        self.0.sink_inputs().map(|v| native_streams(&v)).map_err(|e| e.to_string())
    }

    fn list_sinks(&mut self) -> Result<Vec<SinkRef>, String> {
        self.0.sinks().map(|v| native_sinks(&v)).map_err(|e| e.to_string())
    }

    fn move_input(&mut self, index: i64, sink: &str) -> Result<(), String> {
        let index = u32::try_from(index).map_err(|_| "no such stream".to_string())?;
        self.0
            .act(pulse::Request::MoveSinkInput(index, pulse::Target::Name(sink.to_string())))
            .map_err(|e| e.to_string())
    }
}

/// Run `pactl` (C locale) and return what it printed.
#[cfg(any(feature = "sound_ops", test))]
pub fn run(pactl: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = Command::new(pactl)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("the sound server does not answer ({e})"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "the sound server refused it ({})",
            err.trim().lines().last().unwrap_or("no reason given")
        ));
    }
    Ok(out.stdout)
}

/// `pactl -f json list <what>`.
#[cfg(any(feature = "sound_ops", test))]
pub fn list(pactl: &Path, what: &str) -> Result<Value, String> {
    serde_json::from_slice(&run(pactl, &["-f", "json", "list", what])?)
        .map_err(|_| format!("pactl list {what} gave no JSON"))
}

/// Put running streams on their remembered outputs; returns how many were moved. A stream that
/// ended meanwhile or may not be moved is skipped.
#[cfg(any(feature = "sound_ops", test))]
pub fn reapply_with(ops: &mut dyn MixerOps, routes: &Routes, only: Option<i64>) -> usize {
    if routes.is_empty() {
        return 0;
    }
    let (Ok(streams), Ok(sinks)) = (ops.list_inputs(), ops.list_sinks()) else {
        return 0;
    };
    plan_refs(routes, &streams, &sinks, only)
        .iter()
        .filter(|m| ops.move_input(m.index, &m.sink).is_ok())
        .count()
}

/// [`reapply_with`] through `pactl`.
#[cfg(any(feature = "sound_ops", test))]
pub fn reapply(pactl: &Path, routes: &Routes, only: Option<i64>) -> usize {
    reapply_with(&mut PactlOps(pactl), routes, only)
}

/// Move every running stream of app `key` to `sink` (a sink name or [`DEFAULT_SINK`]).
#[cfg(any(feature = "sound_ops", test))]
pub fn move_app_with(ops: &mut dyn MixerOps, key: &str, sink: &str) -> Result<usize, String> {
    let streams = ops.list_inputs()?;
    let mut moved = 0;
    let mut failed = None;
    for st in streams.iter().filter(|st| st.key == key) {
        match ops.move_input(st.index, sink) {
            Ok(()) => moved += 1,
            Err(e) => failed = Some(e),
        }
    }
    match failed {
        Some(e) if moved == 0 => Err(e),
        _ => Ok(moved),
    }
}

/// [`move_app_with`] through `pactl`.
#[cfg(any(feature = "sound_ops", test))]
pub fn move_app(pactl: &Path, key: &str, sink: &str) -> Result<usize, String> {
    move_app_with(&mut PactlOps(pactl), key, sink)
}

#[cfg(test)]
#[path = "../tests/unit/src/routing__tests.rs"]
mod tests;
