//! A read-only look at an NTFS volume: is it hibernated, is its journal unfinished, is it marked dirty.
//!
//! The volume is not trusted. Every offset is checked, the bytes handled are capped (made-up zeros of
//! sparse runs too), and the whole look has a time limit.

use serde_json::{json, Value};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::time::{Duration, Instant};

const READ_CAP: u64 = 32 << 20;
const TIME_CAP: Duration = Duration::from_secs(5);
const MAX_RUNS: usize = 65536;
const MAX_LIST: usize = 4096;
const MAX_EXTENSIONS: usize = 512;
const MAX_INDEX_BLOCKS: usize = 4096;

type Res<T> = Result<T, String>;

fn bad<T>(m: &str) -> Res<T> {
    Err(m.into())
}

fn bytes<const N: usize>(b: &[u8], at: usize) -> Res<[u8; N]> {
    at.checked_add(N)
        .and_then(|e| b.get(at..e))
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| "truncated structure".to_string())
}
fn u16_at(b: &[u8], at: usize) -> Res<usize> {
    bytes(b, at).map(|x| usize::from(u16::from_le_bytes(x)))
}
fn u32_at(b: &[u8], at: usize) -> Res<usize> {
    bytes(b, at).map(|x| u32::from_le_bytes(x) as usize)
}
fn u64_at(b: &[u8], at: usize) -> Res<u64> {
    bytes(b, at).map(u64::from_le_bytes)
}
fn text16(b: &[u8]) -> String {
    let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    String::from_utf16_lossy(&units)
}
/// The file reference without its sequence number.
fn record_number(x: u64) -> u64 {
    x & 0xFFFF_FFFF_FFFF
}

/// Undo the update sequence of a record: the last two bytes of each 512 hold a check value.
fn fixup(mut b: Vec<u8>, what: &str) -> Res<Vec<u8>> {
    let (at, n) = (u16_at(&b, 4)?, u16_at(&b, 6)?);
    if n < 1 || at + 2 * n > b.len() || (n - 1) * 512 > b.len() {
        return Err(format!("{what}: bad update sequence"));
    }
    let check = [b[at], b[at + 1]];
    for i in 1..n {
        let end = i * 512;
        if b[end - 2..end] != check {
            return Err(format!("{what}: torn record"));
        }
        (b[end - 2], b[end - 1]) = (b[at + 2 * i], b[at + 2 * i + 1]);
    }
    Ok(b)
}

/// First cluster in the stream, first cluster on the volume (`None` = sparse), length.
type Run = (u64, Option<u64>, u64);

fn decode_runs(b: &[u8], start_vcn: u64) -> Res<Vec<Run>> {
    let (mut runs, mut vcn, mut lcn, mut at) = (Vec::new(), start_vcn, 0i64, 0);
    while let Some(head) = b.get(at).copied().filter(|h| *h != 0) {
        let (len_n, off_n) = (usize::from(head & 15), usize::from(head >> 4));
        let Some(body) = b.get(at + 1..at + 1 + len_n + off_n).filter(|_| (1..=8).contains(&len_n) && off_n <= 8) else {
            return bad("bad run list");
        };
        if runs.len() >= MAX_RUNS {
            return bad("run list too large");
        }
        let len = body[..len_n].iter().rev().fold(0u64, |n, x| (n << 8) | u64::from(*x));
        if len == 0 {
            return bad("bad run list");
        }
        let place = if off_n == 0 {
            None
        } else {
            let off = &body[len_n..];
            let start = if off[off_n - 1] & 0x80 != 0 { -1i64 } else { 0 };
            let step = off.iter().rev().fold(start, |n, x| (n << 8) | i64::from(*x));
            lcn = lcn.checked_add(step).filter(|l| *l >= 0).ok_or("bad run list")?;
            Some(lcn as u64)
        };
        runs.push((vcn, place, len));
        vcn = vcn.checked_add(len).ok_or("bad run list")?;
        at += 1 + len_n + off_n;
    }
    Ok(runs)
}

/// Sort combined runs from multiple attribute extents and reject any overlapping or overflowing VCN ranges.
fn normalize_runs(runs: &mut [Run]) -> Res<()> {
    runs.sort_by_key(|r| r.0);
    let mut prev_end: Option<u64> = None;
    for &(start, _, len) in runs.iter() {
        if len == 0 {
            return bad("bad run list");
        }
        let end = start.checked_add(len).ok_or("bad run list")?;
        if let Some(pe) = prev_end {
            if start < pe {
                return bad("overlapping runs");
            }
        }
        prev_end = Some(end);
    }
    Ok(())
}

