//! Host names for the live view, from systemd-resolved over varlink. Never on the poll path:
//! names arrive on a reader thread (the names apps actually asked for, CNAME chain included) and
//! optional reverse lookups are rate limited and cached.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::IpAddr;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const MONITOR_SOCKET: &str = "/run/systemd/resolve/io.systemd.Resolve.Monitor";
pub const RESOLVE_SOCKET: &str = "/run/systemd/resolve/io.systemd.Resolve";

/// One varlink call: JSON, NUL-terminated.
pub fn frame(method: &str, params: Value, more: bool) -> Vec<u8> {
    let mut v = json!({"method": method, "parameters": params});
    if more {
        v["more"] = json!(true);
    }
    let mut b = serde_json::to_vec(&v).unwrap_or_default();
    b.push(0);
    b
}

/// The largest reply read (a full cache dump of a busy resolver is well below this).
pub const MAX_FRAME: usize = 4 << 20;

fn too_large() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, "varlink reply larger than the limit")
}

/// Read one NUL-terminated reply of at most `MAX_FRAME` bytes.
pub fn read_reply(r: &mut impl BufRead) -> std::io::Result<Option<Value>> {
    use std::io::Read;
    let mut buf = Vec::new();
    let n = r.take(MAX_FRAME as u64 + 1).read_until(0, &mut buf)?;
    if n == 0 {
        return Ok(None);
    }
    if buf.last() == Some(&0) {
        buf.pop();
    } else if n > MAX_FRAME {
        return Err(too_large());
    }
    serde_json::from_slice(&buf).map(Some).map_err(std::io::Error::other)
}

fn addr_of(v: &Value) -> Option<IpAddr> {
    let bytes: Vec<u8> = v.as_array()?.iter().map(|b| b.as_u64().map(|b| b as u8)).collect::<Option<_>>()?;
    match bytes.len() {
        4 => Some(IpAddr::from(<[u8; 4]>::try_from(bytes).ok()?)),
        16 => Some(IpAddr::from(<[u8; 16]>::try_from(bytes).ok()?)),
        _ => None,
    }
}

/// Every `(address, name)` pair in a resolved reply: answers of `SubscribeQueryResults` and the
/// cache entries of `DumpCache`. The question name is preferred, so a CNAME chain shows the name
/// the app asked for.
pub fn pairs(v: &Value) -> Vec<(IpAddr, String)> {
    let mut out = Vec::new();
    let asked = v
        .pointer("/parameters/question")
        .and_then(|q| q.as_array())
        .and_then(|q| q.first())
        .and_then(|q| q["name"].as_str())
        .map(str::to_string);
    fn walk(v: &Value, asked: &Option<String>, out: &mut Vec<(IpAddr, String)>) {
        match v {
            Value::Object(m) => {
                if let Some(a) = m.get("address").and_then(addr_of) {
                    let own = m.get("key").and_then(|k| k["name"].as_str()).map(str::to_string);
                    if let Some(name) = asked.clone().or(own) {
                        out.push((a, name.trim_end_matches('.').to_string()));
                    }
                }
                for x in m.values() {
                    walk(x, asked, out);
                }
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, asked, out)),
            _ => {}
        }
    }
    walk(v, &asked, &mut out);
    out.sort();
    out.dedup();
    out
}

/// Names seen so far, newest wins; bounded.
#[derive(Debug, Default)]
pub struct Names {
    map: HashMap<IpAddr, (String, Instant)>,
    failed: HashMap<IpAddr, Instant>,
}

const MAX_NAMES: usize = 20_000;
const FAIL_TTL: Duration = Duration::from_secs(600);

impl Names {
    pub fn add(&mut self, ip: IpAddr, name: String) {
        if self.map.len() >= MAX_NAMES {
            if let Some(oldest) = self.map.iter().min_by_key(|(_, (_, t))| *t).map(|(k, _)| *k) {
                self.map.remove(&oldest);
            }
        }
        self.failed.remove(&ip);
        self.map.insert(ip, (name, Instant::now()));
    }

    pub fn get(&self, ip: &IpAddr) -> Option<&str> {
        self.map.get(ip).map(|(n, _)| n.as_str())
    }

    pub fn fail(&mut self, ip: IpAddr) {
        self.failed.insert(ip, Instant::now());
    }

    /// Worth a reverse lookup now: unknown, and no recent failure.
    pub fn wants_ptr(&self, ip: &IpAddr) -> bool {
        !self.map.contains_key(ip) && self.failed.get(ip).is_none_or(|t| t.elapsed() > FAIL_TTL)
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// A subscription stream to resolved's monitor (root only).
pub struct Subscription {
    reader: BufReader<UnixStream>,
}

impl Subscription {
    pub fn open(socket: &Path) -> std::io::Result<Self> {
        let mut s = UnixStream::connect(socket)?;
        s.set_read_timeout(Some(Duration::from_secs(1)))?;
        s.write_all(&frame("io.systemd.Resolve.Monitor.SubscribeQueryResults", json!({}), true))?;
        Ok(Self { reader: BufReader::new(s) })
    }

    /// The next reply, `Ok(None)` on a quiet second.
    pub fn next_reply(&mut self) -> std::io::Result<Option<Value>> {
        match read_reply(&mut self.reader) {
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => Ok(None),
            Ok(None) => Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof)),
            other => other,
        }
    }
}

/// One-shot call. `timeout` bounds the whole call, not each read: a peer that answers one byte
/// at a time still ends within it.
pub fn call(socket: &Path, method: &str, params: Value, timeout: Duration) -> std::io::Result<Value> {
    use std::io::Read;
    let deadline = Instant::now() + timeout;
    let left = || {
        deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::TimedOut))
    };
    let mut s = UnixStream::connect(socket)?;
    s.set_write_timeout(Some(left()?))?;
    s.write_all(&frame(method, params, false))?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 16 << 10];
    loop {
        s.set_read_timeout(Some(left()?))?;
        let n = s.read(&mut chunk)?;
        if n == 0 {
            return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof));
        }
        if let Some(end) = chunk[..n].iter().position(|b| *b == 0) {
            buf.extend_from_slice(&chunk[..end]);
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.len() > MAX_FRAME {
            return Err(too_large());
        }
    }
    serde_json::from_slice(&buf).map_err(std::io::Error::other)
}

/// The cache of resolved, read once when a session opens.
pub fn dump_cache(socket: &Path) -> Vec<(IpAddr, String)> {
    call(socket, "io.systemd.Resolve.Monitor.DumpCache", json!({}), Duration::from_secs(2))
        .map(|v| pairs(&v))
        .unwrap_or_default()
}

/// PTR lookup (2 s at most).
pub fn reverse(socket: &Path, ip: IpAddr) -> Option<String> {
    let (family, bytes): (u32, Vec<u8>) = match ip {
        IpAddr::V4(v) => (2, v.octets().to_vec()),
        IpAddr::V6(v) => (10, v.octets().to_vec()),
    };
    let v = call(
        socket,
        "io.systemd.Resolve.ResolveAddress",
        json!({"family": family, "address": bytes}),
        Duration::from_secs(2),
    )
    .ok()?;
    v.pointer("/parameters/names/0/name").and_then(|n| n.as_str()).map(|n| n.trim_end_matches('.').to_string())
}

pub fn sockets(root: &crate::Config) -> (PathBuf, PathBuf) {
    (root.path(MONITOR_SOCKET), root.path(RESOLVE_SOCKET))
}

#[cfg(test)]
#[path = "../../../tests/unit/src/services/appguard/dns__tests.rs"]
mod tests;
