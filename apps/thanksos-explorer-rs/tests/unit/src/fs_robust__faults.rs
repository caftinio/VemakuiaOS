// Tests moved from src/fs_robust.rs (module `faults`). Compiled only in test builds.
use super::Op;
use std::sync::Mutex;

/// Fail (or run `before`) the next `times` calls of `op` on an entry called `name`.
pub struct Fault {
    pub op: Op,
    pub name: String,
    pub errno: Option<i32>,
    pub times: u32,
    pub before: Option<Box<dyn FnMut() + Send>>,
}

static FAULTS: Mutex<Vec<Fault>> = Mutex::new(Vec::new());

pub fn add(f: Fault) {
    FAULTS.lock().unwrap_or_else(|e| e.into_inner()).push(f);
}

pub fn clear(name: &str) {
    FAULTS.lock().unwrap_or_else(|e| e.into_inner()).retain(|f| f.name != name);
}

pub(super) fn hit(op: Op, name: &[u8]) -> Option<i32> {
    let mut before = None;
    let mut errno = None;
    {
        let mut all = FAULTS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(f) = all.iter_mut().find(|f| f.op == op && f.times > 0 && f.name.as_bytes() == name) {
            f.times -= 1;
            before = f.before.take();
            errno = f.errno;
        }
    }
    if let Some(mut b) = before {
        b();
    }
    errno
}