#[derive(Debug, Clone)]
struct Attr {
    kind: usize,
    name: String,
    /// `None` = the value is not in the record but in `runs`.
    value: Option<Vec<u8>>,
    size: u64,
    lowest_vcn: u64,
    runs: Vec<Run>,
}

fn attribute(rec: &[u8], at: usize) -> Res<(Attr, usize)> {
    let len = u32_at(rec, at + 4)?;
    let Some(a) = at.checked_add(len).and_then(|e| rec.get(at..e)).filter(|_| len >= 24) else {
        return bad("bad attribute length");
    };
    let (name_len, name_at) = (usize::from(a[9]) * 2, u16_at(a, 10)?);
    let name = match name_len {
        0 => String::new(),
        n => text16(a.get(name_at..name_at + n).ok_or("bad attribute name")?),
    };
    let (value, size, lowest_vcn, runs) = if a[8] != 0 {
        let lowest_vcn = u64_at(a, 0x10)?;
        let highest_vcn = u64_at(a, 0x18)?;
        let runs_slice = a.get(u16_at(a, 0x20)?..).ok_or("bad attribute mapping")?;
        let decoded = decode_runs(runs_slice, lowest_vcn)?;
        if !decoded.is_empty() && highest_vcn != u64::MAX && lowest_vcn > highest_vcn {
            return bad("bad attribute VCN range");
        }
        (None, u64_at(a, 0x30)?, lowest_vcn, decoded)
    } else {
        let (n, from) = (u32_at(a, 0x10)?, u16_at(a, 0x14)?);
        let v = from.checked_add(n).and_then(|e| a.get(from..e)).ok_or("bad resident value")?;
        (Some(v.to_vec()), n as u64, 0, Vec::new())
    };
    Ok((Attr { kind: u32_at(a, 0)?, name, value, size, lowest_vcn, runs }, len))
}

fn attributes(rec: &[u8]) -> Res<Vec<Attr>> {
    let (mut out, mut at) = (Vec::new(), u16_at(rec, 0x14)?);
    while at + 8 <= rec.len() && u32_at(rec, at)? != 0xFFFF_FFFF {
        let (a, len) = attribute(rec, at)?;
        out.push(a);
        at += len;
        if out.len() > 512 {
            return bad("too many attributes");
        }
    }
    Ok(out)
}

struct Entry {
    name: String,
    record: u64,
    /// Block with the entries that sort before this one.
    below: Option<u64>,
}

fn entries(b: &[u8], start: usize, end: usize) -> Res<Vec<Entry>> {
    let (mut out, mut at) = (Vec::new(), start);
    while at + 16 <= end {
        let (len, key, flags) = (u16_at(b, at + 8)?, u16_at(b, at + 10)?, u16_at(b, at + 12)?);
        let Some(e) = b.get(at..at + len).filter(|_| len >= 16 && at + len <= end + 8) else {
            return bad("bad index entry");
        };
        let mut name = String::new();
        if flags & 2 == 0 && key >= 0x42 {
            let n = usize::from(*e.get(16 + 0x40).ok_or("bad index entry")?) * 2;
            name = text16(e.get(16 + 0x42..16 + 0x42 + n).ok_or("bad index entry")?);
        }
        let below = if flags & 1 != 0 { Some(u64_at(e, len - 8)?) } else { None };
        out.push(Entry { name, record: record_number(u64_at(e, 0)?), below });
        if flags & 2 != 0 {
            break;
        }
        at += len;
    }
    Ok(out)
}

struct Volume<'a> {
    f: &'a File,
    cluster: u64,
    mft: u64,
    record: usize,
    index: usize,
    mft_runs: Vec<Run>,
    handled: Cell<u64>,
    end: Instant,
}

