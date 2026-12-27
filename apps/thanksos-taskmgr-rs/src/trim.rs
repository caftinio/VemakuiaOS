//! "Trim Idle Apps": which apps of the current user to offer for closing. The selection is pure
//! over a `/proc`-shaped folder, so it is tested on fixtures.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::Path;

use thanksos_common_rs::protected::{self, Protection};

/// `640 MB` / `1.5 GB` (Ukrainian `МБ` / `ГБ`, decimal comma).
pub fn format_mem_kb(kb: u64, uk: bool) -> String {
    let (mb, gb) = if uk { ("МБ", "ГБ") } else { ("MB", "GB") };
    if kb >= 1024 * 1024 {
        let v = format!("{:.1}", kb as f64 / (1024.0 * 1024.0));
        format!("{} {gb}", if uk { v.replace('.', ",") } else { v })
    } else {
        format!("{} {mb}", (kb + 512) / 1024)
    }
}


/// One process as `/proc` shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcRec {
    pub pid: u32,
    pub ppid: u32,
    pub uid: u32,
    pub comm: String,
    pub cmdline: Vec<String>,
    pub rss_kb: u64,
    pub kthread: bool,
    /// Start time since boot in clock ticks (`stat` field 22): with the PID, who this process is.
    pub start: u64,
}

const PF_KTHREAD: u64 = 0x0020_0000;

/// The fields of a `stat` line after `comm`, which may hold spaces and parentheses itself.
fn stat_fields(stat: &str) -> Option<std::str::SplitWhitespace<'_>> {
    Some(stat.get(stat.rfind(')')? + 1..)?.split_whitespace())
}

/// Start time (`stat` field 22) of a `/proc/<pid>/stat` line.
pub fn parse_stat_start(stat: &str) -> Option<u64> {
    // Field 3 (state) is the first after `comm`, so field 22 is the 20th.
    stat_fields(stat)?.nth(19)?.parse().ok()
}

/// Start time of `pid` as it is now, or `None` when it is gone.
pub fn read_start(proc_root: &Path, pid: u32) -> Option<u64> {
    parse_stat_start(&fs::read_to_string(proc_root.join(pid.to_string()).join("stat")).ok()?)
}

fn read_proc(dir: &Path, pid: u32) -> Option<ProcRec> {
    let status = fs::read_to_string(dir.join("status")).ok()?;
    let field = |k: &str| status.lines().find_map(|l| l.strip_prefix(k)).map(str::trim);
    let uid = field("Uid:")?.split_whitespace().next()?.parse().ok()?;
    let ppid = field("PPid:")?.parse().ok()?;
    let rss_kb = field("VmRSS:").and_then(|v| v.split_whitespace().next()?.parse().ok()).unwrap_or(0);
    let comm = fs::read_to_string(dir.join("comm"))
        .map(|c| c.trim_end_matches('\n').to_string())
        .unwrap_or_else(|_| field("Name:").unwrap_or("").to_string());
    let stat = fs::read_to_string(dir.join("stat")).ok()?;
    let flags = stat_fields(&stat).and_then(|mut f| f.nth(6)?.parse::<u64>().ok());
    // Without a start time a process cannot be told apart from a later one with its PID.
    let start = parse_stat_start(&stat)?;
    let cmdline: Vec<String> = fs::read(dir.join("cmdline"))
        .map(|raw| {
            raw.split(|b| *b == 0).filter(|s| !s.is_empty()).map(|s| String::from_utf8_lossy(s).into_owned()).collect()
        })
        .unwrap_or_default();
    let kthread = pid == 2 || ppid == 2 || flags.is_some_and(|f| f & PF_KTHREAD != 0);
    Some(ProcRec { pid, ppid, uid, comm, cmdline, rss_kb, kthread, start })
}

/// Every process of a `/proc`-shaped folder that can still be read.
pub fn scan_procs(proc_root: &Path) -> Vec<ProcRec> {
    let Ok(rd) = fs::read_dir(proc_root) else { return Vec::new() };
    let mut out: Vec<ProcRec> = rd
        .flatten()
        .filter_map(|e| {
            let pid: u32 = e.file_name().to_str()?.parse().ok()?;
            read_proc(&e.path(), pid)
        })
        .collect();
    out.sort_by_key(|r| r.pid);
    out
}

/// Proportional set size (shared pages split between their users) from `smaps_rollup`.
pub fn read_pss_kb(proc_root: &Path, pid: u32) -> Option<u64> {
    let text = fs::read_to_string(proc_root.join(pid.to_string()).join("smaps_rollup")).ok()?;
    text.lines().find_map(|l| l.strip_prefix("Pss:")?.split_whitespace().next()?.parse().ok())
}

