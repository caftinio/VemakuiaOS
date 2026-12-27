// Tests moved from src/a11y_page.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_a11y_path(tag: &str) -> (PathBuf, PathBuf) {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = env::temp_dir().join(format!(
        "thanksos-settings-a11y-test-{tag}-{}-{seq}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    let shell_dir = dir.join("thanksos/shell");
    fs::create_dir_all(&shell_dir).unwrap();
    let file = shell_dir.join("a11y.json");
    (dir, file)
}

#[ignore = "locale pack cut"]
#[test]
fn a11y_json_roundtrip_in_temp_dir_and_sandbox_blocks_real_home() {
    let non_tmp = Path::new("/nonexistent-home-guard/.config/thanksos/shell/a11y.json");
    assert!(is_live_write_blocked(non_tmp));
    assert!(is_live_read_blocked(non_tmp));
    assert_eq!(load_config_from(non_tmp), A11yConfig::default());
    let dry = save_config_to(non_tmp, &A11yConfig::default()).unwrap();
    assert!(matches!(dry, A11ySaveOutcome::DryRun(_)));

    let (dir, path) = temp_a11y_path("roundtrip");
    assert!(!is_live_write_blocked(&path));

    let cfg = A11yConfig {
        screen_reader: true,
        atspi_bridge: true,
        high_contrast: true,
        always_show_focus_ring: true,
        reduce_motion: true,
        speech_rate: 45,
        speech_locale: Some("uk".into()),
        color_vision_mode: ColorVisionMode::Deuteranopia,
        color_vision_strength: 65,
    };
    let saved = save_config_to(&path, &cfg).expect("save temp a11y.json");
    assert_eq!(saved, A11ySaveOutcome::Saved(path.clone()));

    let reloaded = load_config_from(&path);
    assert_eq!(reloaded, cfg);

    let clamped = A11yConfig {
        speech_rate: 999,
        color_vision_strength: 220,
        color_vision_mode: ColorVisionMode::Tritanopia,
        ..Default::default()
    };
    save_config_to(&path, &clamped).expect("save clamped a11y.json");
    let reloaded_clamped = load_config_from(&path);
    assert_eq!(reloaded_clamped.speech_rate, 100);
    assert_eq!(reloaded_clamped.color_vision_strength, 100);
    assert_eq!(reloaded_clamped.color_vision_mode, ColorVisionMode::Tritanopia);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn color_vision_preview_swatches_and_status_pills_update_per_mode_and_strength() {
    let mut cfg = A11yConfig::default();
    let off_swatches = preview_swatches(&cfg);
    assert_eq!(off_swatches.len(), 6);
    for (_, orig, corr) in off_swatches {
        assert_eq!(orig, corr, "Off mode keeps original swatches intact");
    }
    assert_eq!(
        preview_status_pills(&cfg, true),
        semantic_status_colors(ColorVisionMode::Off, true)
    );

    cfg.color_vision_mode = ColorVisionMode::Deuteranopia;
    cfg.color_vision_strength = 65;
    let deut = preview_swatches(&cfg);
    assert_ne!(deut[0].1, deut[0].2, "Deuteranopia daltonizes Red swatch");
    assert_ne!(deut[3].1, deut[3].2, "Deuteranopia daltonizes Green swatch");
    assert_eq!(
        preview_status_pills(&cfg, true),
        semantic_status_colors(ColorVisionMode::Deuteranopia, true)
    );

    cfg.color_vision_mode = ColorVisionMode::Grayscale;
    cfg.color_vision_strength = 100;
    let gray = preview_swatches(&cfg);
    for (_, _, corr) in gray {
        assert_eq!(corr.0, corr.1);
        assert_eq!(corr.1, corr.2);
    }
    let (ok, warn, err) = preview_status_pills(&cfg, false);
    assert_ne!(ok, warn);
    assert_ne!(warn, err);

    // Strength 0% acts as identity for both swatches and pills.
    cfg.color_vision_strength = 0;
    for (_, orig, corr) in preview_swatches(&cfg) {
        assert_eq!(orig, corr);
    }
    assert_eq!(
        preview_status_pills(&cfg, true),
        semantic_status_colors(ColorVisionMode::Off, true)
    );
}

#[test]
fn orca_installs_through_the_package_helper_only() {
    use std::cell::RefCell;
    struct Fake {
        answers: RefCell<Vec<Result<(), PkgError>>>,
        seen: RefCell<Vec<(Vec<String>, String)>>,
    }
    impl PkgOps for Fake {
        fn install(&self, packages: &[&str], note: &str, p: &mut dyn FnMut(&str, f64)) -> Result<(), PkgError> {
            self.seen.borrow_mut().push((packages.iter().map(|s| s.to_string()).collect(), note.to_string()));
            p("download", 25.0);
            p("install", 90.0);
            self.answers.borrow_mut().remove(0)
        }
        fn refresh(&self, _: &mut dyn FnMut(&str, f64)) -> Result<(), PkgError> {
            Ok(())
        }
    }
    let fake = Fake { answers: RefCell::new(vec![Ok(())]), seen: RefCell::default() };
    let mut texts = Vec::new();
    let res = install_orca_with(&fake, &mut |st| texts.push(orca_stage_text(st)));
    assert_eq!(res, Ok(()));
    let (pkgs, note) = fake.seen.borrow()[0].clone();
    assert_eq!(pkgs, ORCA_APT_PACKAGES.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert_eq!(note, ORCA_INSTALL_NOTE);
    assert_eq!(
        texts,
        [
            "Waiting for the administrator password to install Orca…",
            "Downloading the Orca screen reader: 25%",
            "Installing the Orca screen reader: 90%",
        ]
    );
    assert_eq!(orca_result_text(&res), Some((true, "Orca screen reader installed.".into())));

    // A closed password dialog stays silent; real failures say why.
    let dismissed = crate::pkg_install::error_from_reply("io.github.thanksos.Install1.Error.Dismissed", "x");
    assert_eq!(orca_result_text(&Err(dismissed)), None);
    let failed = PkgError { kind: "Failed".into(), message: "The package manager stopped with exit code 100.".into(), tail: vec!["E: broken".into()] };
    let (ok, msg) = orca_result_text(&Err(failed)).unwrap();
    assert!(!ok && msg.starts_with("Could not install the Orca screen reader:") && msg.contains("E: broken"), "{msg}");

    // Tests, sandbox and automation sessions only dry-run, and never mention pkexec or sudo.
    let dry = orca_install_gate().expect("dry run in tests");
    assert!(dry.starts_with("Dry-run:"));
    assert!(dry.contains("orca") && dry.contains("at-spi2-core"));
    assert!(!dry.contains("pkexec") && !dry.contains("sudo"));
}