impl<'a> Volume<'a> {
    fn open(f: &'a File) -> Res<Self> {
        let mut boot = [0u8; 512];
        f.read_exact_at(&mut boot, 0).map_err(|e| format!("the volume cannot be read: {e}"))?;
        if &boot[3..11] != b"NTFS    " {
            return bad("not an NTFS volume (no NTFS boot sector)");
        }
        let sector = u16_at(&boot, 0x0B)? as u64;
        let per = match boot[0x0D] {
            n @ 0x81.. => 1u64.checked_shl(256 - u32::from(n)).unwrap_or(0),
            n => u64::from(n),
        };
        let cluster = sector.checked_mul(per).filter(|c| (256..=2 << 20).contains(c));
        let Some(cluster) = cluster.filter(|_| [256, 512, 1024, 2048, 4096].contains(&sector)) else {
            return bad("unusual boot sector (sector or cluster size)");
        };
        let size = |b: u8| match b as i8 {
            n @ 1.. => n as u64 * cluster,
            n => 1u64.checked_shl(u32::from(n.unsigned_abs())).unwrap_or(0),
        };
        let record = size(boot[0x40]);
        if !(256..=65536).contains(&record) {
            return bad("unusual record size");
        }
        let mut v = Volume {
            f,
            cluster,
            mft: u64_at(&boot, 0x30)?,
            record: record as usize,
            index: size(boot[0x44]).min(1 << 20) as usize,
            mft_runs: Vec::new(),
            handled: Cell::new(0),
            end: Instant::now() + TIME_CAP,
        };
        let first = v.record_at(v.mft.checked_mul(cluster).ok_or("bad offset")?)?;
        let all = attributes(&first)?;
        let data = all.iter().find(|a| a.kind == 0x80 && a.name.is_empty() && a.value.is_none());
        v.mft_runs = data.ok_or("the file table has no data")?.runs.clone();
        if all.iter().any(|a| a.kind == 0x20) {
            // A fragmented file table: more runs elsewhere.
            let more = v.more_runs(&first, 0, 0, 0x80, "")?;
            v.mft_runs.extend(more);
        }
        normalize_runs(&mut v.mft_runs)?;
        Ok(v)
    }

    /// Everything handed out counts, read or made up.
    fn count(&self, n: u64) -> Res<()> {
        self.handled.set(self.handled.get().saturating_add(n));
        if self.handled.get() > READ_CAP {
            return bad("read limit reached");
        }
        if Instant::now() > self.end {
            return bad("the volume took too long to read");
        }
        Ok(())
    }

    fn read(&self, at: u64, n: usize) -> Res<Vec<u8>> {
        self.count(n as u64)?;
        let mut b = vec![0; n];
        self.f.read_exact_at(&mut b, at).map_err(|e| format!("read failed at {at}: {e}"))?;
        Ok(b)
    }

    fn stream(&self, runs: &[Run], mut at: u64, mut n: usize) -> Res<Vec<u8>> {
        let mut out = Vec::new();
        while n > 0 {
            let (vcn, within) = (at / self.cluster, at % self.cluster);
            let chunk = n.min((self.cluster - within) as usize);
            let run = runs.iter().find(|r| r.0 <= vcn && vcn - r.0 < r.2).ok_or("outside the run list")?;
            match run.1 {
                None => {
                    self.count(chunk as u64)?;
                    out.resize(out.len() + chunk, 0);
                }
                Some(lcn) => {
                    let place = lcn
                        .checked_add(vcn - run.0)
                        .and_then(|c| c.checked_mul(self.cluster))
                        .and_then(|b| b.checked_add(within))
                        .ok_or("bad offset")?;
                    out.extend(self.read(place, chunk)?);
                }
            }
            at = at.checked_add(chunk as u64).ok_or("bad offset")?;
            n -= chunk;
        }
        Ok(out)
    }

    fn checked_record(raw: Vec<u8>) -> Res<Vec<u8>> {
        if raw.starts_with(b"FILE") { fixup(raw, "file record") } else { bad("a file record has no signature") }
    }

    fn record_at(&self, at: u64) -> Res<Vec<u8>> {
        Self::checked_record(self.read(at, self.record)?)
    }

    fn record(&self, n: u64) -> Res<Vec<u8>> {
        let at = n.checked_mul(self.record as u64).filter(|_| n <= 1 << 32).ok_or("bad record number")?;
        if self.mft_runs.is_empty() {
            return bad("the file table is empty");
        }
        Self::checked_record(self.stream(&self.mft_runs, at, self.record)?)
    }

    /// Type, name, first cluster and record of everything in the attribute list of a record.
    fn listed(&self, base: &[u8]) -> Res<Vec<(usize, String, u64, u64)>> {
        let all = attributes(base)?;
        let Some(list) = all.iter().find(|a| a.kind == 0x20) else { return Ok(Vec::new()) };
        let v = self.value(list, 1 << 20)?;
        let (mut out, mut at) = (Vec::new(), 0);
        while at + 26 <= v.len() {
            let len = u16_at(&v, at + 4)?;
            let Some(e) = v.get(at..at + len).filter(|_| len >= 26) else { break };
            let (n, from) = (usize::from(e[6]) * 2, usize::from(e[7]));
            let name = if n == 0 { String::new() } else { text16(e.get(from..from + n).ok_or("bad attribute list")?) };
            out.push((u32_at(e, 0)?, name, u64_at(e, 8)?, record_number(u64_at(e, 16)?)));
            if out.len() >= MAX_LIST {
                return bad("attribute list too large");
            }
            at += len;
        }
        Ok(out)
    }

