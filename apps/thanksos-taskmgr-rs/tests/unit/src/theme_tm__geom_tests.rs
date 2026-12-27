// Tests moved from src/theme_tm.rs (module `geom_tests`). Compiled only in test builds.
use super::*;

#[test]
fn saved_geometry_follows_a_scale_change() {
    let mut cfg = TaskMgrConfig::default();
    cfg.set_normal_geom(300, 120, 1200, 800, 1.0);
    assert_eq!(cfg.saved_normal_geom(1.0), Some((300, 120, 1200, 800)));
    // Reopened at 200 % and 150 %: same logical size and spot, not the old physical one.
    assert_eq!(cfg.saved_normal_geom(2.0), Some((600, 240, 2400, 1600)));
    assert_eq!(cfg.saved_normal_geom(1.5), Some((450, 180, 1800, 1200)));
    // Saved at 200 %, back at 125 %.
    cfg.set_normal_geom(100, 60, 2000, 1400, 2.0);
    assert_eq!(cfg.saved_normal_geom(1.25), Some((63, 38, 1250, 875)));
    // Old files without a scale: taken as they are.
    cfg.win_scale = None;
    assert_eq!(cfg.saved_normal_geom(2.0), Some((100, 60, 2000, 1400)));
}

#[test]
fn the_scale_is_stored_with_the_geometry() {
    let dir = std::env::temp_dir().join(format!("thanksos-tm-geom-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let json = dir.join("taskmgr.json");
    fs::write(&json, r#"{"winX": 10, "winY": 20, "winW": 1440, "winH": 960, "winScale": 1.5}"#).unwrap();
    let cfg = TaskMgrConfig::load_from_paths(&dir.join("none.ini"), &json);
    assert_eq!(cfg.win_scale, Some(1.5));
    assert_eq!(cfg.saved_normal_geom(1.0), Some((7, 13, 960, 640)));
    fs::write(&json, r#"{"winX": 10, "winY": 20, "winW": 1440, "winH": 960, "winScale": 99}"#).unwrap();
    assert_eq!(TaskMgrConfig::load_from_paths(&dir.join("none.ini"), &json).win_scale, None, "nonsense ignored");
    let _ = fs::remove_dir_all(&dir);
}
