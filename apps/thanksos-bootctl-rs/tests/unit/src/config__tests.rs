// Tests moved from src/config.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn mode_rule() {
    let mib = 1024 * 1024;
    assert_eq!(choose_mode(false, Some(512 * mib), false), Mode::Bios);
    assert_eq!(choose_mode(true, Some(480 * mib), false), Mode::SdBoot);
    assert_eq!(choose_mode(true, Some(256 * mib), false), Mode::SdBoot);
    assert_eq!(choose_mode(true, Some(255 * mib), false), Mode::GrubLean, "small ESP");
    assert_eq!(choose_mode(true, Some(70 * mib), false), Mode::GrubLean, "100 MiB Windows ESP");
    assert_eq!(choose_mode(true, Some(900 * mib), true), Mode::GrubLean, "another OS");
    assert_eq!(choose_mode(true, None, false), Mode::GrubLean, "unknown free space");
}

#[test]
fn config_round_trip_and_validation() {
    let c = BootConfig {
        mode: Mode::SdBoot,
        secure_boot_kernel: SbKernel::ThanksOS,
        splash_mode: (3840, 2160),
        luks: true,
        timeout: 3,
        esp_uuid: Some("1A2B-3C4D".into()),
        ..Default::default()
    };
    assert_eq!(BootConfig::parse(&c.render()).unwrap(), c);
    assert!(BootConfig::parse("mode = \"uefi\"").is_err());
    assert!(BootConfig::parse("esp = \"../x\"").is_err());
    assert!(BootConfig::parse("timeout = 9999").is_err());
    assert!(BootConfig::parse("default_entry = \"a;b\"").is_err());
    assert!(valid_default_entry("thanksos-*") && valid_default_entry("gnulinux-advanced-0f>gnulinux-7.3.8-advanced-0f"));
    for bad in ["", "a b", "x\"\ndefault_entry = \"y", "$(reboot)", "a`b`", "a\nb"] {
        assert!(!valid_default_entry(bad), "{bad:?}");
    }
    assert!(BootConfig::parse("garbage").is_err());
    assert_eq!(BootConfig::parse("future_key = 1\n# c\n").unwrap(), BootConfig::default());
}

#[test]
fn words_and_fragments() {
    assert!(safe_word("rootflags=subvol=@"));
    assert!(safe_word("video=HDMI-A-1:3840x2160@144"));
    assert!(!safe_word("a;reboot"));
    assert!(!safe_word("x=\"y z\""));
    assert!(!safe_word("$x"));
    assert!(valid_fragment("50-thanksos"));
    assert!(valid_fragment("70-gpu"));
    assert!(!valid_fragment("thanksos"));
    assert!(!valid_fragment("5-x"));
    assert!(!valid_fragment("50-../x"));
    let mut w = vec!["quiet".to_string(), "loglevel=3".to_string()];
    push_word(&mut w, "loglevel=4".into());
    push_word(&mut w, "quiet".into());
    push_word(&mut w, "video=DP-1:1920x1080@60".into());
    push_word(&mut w, "video=HDMI-A-1:3840x2160@144".into());
    assert_eq!(w, ["loglevel=4", "quiet", "video=DP-1:1920x1080@60", "video=HDMI-A-1:3840x2160@144"]);
    let all: Vec<String> = ["root=UUID=x", "rootflags=subvol=@", "ro", "quiet", "thanksos.boot=lean"].iter().map(|s| s.to_string()).collect();
    assert_eq!(grub_words(&all), ["quiet"]);
    assert_eq!(sb_words(&all), ["root=UUID=x", "rootflags=subvol=@", "ro", "quiet"]);
    assert!(render_grub_cmdline_cfg(&all).contains("GRUB_CMDLINE_LINUX_DEFAULT=\"$GRUB_CMDLINE_LINUX_DEFAULT quiet\""));
}
