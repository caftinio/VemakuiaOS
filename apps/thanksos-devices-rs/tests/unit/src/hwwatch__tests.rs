// Tests moved from src/hwwatch.rs (module `tests`). Compiled only in test builds.
use super::*;

fn mode(w: u32, h: u32, rate: f64) -> Mode {
    Mode { w, h, rate }
}

fn saved() -> SavedMode {
    SavedMode { output: "HDMI-0".into(), mode: mode(3840, 2160, 144.0) }
}

fn live(m: Option<Mode>) -> LiveOutput {
    LiveOutput {
        connected: true,
        mode: m,
        offered: vec![mode(3840, 2160, 60.0), mode(3840, 2160, 143.999), mode(1920, 1080, 60.0)],
    }
}

fn at(rate: f64) -> LiveOutput {
    live(Some(mode(3840, 2160, rate)))
}

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn reapplies(v: Verdict) -> bool {
    matches!(v, Verdict::Reapply(_))
}

/// A tracker that has seen the saved mode active.
fn good(now: Instant) -> DisplayTracker {
    let mut t = DisplayTracker::default();
    assert!(!reapplies(t.settle(now, &saved(), Some(&at(143.999)), false)));
    t
}

#[test]
fn test_mode_mismatch_detection() {
    let s = mode(3840, 2160, 144.0);
    assert!(s.same(&mode(3840, 2160, 143.97)));
    assert!(!s.same(&mode(3840, 2160, 120.0)));
    assert!(s.fell_to_60(&mode(3840, 2160, 59.94)));
    assert!(!s.fell_to_60(&mode(3840, 2160, 120.0)));
    assert!(!s.fell_to_60(&mode(1920, 1080, 60.0)));
    assert!(!mode(3840, 2160, 60.0).fell_to_60(&mode(3840, 2160, 60.0)));
}