/// Verified game processes of this user's Game Mode (`<runtime>/thanksos/gamemode/{sched,state}.json`,
/// `{"on": true, "game_pids": [...]}`); empty while Game Mode is off.
pub fn read_game_pids(runtime_dir: &Path) -> HashSet<u32> {
    let dir = runtime_dir.join("thanksos/gamemode");
    for name in ["sched.json", "state.json"] {
        let Ok(meta) = fs::symlink_metadata(dir.join(name)) else { continue };
        if !meta.file_type().is_file() || meta.len() > 64 * 1024 {
            return HashSet::new();
        }
        let Ok(text) = fs::read_to_string(dir.join(name)) else { return HashSet::new() };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return HashSet::new() };
        if v.get("on").and_then(serde_json::Value::as_bool) != Some(true) {
            return HashSet::new();
        }
        return v
            .get("game_pids")
            .and_then(serde_json::Value::as_array)
            .map(|a| a.iter().filter_map(|p| p.as_u64()).filter_map(|p| u32::try_from(p).ok()).filter(|p| *p > 1).collect())
            .unwrap_or_default();
    }
    HashSet::new()
}

/// The scheduler's public state (`/run/thanksos-sched-pub/state`).
pub const SCHED_STATE: &str = "/run/thanksos-sched-pub/state";

/// Games the scheduler has detected.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SchedGames {
    pub pids: HashSet<u32>,
    /// Process names to treat as games: only filled by a scheduler that reports games but
    /// publishes no `game_pids=` line.
    pub names: Vec<String>,
}

/// Reads the scheduler's `key=value` state: `game_pids=<pid>,<pid>` (or `none`). An older
/// scheduler has no `game_pids=` line; then the `name(pid)` entries of `names=` give the PIDs, and
/// while `games=` is above zero the names count too.
pub fn parse_sched_state(text: &str) -> SchedGames {
    let mut out = SchedGames::default();
    let mut games = 0u64;
    let mut pid_line = false;
    let mut listed: Vec<(String, Option<u32>)> = Vec::new();
    let pid_of = |s: &str| s.trim().parse::<u32>().ok().filter(|p| *p > 1);
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim();
        match k.trim() {
            "games" => games = v.parse().unwrap_or(0),
            "game_pids" => {
                pid_line = true;
                out.pids.extend(v.split(',').filter_map(pid_of));
            }
            "names" if v != "none" => {
                for entry in v.split(',').map(str::trim).filter(|e| !e.is_empty()) {
                    let parsed = entry
                        .strip_suffix(')')
                        .and_then(|e| e.rsplit_once('('))
                        .map(|(name, pid)| (name.to_string(), pid_of(pid)));
                    listed.push(parsed.unwrap_or_else(|| (entry.to_string(), None)));
                }
            }
            _ => {}
        }
    }
    if !pid_line {
        out.pids.extend(listed.iter().filter_map(|(_, p)| *p));
        if games > 0 {
            out.names = listed.into_iter().map(|(n, _)| n).filter(|n| !n.is_empty()).collect();
        }
    }
    out
}

/// [`parse_sched_state`] of a file; nothing when it is missing, not a plain file or too big.
pub fn read_sched_games(path: &Path) -> SchedGames {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_file() && m.len() <= 64 * 1024 => {
            fs::read_to_string(path).map(|t| parse_sched_state(&t)).unwrap_or_default()
        }
        _ => SchedGames::default(),
    }
}

/// Every game process right now: Game Mode's verified PIDs, the scheduler's PIDs, and (for an
/// older scheduler) processes named like one of its games.
pub fn game_pids_now(procs: &[ProcRec], runtime_dir: &Path, sched_state: &Path) -> HashSet<u32> {
    let mut out = read_game_pids(runtime_dir);
    let sched = read_sched_games(sched_state);
    out.extend(sched.pids);
    if !sched.names.is_empty() {
        // The scheduler writes names with blanks turned into `_`.
        let safe = |c: &str| c.chars().map(|ch| if ch.is_whitespace() { '_' } else { ch }).collect::<String>();
        out.extend(procs.iter().filter(|r| sched.names.contains(&safe(&r.comm))).map(|r| r.pid));
    }
    out
}

/// One app the dialog offers to close: a process tree of the current user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// Top of the tree; also what the name and icon are taken from.
    pub root_pid: u32,
    pub name: String,
    /// The whole tree, root first.
    pub pids: Vec<u32>,
    /// Start time of each of `pids`, in the same order.
    pub starts: Vec<u64>,
    pub mem_kb: u64,
}

