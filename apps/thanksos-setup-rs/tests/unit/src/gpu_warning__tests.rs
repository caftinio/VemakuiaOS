// Tests moved from src/gpu_warning.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::testutil::TempDir;
use std::fs;

struct Fake {
    _t: TempDir,
    src: Sources,
    dev: PathBuf,
}

/// A fake tree: one NVIDIA VGA device without driver, an NVIDIA or standard live folder.
fn fake(nvidia_iso: bool, cmdline: &str) -> Fake {
    let t = TempDir::new("gpuwarn");
    let sys = t.path().join("sys");
    let dev = sys.join("bus/pci/devices/0000:01:00.0");
    fs::create_dir_all(&dev).unwrap();
    fs::write(dev.join("vendor"), "0x10de\n").unwrap();
    fs::write(dev.join("class"), "0x030000\n").unwrap();
    fs::write(dev.join("device"), "0x1b80\n").unwrap();
    // the NVIDIA HDMI audio function and an Intel iGPU never count
    let audio = sys.join("bus/pci/devices/0000:01:00.1");
    fs::create_dir_all(&audio).unwrap();
    fs::write(audio.join("vendor"), "0x10de\n").unwrap();
    fs::write(audio.join("class"), "0x040300\n").unwrap();
    let igpu = sys.join("bus/pci/devices/0000:00:02.0");
    fs::create_dir_all(&igpu).unwrap();
    fs::write(igpu.join("vendor"), "0x8086\n").unwrap();
    fs::write(igpu.join("class"), "0x030000\n").unwrap();
    let live = t.path().join("live");
    fs::create_dir_all(&live).unwrap();
    if nvidia_iso {
        fs::write(live.join(NVIDIA_LIST), "nvidia-driver-595-open\n").unwrap();
    } else {
        fs::write(live.join(NVIDIA_LIST), "").unwrap();
    }
    let cmd = t.path().join("cmdline");
    fs::write(&cmd, cmdline).unwrap();
    Fake { src: Sources { sys, live, cmdline: cmd }, dev, _t: t }
}

const NORMAL: &str = "BOOT_IMAGE=/casper/vmlinuz boot=casper quiet splash ---\n";
const FREE: &str = "BOOT_IMAGE=/casper/vmlinuz boot=casper thanksos.freegpu quiet splash ---\n";

#[test]
fn standard_iso_never_warns() {
    let f = fake(false, NORMAL);
    assert!(unbound_nvidia(&f.src).is_empty());
    assert_eq!(check(&f.src), None);
    // whitespace-only or comment-only list must NOT count as NVIDIA ISO
    fs::write(f.src.live.join(NVIDIA_LIST), "   \n# comment only\n\t\n").unwrap();
    assert!(!is_nvidia_iso(&f.src.live));
    assert_eq!(check(&f.src), None);
    // no list at all: the same
    fs::remove_file(f.src.live.join(NVIDIA_LIST)).unwrap();
    assert_eq!(check(&f.src), None);
}

#[test]
fn freegpu_never_warns() {
    let f = fake(true, FREE);
    assert_eq!(check(&f.src), None);
    assert!(cmdline_has_freegpu("a thanksos.freegpu b"));
    assert!(!cmdline_has_freegpu("a thanksos.freegpu=0 b"));
    assert!(!cmdline_has_freegpu("xthanksos.freegpu"));
}

#[test]
fn unbound_gpu_on_nvidia_iso_warns() {
    let f = fake(true, NORMAL);
    assert_eq!(unbound_nvidia(&f.src), vec![NvidiaDevice { addr: "0000:01:00.0".into(), driver: None }]);
    let w = check(&f.src).expect("warning");
    assert_eq!(w.title, TITLE);
    assert!(w.title.contains("NVIDIA"));
    assert!(w.body.contains("0000:01:00.0 (no driver)"));
    for k in ["Secure Boot", "MOK", "GTX 10-series", "595-open", "Device Manager"] {
        assert!(w.body.contains(k), "{k}");
    }
}

#[test]
fn nouveau_bound_warns_and_nvidia_bound_does_not() {
    let f = fake(true, NORMAL);
    let drivers = f.src.sys.join("bus/pci/drivers");
    fs::create_dir_all(drivers.join("nouveau")).unwrap();
    fs::create_dir_all(drivers.join("nvidia")).unwrap();
    std::os::unix::fs::symlink(drivers.join("nouveau"), f.dev.join("driver")).unwrap();
    let w = check(&f.src).expect("warning");
    assert!(w.body.contains("0000:01:00.0 (nouveau)"), "{}", w.body);
    fs::remove_file(f.dev.join("driver")).unwrap();
    std::os::unix::fs::symlink("/sys/bus/pci/drivers/nvidia", f.dev.join("driver")).unwrap();
    assert_eq!(check(&f.src), None);
}

#[test]
fn classes_and_vendors() {
    assert!(is_nvidia_display("0x10de\n", "0x030000\n"));
    assert!(is_nvidia_display("0x10DE", "0x030200"));
    assert!(!is_nvidia_display("0x10de", "0x040300"));
    assert!(!is_nvidia_display("0x1002", "0x030000"));
    assert!(nvidia_devices(Path::new("/nonexistent-thanksos")).is_empty());
}

#[test]
fn several_devices_are_listed_in_order() {
    let w = warning_for(vec![
        NvidiaDevice { addr: "0000:01:00.0".into(), driver: None },
        NvidiaDevice { addr: "0000:02:00.0".into(), driver: Some("nouveau".into()) },
    ])
    .unwrap();
    assert!(w.body.contains("0000:01:00.0 (no driver), 0000:02:00.0 (nouveau)."));
    assert_eq!(warning_for(Vec::new()), None);
}
