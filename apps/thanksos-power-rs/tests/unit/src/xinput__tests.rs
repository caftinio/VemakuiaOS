// Tests moved from src/xinput.rs (module `tests`). Compiled only in test builds.
use super::*;

/// Live: an IDLETIME alarm on a private `Xvfb :250..:254` must come back from
/// `drain_events` as `PowerXEvent::Alarm` with the id `set_alarm` returned (this is what
/// drives idle display-off, sleep and the display-back-on wake). Xvfb is torn down on drop.
#[test]
fn idle_alarm_fires_live_xvfb() {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    struct Xvfb(std::process::Child);
    impl Drop for Xvfb {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let Some((xvfb, display)) = (250..=254).find_map(|d| {
        let sock = format!("/tmp/.X11-unix/X{d}");
        if std::path::Path::new(&format!("/tmp/.X{d}-lock")).exists()
            || std::path::Path::new(&sock).exists()
        {
            return None;
        }
        let ch = Command::new("Xvfb")
            .args([&format!(":{d}"), "-screen", "0", "640x480x24", "-noreset"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let g = Xvfb(ch);
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            if std::path::Path::new(&sock).exists() {
                return Some((g, format!(":{d}")));
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        None
    }) else {
        eprintln!("no Xvfb display free in :250..:254; skipping");
        return;
    };
    let mut x = PowerX11::connect_to(Some(&display)).expect("connect Xvfb");
    assert!(x.sync_alarm_event.is_some() && x.idle_counter.is_some(), "Xvfb has SYNC IDLETIME");
    let id = x.set_alarm(0.3, 0, true);
    assert_ne!(id, 0, "set_alarm created no alarm");
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut fired = false;
    while !fired && Instant::now() < deadline {
        let evs = x.drain_events().expect("X connection");
        fired = evs.iter().any(|e| matches!(e, PowerXEvent::Alarm { id: got } if *got == id));
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(x);
    drop(xvfb);
    assert!(fired, "IDLETIME alarm {id:#x} never reached drain_events");
}

#[test]
fn xsync_alarm_notify_reads_alarm_id_from_bytes_4_to_8() {
    let alarm_ev = 92u8;
    let expected_id = 0x0140_0007u32;
    let mut raw = [0u8; 32];
    raw[0] = alarm_ev;
    raw[1] = 1; // XSyncAlarmNotify
    raw[4..8].copy_from_slice(&expected_id.to_ne_bytes());
    // Put non-matching counter_value_hi in bytes 8..12 to prove we do not read 8..12.
    raw[8..12].copy_from_slice(&0xDEAD_BEEFu32.to_ne_bytes());
    assert_eq!(parse_xsync_alarm_notify(&raw, alarm_ev), Some(expected_id));

    // SendEvent bit (0x80) should still match
    raw[0] = alarm_ev | 0x80;
    assert_eq!(parse_xsync_alarm_notify(&raw, alarm_ev), Some(expected_id));

    // Wrong event code or truncated event rejected
    raw[0] = alarm_ev + 1;
    assert_eq!(parse_xsync_alarm_notify(&raw, alarm_ev), None);
    assert_eq!(parse_xsync_alarm_notify(&[alarm_ev, 1, 0, 0, 1, 2, 3], alarm_ev), None);
}