impl Candidate {
    /// The recorded start time of `pid`, when it is part of this app.
    pub fn start_of(&self, pid: u32) -> Option<u64> {
        self.pids.iter().position(|p| *p == pid).map(|i| self.starts[i])
    }
}

/// What the selection must leave alone.
pub struct Exclude<'a> {
    pub uid: u32,
    /// Task Manager itself (and every tree it runs inside).
    pub own_pid: u32,
    /// Game processes: a tree holding one, or running under one, is never offered.
    pub game_pids: &'a HashSet<u32>,
    /// Processes owning a normal app window. `Some` = only trees with a window count as apps.
    pub window_pids: Option<&'a HashSet<u32>>,
}

/// Protected (critical or session) by the shared list, or a kernel thread.
fn is_system(r: &ProcRec) -> bool {
    r.kthread || r.pid <= 1 || protected::classify_by_names(r.pid, &r.comm, &r.cmdline) != Protection::None
}

/// Parents of `pid`, nearest first; the guard covers a malformed (looping) table.
fn ancestors_in(by_pid: &HashMap<u32, &ProcRec>, pid: u32) -> Vec<u32> {
    let mut out = Vec::new();
    let mut at = pid;
    for _ in 0..by_pid.len() {
        match by_pid.get(&at).map(|r| r.ppid) {
            Some(p) if p > 0 && p != at => {
                out.push(p);
                at = p;
            }
            _ => break,
        }
    }
    out
}

/// `c` checked again against a fresh process table and fresh exclusions, right before acting.
/// `None` when its top process is gone or is another process now, when any part of it is
/// protected, another user's or Task Manager, or when it holds a game, runs under one, or would
/// take one (or Task Manager) with it. Parts that ended meanwhile are left out.
pub fn revalidate(c: &Candidate, procs: &[ProcRec], ex: &Exclude<'_>) -> Option<Candidate> {
    if c.pids.len() != c.starts.len() || c.pids.first() != Some(&c.root_pid) {
        return None;
    }
    let by_pid: HashMap<u32, &ProcRec> = procs.iter().map(|r| (r.pid, r)).collect();
    let mut out = Candidate { pids: Vec::new(), starts: Vec::new(), ..c.clone() };
    for (&pid, &start) in c.pids.iter().zip(&c.starts) {
        match by_pid.get(&pid) {
            Some(r) if r.start == start => {
                if r.uid != ex.uid || r.pid == ex.own_pid || is_system(r) || ex.game_pids.contains(&pid) {
                    return None;
                }
                out.pids.push(pid);
                out.starts.push(start);
            }
            // Ended (or its PID was taken again): not part of the app any more.
            _ if pid != c.root_pid => {}
            _ => return None,
        }
    }
    let mut keep_off: HashSet<u32> = ancestors_in(&by_pid, ex.own_pid).into_iter().collect();
    for g in ex.game_pids {
        keep_off.extend(ancestors_in(&by_pid, *g));
    }
    let under_game = ancestors_in(&by_pid, c.root_pid).iter().any(|a| ex.game_pids.contains(a));
    if keep_off.contains(&c.root_pid) || under_game {
        return None;
    }
    Some(out)
}

