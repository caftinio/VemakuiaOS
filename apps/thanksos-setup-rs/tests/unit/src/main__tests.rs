// Tests moved from src/main.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::os::unix::fs::PermissionsExt as _;

#[test]
fn load_plan_checked_enforces_0600_for_real_secret_plans_only() {
    let dir = std::env::temp_dir().join(format!("thanksos-setup-main-perm-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let plan_path = dir.join("secret-plan.json");
    let body = serde_json::to_string(&template()).unwrap();
    std::fs::write(&plan_path, &body).unwrap();
    std::fs::set_permissions(&plan_path, std::fs::Permissions::from_mode(0o644)).unwrap();

    let pr = probe::SystemProbe::default();
    // Dry-run / validate mode allows 0644 fixture files
    assert!(load_plan_checked(plan_path.to_str().unwrap(), &pr, false).is_ok());
    // Real install rejects 0644 file carrying plaintext password
    let err = load_plan_checked(plan_path.to_str().unwrap(), &pr, true).unwrap_err();
    assert!(err.contains("0644") && err.contains("chmod 0600"), "{err}");

    // Tightening to 0600 passes real install check
    std::fs::set_permissions(&plan_path, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(load_plan_checked(plan_path.to_str().unwrap(), &pr, true).is_ok());

    let _ = std::fs::remove_dir_all(&dir);
}
