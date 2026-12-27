// Tests moved from src/removable.rs (module `fixture`). Compiled only in test builds.
use super::*;
use std::os::unix::fs::symlink;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A fake machine laid out like real sysfs: `/sys/block/X` links into `/sys/devices/...`.
pub struct Machine(pub PathBuf);

impl Machine {
    pub fn new() -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let root = env::temp_dir().join(format!(
            "thanksos-removable-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&root);
        for d in ["sys/block", "proc", "dev/disk/by-label"] {
            fs::create_dir_all(root.join(d)).unwrap();
        }
        fs::write(root.join("proc/swaps"), "Filename Type Size Used Priority\n").unwrap();
        fs::write(root.join("proc/mounts"), "").unwrap();
        Self(root)
    }

    /// `bus` is the part of the device path that tells the transport.
    pub fn disk(&self, bus: &str, name: &str, removable: bool, sectors: u64, parts: &[&str]) {
        let real = self.0.join("sys/devices").join(bus).join("block").join(name);
        fs::create_dir_all(real.join("device")).unwrap();
        fs::write(real.join("removable"), if removable { "1\n" } else { "0\n" }).unwrap();
        fs::write(real.join("size"), format!("{sectors}\n")).unwrap();
        fs::write(real.join("device/vendor"), "Stick Co \n").unwrap();
        fs::write(real.join("device/model"), "Ultra           \n").unwrap();
        for p in parts {
            fs::create_dir_all(real.join(p).join("holders")).unwrap();
            fs::write(real.join(p).join("partition"), "1\n").unwrap();
        }
        symlink(&real, self.0.join("sys/block").join(name)).unwrap();
    }

    pub fn mounts(&self, text: &str) {
        fs::write(self.0.join("proc/mounts"), text).unwrap();
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
