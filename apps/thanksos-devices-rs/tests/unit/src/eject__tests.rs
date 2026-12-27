// Tests moved from src/eject.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::removable::DrivePartition;

fn part(n: u8, mounts: &[&str]) -> DrivePartition {
    DrivePartition {
        dev_name: format!("sde{n}"),
        dev_path: format!("/dev/sde{n}"),
        mounted_dev: format!("/dev/sde{n}"),
        mount_points: mounts.iter().map(|s| (*s).into()).collect(),
        label: String::new(),
        unlocked: false,
    }
}

fn stick() -> RemovableDrive {
    RemovableDrive {
        dev_name: "sde".into(),
        dev_path: "/dev/sde".into(),
        name: "Stick Co Ultra".into(),
        size_bytes: 32_000_000_000,
        partitions: vec![part(1, &["/media/a"]), part(2, &[]), part(3, &["/media/c"])],
    }
}

fn lines(d: &RemovableDrive) -> Vec<String> {
    steps(d)
        .iter()
        .map(|s| s.argv.join(" ").replace("--no-user-interaction ", ""))
        .collect()
}

#[test]
fn test_steps_flush_unmount_only_mounted_then_power_off() {
    assert_eq!(
        lines(&stick()),
        [
            "sync",
            "udisksctl unmount -b /dev/sde1",
            "udisksctl unmount -b /dev/sde3",
            "udisksctl power-off -b /dev/sde",
        ]
    );
}

#[test]
fn test_unlocked_volume_is_unmounted_by_mapper_and_locked() {
    let mut d = stick();
    d.partitions.truncate(1);
    d.partitions[0].unlocked = true;
    d.partitions[0].mounted_dev = "/dev/mapper/luks-1".into();
    assert_eq!(
        lines(&d)[1..],
        [
            "udisksctl unmount -b /dev/mapper/luks-1",
            "udisksctl lock -b /dev/sde1",
            "udisksctl power-off -b /dev/sde",
        ]
    );
}

#[test]
fn test_success_text() {
    let mut n = 0;
    let r = eject_with(&stick(), &mut |_| { n += 1; Ok(()) }, &|_| vec![]);
    assert_eq!(
        r.unwrap(),
        "Safe to remove Stick Co Ultra — you can unplug the device now"
    );
    assert_eq!(n, 4);
}

#[test]
fn test_busy_drive_is_named_and_never_powered_off() {
    let mut ran: Vec<String> = Vec::new();
    let mut run = |a: &[String]| {
        ran.push(a.join(" "));
        if a.contains(&"/dev/sde3".to_string()) {
            Err("Error unmounting: target is busy".into())
        } else {
            Ok(())
        }
    };
    let e = eject_with(&stick(), &mut run, &|m| {
        assert_eq!(m, "/media/c");
        vec!["mpv".into()]
    })
    .unwrap_err();
    assert_eq!(e, "Stick Co Ultra is in use by mpv. Close it and try again.");
    assert!(!ran.iter().any(|l| l.contains("power-off")));

    let mut busy = |a: &[String]| if a.len() > 1 { Err("target is busy".into()) } else { Ok(()) };
    let e = eject_with(&stick(), &mut busy, &|_| vec![]).unwrap_err();
    assert!(e.contains("is in use"), "{e}");
}

#[test]
fn test_only_scanned_drives_can_be_ejected_and_tests_are_refused() {
    let all = [stick()];
    assert!(find(&all, "/dev/sde").is_some());
    assert!(find(&all, "/dev/sde2").is_some());
    assert!(find(&all, "/dev/nvme0n1").is_none());
    assert!(find(&all, "/dev/sd").is_none());
    assert!(refusal().is_some());
}