#[test]
fn test_saved_file_parsing() {
    let p = |t: &str| parse_saved(serde_json::from_str::<Value>(t).unwrap().as_object().unwrap());
    assert_eq!(
        p(r#"{"backend":"nvidia","output":"HDMI-0","w":3840,"h":2160,"rate":144.0}"#),
        Some(saved())
    );
    assert!(p(r#"{"output":"HDMI-0","w":0,"h":2160,"rate":144}"#).is_none());
    assert!(p(r#"{"output":"","w":1,"h":1,"rate":60}"#).is_none());
    assert!(p("{}").is_none());
}

#[test]
fn test_reconnect_reapplies_only_when_the_mode_differs() {
    let now = Instant::now();
    let mut t = good(now);
    assert!(!reapplies(t.settle(now, &saved(), Some(&LiveOutput::default()), false)));
    assert!(!reapplies(t.settle(now, &saved(), Some(&at(144.0)), false)), "no needless blink");
    // A disconnect shorter than the quiet time is only seen as an event.
    t.note_disconnected();
    assert!(reapplies(t.settle(now, &saved(), Some(&live(None)), false)));
    assert!(!reapplies(t.settle(now, &saved(), Some(&at(144.0)), false)));
    t.note_disconnected();
    assert!(reapplies(t.settle(now, &saved(), Some(&at(120.0)), true)), "also with Settings open");
}

#[test]
fn test_reconnect_waits_for_the_full_mode_list() {
    let now = Instant::now();
    let mut t = good(now);
    t.note_disconnected();
    let mut l = at(60.0);
    l.offered.truncate(1);
    assert!(!reapplies(t.settle(now, &saved(), Some(&l), false)));
    assert!(reapplies(t.settle(now, &saved(), Some(&at(60.0)), false)));
}

#[test]
fn test_silent_drop_is_restored_but_choices_are_respected() {
    let now = Instant::now();
    assert!(reapplies(good(now).settle(now, &saved(), Some(&at(60.0)), false)));
    // Already at 60 Hz when the watcher started: nothing dropped.
    let mut t = DisplayTracker::default();
    assert!(!reapplies(t.settle(now, &saved(), Some(&at(60.0)), false)));
    // Chosen in a display tool: also left alone after the tool was closed.
    let mut t = good(now);
    assert!(!reapplies(t.settle(now, &saved(), Some(&at(60.0)), true)));
    assert!(!reapplies(t.settle(now, &saved(), Some(&at(60.0)), false)));
    assert!(!reapplies(good(now).settle(now, &saved(), Some(&at(120.0)), false)));
    // A game's own resolution stays; 60 Hz left behind by it is repaired.
    let mut t = good(now);
    let game = live(Some(mode(1920, 1080, 60.0)));
    assert!(!reapplies(t.settle(now, &saved(), Some(&game), false)));
    assert!(reapplies(t.settle(now, &saved(), Some(&at(60.0)), false)));
}

#[test]
fn test_a_link_that_cannot_hold_the_mode_does_not_blink_forever() {
    let now = Instant::now();
    let mut t = good(now);
    let mut n = 0;
    for i in 0..20 {
        t.note_disconnected(); // applying the mode itself drops the link each time
        n += usize::from(reapplies(t.settle(now + secs(i), &saved(), Some(&at(60.0)), false)));
    }
    assert_eq!(n, MAX_APPLIES);
    t.note_disconnected();
    assert!(reapplies(t.settle(now + secs(200), &saved(), Some(&at(60.0)), false)));
}

#[test]
fn test_debounce_restarts_with_every_event_and_fires_once() {
    let t0 = Instant::now();
    let ms = Duration::from_millis;
    let mut d = Debounce::default();
    assert!(!d.fire(t0));
    d.arm(t0, SETTLE);
    d.arm(t0 + ms(1000), SETTLE);
    assert!(!d.fire(t0 + ms(1300)));
    assert!(!d.fire(t0 + ms(2199)));
    assert!(d.fire(t0 + ms(2200)));
    assert!(!d.fire(t0 + ms(9000)));
}

const HDMI: &str = "alsa_output.pci-1.hdmi-stereo";
const USB: &str = "alsa_output.usb-1.analog-stereo";
const PCI: &str = "alsa_output.pci-2.analog-stereo";

fn sinks(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn test_default_output_returns_with_the_monitor() {
    let t = Instant::now();
    // The vanishing may be noticed before or after the display event.
    for (down, lost) in [(0, 2), (2, 0)] {
        let mut a = AudioTracker::default();
        assert_eq!(a.observe(t, HDMI, &sinks(&[HDMI, USB])), None);
        a.note_monitor_down(t + secs(down));
        assert_eq!(a.observe(t + secs(lost), USB, &sinks(&[USB])), None);
        let back = a.observe(t + secs(900), USB, &sinks(&[USB, HDMI]));
        assert_eq!(back.as_deref(), Some(HDMI));
        assert_eq!(a.observe(t + secs(901), HDMI, &sinks(&[USB, HDMI])), None);
    }
}

#[test]
fn test_sound_is_left_alone_when_there_is_nothing_to_restore() {
    let t = Instant::now();
    // The default never vanished.
    let mut a = AudioTracker::default();
    a.observe(t, USB, &sinks(&[HDMI, USB]));
    a.note_monitor_down(t);
    assert_eq!(a.observe(t, USB, &sinks(&[USB])), None);
    assert_eq!(a.observe(t, USB, &sinks(&[USB, HDMI])), None);
    // The sound server restored it itself.
    let mut a = AudioTracker::default();
    a.observe(t, HDMI, &sinks(&[HDMI, USB]));
    a.note_monitor_down(t);
    a.observe(t, USB, &sinks(&[USB]));
    assert_eq!(a.observe(t, HDMI, &sinks(&[USB, HDMI])), None);
    // Unplugged without any monitor involved.
    let mut a = AudioTracker::default();
    a.observe(t, USB, &sinks(&[HDMI, USB]));
    a.observe(t, HDMI, &sinks(&[HDMI]));
    assert_eq!(a.observe(t, HDMI, &sinks(&[HDMI, USB])), None);
}

#[test]
fn test_choice_made_while_the_monitor_was_off_wins() {
    let t = Instant::now();
    let mut a = AudioTracker::default();
    a.observe(t, HDMI, &sinks(&[HDMI, USB, PCI]));
    a.note_monitor_down(t);
    a.observe(t, PCI, &sinks(&[USB, PCI]));
    a.observe(t, USB, &sinks(&[USB, PCI]));
    assert_eq!(a.observe(t, USB, &sinks(&[USB, PCI, HDMI])), None);
    // A new output that grabs the default by itself is not a choice.
    let mut a = AudioTracker::default();
    a.observe(t, USB, &sinks(&[HDMI, USB, PCI]));
    a.note_monitor_down(t);
    a.observe(t, PCI, &sinks(&[PCI]));
    a.observe(t, HDMI, &sinks(&[PCI, HDMI]));
    assert_eq!(a.observe(t, HDMI, &sinks(&[PCI, HDMI, USB])).as_deref(), Some(USB));
}

#[test]
fn test_pactl_text() {
    assert_eq!(parse_sinks("58\ta.b\tPipeWire\ts16le\tIDLE\n61\tc\tx\n"), ["a.b", "c"]);
    assert!(audio_event_matters("Event 'change' on server #4294967295"));
    assert!(audio_event_matters("Event 'remove' on sink #61"));
    assert!(!audio_event_matters("Event 'change' on sink #61"));
    assert!(!audio_event_matters("Event 'new' on sink-input #70"));
}

#[derive(Default)]
struct StandIn(Vec<String>);

impl HwActions for StandIn {
    fn apply_display_mode(&mut self) -> Result<(), String> {
        self.0.push("display".into());
        Ok(())
    }
    fn set_default_sink(&mut self, name: &str) -> Result<(), String> {
        self.0.push(name.into());
        Ok(())
    }
}

#[test]
fn test_power_cycle_end_to_end_with_stand_ins() {
    let t = Instant::now();
    let mut r = Recovery::new(StandIn::default());
    r.display_settled(t, &saved(), Some(&at(144.0)));
    r.audio_settled(t, HDMI, &sinks(&[HDMI, USB]));
    r.output_gone(t, true);
    r.display_event(t, false);
    r.display_settled(t, &saved(), Some(&LiveOutput::default()));
    r.audio_settled(t, USB, &sinks(&[USB]));
    assert!(r.actions.0.is_empty());
    r.display_settled(t + secs(60), &saved(), Some(&at(60.0)));
    r.audio_settled(t + secs(61), USB, &sinks(&[HDMI, USB]));
    assert_eq!(r.actions.0, ["display", HDMI]);
    assert!(r.display_due.fire(t + secs(60) + VERIFY), "looks again afterwards");
    r.display_settled(t + secs(64), &saved(), Some(&at(144.0)));
    assert_eq!(r.actions.0.len(), 2);
}

#[test]
fn test_live_actions_are_refused_in_tests() {
    assert!(LiveActions.apply_display_mode().is_err());
    assert!(LiveActions.set_default_sink(HDMI).is_err());
}