    /// Runs of an attribute that are kept in other records.
    fn more_runs(&self, base: &[u8], number: u64, base_rec: u64, kind: usize, name: &str) -> Res<Vec<Run>> {
        let (mut runs, mut seen) = (Vec::new(), BTreeSet::new());
        seen.insert(number);
        for (t, n, lowest_vcn, rec) in self.listed(base)? {
            if t != kind || n != name || (rec == base_rec && lowest_vcn == 0) || !seen.insert(rec) {
                continue;
            }
            if seen.len() > MAX_EXTENSIONS {
                return bad("too many extension records");
            }
            for a in attributes(&self.record(rec)?)? {
                if a.kind == kind && a.name == name && a.value.is_none() && !(rec == base_rec && a.lowest_vcn == 0) {
                    runs.extend(a.runs);
                }
            }
            if runs.len() > MAX_RUNS {
                return bad("too many runs");
            }
        }
        Ok(runs)
    }

    fn attr(&self, number: u64, kind: usize, name: &str) -> Res<Option<Attr>> {
        let rec = self.record(number)?;
        let pick = |all: Vec<Attr>| all.into_iter().find(|a| a.kind == kind && a.name == name && a.lowest_vcn == 0);
        let mut found = pick(attributes(&rec)?);
        let mut base_rec = number;
        if found.is_none() {
            let place = self.listed(&rec)?.into_iter().find(|e| e.0 == kind && e.1 == name && e.2 == 0 && e.3 != number);
            if let Some(e) = place {
                base_rec = e.3;
                found = pick(attributes(&self.record(e.3)?)?);
            }
        }
        if let Some(a) = found.as_mut().filter(|a| a.value.is_none()) {
            a.runs.extend(self.more_runs(&rec, number, base_rec, kind, name)?);
            normalize_runs(&mut a.runs)?;
        }
        Ok(found)
    }

    fn value(&self, a: &Attr, n: usize) -> Res<Vec<u8>> {
        let n = a.size.min(n as u64) as usize;
        match &a.value {
            Some(v) => Ok(v[..n.min(v.len())].to_vec()),
            None => self.stream(&a.runs, 0, n),
        }
    }

    /// The volume's flags and its format version.
    fn flags(&self) -> Res<(usize, String)> {
        let a = self.attr(3, 0x70, "")?;
        let v = a.and_then(|a| a.value).filter(|v| v.len() >= 12).ok_or("no volume information")?;
        Ok((u16_at(&v, 10)?, format!("{}.{}", v[8], v[9])))
    }

    /// Is the journal finished, its version, and why not.
    fn journal(&self) -> Res<(bool, String, &'static str)> {
        let a = self.attr(2, 0x80, "")?.ok_or("the journal has no data")?;
        let head = self.value(&a, 4096)?;
        if !head.starts_with(b"RSTR") && !head.starts_with(b"CHKD") {
            if head.iter().all(|b| *b == 0xFF) {
                return Ok((true, String::new(), "the journal is empty (reset)"));
            }
            return bad("the journal has no restart page");
        }
        let page = u32_at(&head, 16)?;
        if !page.is_power_of_two() || !(512..=65536).contains(&page) {
            return bad("the journal has a bad page size");
        }
        let mut best: Option<(u64, usize, usize, String)> = None;
        for start in [0, page] {
            if (start + page) as u64 > a.size {
                continue;
            }
            let raw = self.value(&a, start + page)?.split_off(start);
            if raw.starts_with(b"CHKD") {
                return Ok((false, String::new(), "a disk check left the journal unfinished"));
            }
            let Some(p) = Some(raw).filter(|r| r.starts_with(b"RSTR")).and_then(|r| fixup(r, "journal").ok()) else {
                continue;
            };
            let at = u16_at(&p, 24)?;
            if at + 16 > p.len() {
                continue;
            }
            let version = format!("{}.{}", u16_at(&p, 28)?, u16_at(&p, 26)?);
            let now = (u64_at(&p, at)?, u16_at(&p, at + 12)?, u16_at(&p, at + 14)?, version);
            if best.as_ref().is_none_or(|b| now.0 > b.0) {
                best = Some(now);
            }
        }
        let (_, in_use, flags, version) = best.ok_or("the journal has no valid restart page")?;
        let clean = in_use == 0xFFFF || flags & 2 != 0;
        Ok((clean, version, if clean { "" } else { "the journal holds changes that were not written" }))
    }