/// The `limit` app trees of `uid` that use the most memory. Memory is the sum of PSS over the
/// tree (RSS where PSS cannot be read); `pss` is only asked for the trees that can still make it.
pub fn select_candidates(
    procs: &[ProcRec],
    ex: &Exclude<'_>,
    mut pss: impl FnMut(u32) -> Option<u64>,
    limit: usize,
) -> Vec<Candidate> {
    let by_pid: HashMap<u32, &ProcRec> = procs.iter().map(|r| (r.pid, r)).collect();
    let eligible = |pid: u32| {
        by_pid.get(&pid).is_some_and(|r| r.uid == ex.uid && r.pid != ex.own_pid && !is_system(r))
    };
    // Climbs through eligible parents only; the guard covers a malformed (looping) table.
    let parent = |pid: u32| by_pid.get(&pid).map(|r| r.ppid).filter(|p| *p != pid && eligible(*p));

    // Roots: a window owner, raised through parents of the same program (helper processes of a
    // multi-process app), never into a launcher or another program.
    let mut roots: HashSet<u32> = HashSet::new();
    let starts: Vec<u32> = match ex.window_pids {
        Some(w) => w.iter().copied().filter(|p| eligible(*p)).collect(),
        None => procs.iter().map(|r| r.pid).filter(|p| eligible(*p) && parent(*p).is_none()).collect(),
    };
    for start in starts {
        let comm = &by_pid[&start].comm;
        let mut top = start;
        for _ in 0..procs.len() {
            match parent(top) {
                Some(p) if by_pid[&p].comm == *comm => top = p,
                _ => break,
            }
        }
        roots.insert(top);
    }

    // Every eligible process joins its nearest root.
    let mut trees: HashMap<u32, Vec<u32>> = HashMap::new();
    for r in procs.iter().filter(|r| eligible(r.pid)) {
        let mut at = r.pid;
        for _ in 0..procs.len() {
            if roots.contains(&at) {
                trees.entry(at).or_default().push(r.pid);
                break;
            }
            match parent(at) {
                Some(p) => at = p,
                None => break,
            }
        }
    }

    // Never a tree with a game in it, under a game, above a game (a launcher that would take the
    // game with it), or above Task Manager.
    let ancestors = |pid: u32| ancestors_in(&by_pid, pid);
    let mut keep_off: HashSet<u32> = ancestors(ex.own_pid).into_iter().collect();
    for g in ex.game_pids {
        keep_off.extend(ancestors(*g));
    }
    trees.retain(|root, pids| {
        !keep_off.contains(root)
            && !pids.iter().any(|p| ex.game_pids.contains(p))
            && !ancestors(*root).iter().any(|a| ex.game_pids.contains(a))
    });

    let rss = |pids: &[u32]| pids.iter().map(|p| by_pid[p].rss_kb).sum::<u64>();
    let mut ranked: Vec<(u32, Vec<u32>, u64)> = trees.into_iter().map(|(root, pids)| {
        let m = rss(&pids);
        (root, pids, m)
    }).collect();
    ranked.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));
    // RSS counts shared pages once per process, so it only pre-selects; PSS decides.
    ranked.truncate(limit.saturating_mul(2).max(limit));
    let mut out: Vec<Candidate> = ranked
        .into_iter()
        .map(|(root, mut pids, _)| {
            pids.sort_unstable();
            pids.retain(|p| *p != root);
            pids.insert(0, root);
            let mem_kb = pids.iter().map(|p| pss(*p).unwrap_or(by_pid[p].rss_kb)).sum();
            let starts = pids.iter().map(|p| by_pid[p].start).collect();
            Candidate { root_pid: root, name: by_pid[&root].comm.clone(), pids, starts, mem_kb }
        })
        .filter(|c| c.mem_kb > 0)
        .collect();
    out.sort_by(|a, b| b.mem_kb.cmp(&a.mem_kb).then(a.root_pid.cmp(&b.root_pid)));
    out.truncate(limit);
    out
}

/// Why a polite `SIGTERM` was not sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotSent {
    /// The process has ended.
    Gone,
    /// Its PID belongs to another process now.
    Changed,
    /// The kernel has no process descriptors; a bare PID signal could hit a newcomer.
    Unsupported,
    Failed,
}

fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

/// `SIGTERM` to the process `pid` that started at `start`, and to no other: a process descriptor
/// is taken first, then the start time is checked, then the signal goes through the descriptor.
/// If the PID is taken again after the check, the descriptor still names the process checked.
pub fn terminate_verified(proc_root: &Path, pid: u32, start: u64) -> Result<(), NotSent> {
    let raw_pid = libc::pid_t::try_from(pid).ok().filter(|p| *p > 1).ok_or(NotSent::Failed)?;
    // SAFETY: plain syscall without pointers.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, raw_pid, 0) };
    if fd < 0 {
        return Err(match errno() {
            libc::ENOSYS => NotSent::Unsupported,
            libc::ESRCH => NotSent::Gone,
            _ => NotSent::Failed,
        });
    }
    let fd = i32::try_from(fd).map_err(|_| NotSent::Failed)?;
    // SAFETY: `fd` is a fresh descriptor nobody else owns.
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    match read_start(proc_root, pid) {
        Some(s) if s == start => {}
        Some(_) => return Err(NotSent::Changed),
        None => return Err(NotSent::Gone),
    }
    // SAFETY: a live descriptor, a valid signal and no siginfo.
    let r = unsafe {
        libc::syscall(
            libc::SYS_pidfd_send_signal,
            fd.as_raw_fd(),
            libc::SIGTERM,
            std::ptr::null::<libc::siginfo_t>(),
            0u32,
        )
    };
    if r == 0 {
        return Ok(());
    }
    Err(match errno() {
        libc::ENOSYS => NotSent::Unsupported,
        libc::ESRCH => NotSent::Gone,
        _ => NotSent::Failed,
    })
}

#[cfg(test)]
#[path = "../tests/unit/src/trim__tests.rs"]
mod tests;