    /// Record of a file in the top folder.
    fn find(&self, want: &str) -> Res<Option<u64>> {
        let root = self.attr(5, 0x90, "$I30")?.and_then(|a| a.value).ok_or("the top folder has no index")?;
        let block = match u32_at(&root, 8)? {
            0 => self.index,
            n => n,
        };
        if !block.is_power_of_two() || !(512..=65536).contains(&block) {
            return bad("unusual index block size");
        }
        let range = |b: &[u8], at: usize| Ok::<_, String>((at + u32_at(b, at)?, at + u32_at(b, at + 4)?));
        let mut todo = Vec::new();
        let look = |list: Vec<Entry>, todo: &mut Vec<u64>| {
            let hit = list.iter().find(|e| e.name.eq_ignore_ascii_case(want)).map(|e| e.record);
            todo.extend(list.iter().filter_map(|e| e.below));
            hit
        };
        let (from, to) = range(&root, 16)?;
        if let Some(r) = look(entries(&root, from, to)?, &mut todo) {
            return Ok(Some(r));
        }
        if todo.is_empty() {
            return Ok(None);
        }
        let blocks = self.attr(5, 0xA0, "$I30")?.ok_or("the top folder's index is incomplete")?;
        let unit = if block as u64 >= self.cluster { self.cluster } else { 512 };
        let mut seen = BTreeSet::new();
        while let Some(n) = todo.pop() {
            if !seen.insert(n) {
                continue;
            }
            if seen.len() > MAX_INDEX_BLOCKS {
                return bad("the top folder's index is too large");
            }
            let raw = self.stream(&blocks.runs, n.checked_mul(unit).ok_or("bad offset")?, block)?;
            if !raw.starts_with(b"INDX") {
                return bad("an index block has no signature");
            }
            let b = fixup(raw, "index block")?;
            let (from, to) = range(&b, 24)?;
            if let Some(r) = look(entries(&b, from, to)?, &mut todo) {
                return Ok(Some(r));
            }
        }
        Ok(None)
    }

    /// The hibernation file: its first four bytes and its size.
    fn hibernation(&self) -> Res<Option<(Vec<u8>, u64)>> {
        let Some(n) = self.find("hiberfil.sys")? else { return Ok(None) };
        Ok(Some(match self.attr(n, 0x80, "")? {
            Some(a) if a.size > 0 => (self.value(&a, 4)?, a.size),
            _ => (Vec::new(), 0),
        }))
    }
}

/// A result that says only that nothing could be told.
pub fn unknown(why: &str) -> Value {
    json!({"ntfs": false, "error": why, "state": "unknown"})
}

/// Every fact the clients show; problems go to `error`. `state` is `hibernated`, `unclean`, `dirty`,
/// `clean` or `unknown`.
pub fn probe(f: &File) -> Value {
    let mut out = json!({
        "ntfs": false, "dirty": null, "log_clean": null, "hiberfil": null, "hiber_magic": "",
        "hibernated": null, "flags": null, "ntfs_version": "", "log_version": "", "why": "", "error": "",
    });
    let result = (|| {
        let v = Volume::open(f)?;
        out["ntfs"] = json!(true);
        let (flags, version) = v.flags()?;
        out["flags"] = json!(flags);
        out["ntfs_version"] = json!(version);
        out["dirty"] = json!(flags & 1 != 0);
        let (clean, version, why) = v.journal()?;
        out["log_clean"] = json!(clean);
        out["log_version"] = json!(version);
        out["why"] = json!(why);
        let file = v.hibernation()?;
        out["hiberfil"] = json!(file.is_some());
        let (magic, size) = file.clone().unwrap_or_default();
        out["hiber_magic"] = json!(magic.iter().map(|b| *b as char).collect::<String>());
        let held = [&b"hibr"[..], b"HIBR", b"rstr", b"RSTR"].contains(&&magic[..]) || (1..4096).contains(&size);
        out["hibernated"] = json!(file.is_some() && held);
        Ok::<(), String>(())
    })();
    let state = match &result {
        Err(_) => "unknown",
        Ok(()) if out["hibernated"] == true => "hibernated",
        Ok(()) if out["log_clean"] == false => "unclean",
        Ok(()) if out["dirty"] == true => "dirty",
        Ok(()) => "clean",
    };
    out["error"] = json!(result.err().unwrap_or_default());
    out["state"] = json!(state);
    out
}

#[cfg(test)]
#[path = "../tests/unit/src/ntfs__tests.rs"]
pub mod tests;
