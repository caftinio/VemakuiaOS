// Tests moved from src/netmap.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_smb_unc_and_uri_normalization() {
    let t1 = parse_target(r"\\nas01\Media").expect("UNC share");
    assert_eq!(
        t1,
        MapTarget::Smb {
            server: "nas01".into(),
            share: "Media".into(),
            rest: vec![],
        }
    );
    assert_eq!(t1.display(), r"\\nas01\Media");
    assert_eq!(t1.key(), "//nas01/Media");
    assert_eq!(t1.uri().as_deref(), Some("smb://nas01/Media/"));

    let t2 = parse_target(r"\\192.0.2.50\PublicShare\Backups\2026").expect("UNC subfolder");
    assert_eq!(t2.display(), r"\\192.0.2.50\PublicShare\Backups\2026");
    assert_eq!(t2.key(), "//192.0.2.50/PublicShare/Backups/2026");
    assert_eq!(t2.uri().as_deref(), Some("smb://192.0.2.50/PublicShare/"));
    assert_eq!(
        t2.full_uri().as_deref(),
        Some("smb://192.0.2.50/PublicShare/Backups/2026")
    );

    let t3 = parse_target("smb://alice@nas01:445/Shared%20Docs/Reports").expect("smb URI");
    assert_eq!(t3.display(), r"\\nas01\Shared Docs\Reports");
    assert_eq!(t3.key(), "//nas01/Shared Docs/Reports");
    assert_eq!(t3.uri().as_deref(), Some("smb://nas01/Shared%20Docs/"));

    // Invalid targets rejected cleanly
    assert!(parse_target("").is_none());
    assert!(parse_target(r"\\onlyserver").is_none());
    assert!(parse_target("smb://onlyserver/").is_none());
    assert!(parse_target("http://example.com/share").is_none());
    assert!(parse_target("/nonexistent_dir_thanksos_test_99999").is_none());
}

#[test]
fn test_free_drive_letters_z_down_to_a_skips_used_and_c() {
    let mut used = HashSet::new();
    used.insert("Z".into());
    used.insert("Y".into());
    used.insert("D".into());
    let free = free_letters_descending(&used);
    assert_eq!(free.first().map(String::as_str), Some("X"));
    assert_eq!(free.last().map(String::as_str), Some("A"));
    assert!(!free.contains(&"C".to_string()));
    assert!(!free.contains(&"Z".to_string()));
    assert!(!free.contains(&"Y".to_string()));
    assert!(!free.contains(&"D".to_string()));
    assert!(free.contains(&"W".to_string()));
    assert!(free.contains(&"B".to_string()));
    assert_eq!(free.len(), 26 - 4); // C, D, Y, Z excluded
}

#[test]
fn test_local_subst_map_persistence_roundtrip_and_disconnect() {
    let tmp = PathBuf::from(format!(
        "/tmp/thanksos-rust-lab-netmap-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    let folder_a = tmp.join("Projects");
    let folder_b = tmp.join("Archive Data");
    fs::create_dir_all(&folder_a).unwrap();
    fs::create_dir_all(&folder_b).unwrap();
    let cfg_file = tmp.join("config.json");

    // Pre-seed unrelated config key to confirm merge_write preserves it
    fs::write(&cfg_file, r#"{"show_hidden": true, "letters": {"/": "C"}}"#).unwrap();

    let mut mapped = Vec::new();
    let mut letters = HashMap::new();
    letters.insert("/".into(), "C".into());
    let mut history = Vec::new();

    // Auto-assign first local folder -> gets Z:
    let (k1, l1) = add_mapping(
        &mut mapped,
        &mut letters,
        None,
        &folder_a.to_string_lossy(),
        true,
    )
    .expect("map folder_a");
    assert_eq!(l1, "Z");
    assert_eq!(k1, format!("map:{}", folder_a.display()));
    push_history(&mut history, &folder_a.to_string_lossy());

    // Auto-assign second local folder -> skips Z:, gets Y:
    let (k2, l2) = add_mapping(
        &mut mapped,
        &mut letters,
        None,
        &folder_b.to_string_lossy(),
        false,
    )
    .expect("map folder_b");
    assert_eq!(l2, "Y");
    assert_eq!(k2, format!("map:{}", folder_b.display()));
    push_history(&mut history, &folder_b.to_string_lossy());

    // Persist and reload from config.json
    save_mapped_config(&cfg_file, &mapped, &letters, &history).expect("save");
    let raw_map = config::read(&cfg_file);
    assert_eq!(raw_map.get("show_hidden").and_then(Value::as_bool), Some(true));

    let (loaded_mapped, loaded_letters, loaded_hist) = load_mapped_config(&cfg_file);
    assert_eq!(loaded_mapped.len(), 2);
    assert_eq!(loaded_mapped[0].target, folder_a.to_string_lossy());
    assert!(loaded_mapped[0].reconnect);
    assert_eq!(loaded_mapped[1].target, folder_b.to_string_lossy());
    assert!(!loaded_mapped[1].reconnect);
    assert_eq!(loaded_letters.get(&k1).map(String::as_str), Some("Z"));
    assert_eq!(loaded_letters.get(&k2).map(String::as_str), Some("Y"));
    assert_eq!(loaded_hist[0], folder_b.to_string_lossy());

    // Verify mapped drives appear in Network locations with mapped_target set
    let mut net_drives = Vec::new();
    append_mapped_drives(&loaded_mapped, &HashMap::new(), &[], &mut net_drives);
    assert_eq!(net_drives.len(), 2);
    assert!(net_drives.iter().all(|d| d.network && d.mounted && d.mapped_target.is_some()));
    assert_eq!(net_drives[0].label, "Projects");
    assert_eq!(net_drives[0].icon_name(), "drive_net");

    // Disconnect first mapping -> letter Z freed, second remains
    let mut m2 = loaded_mapped;
    let mut l2_map = loaded_letters;
    let removed = remove_mapping(&mut m2, &mut l2_map, &k1);
    assert!(removed.is_some());
    assert_eq!(m2.len(), 1);
    assert!(!l2_map.contains_key(&k1));
    assert_eq!(l2_map.get(&k2).map(String::as_str), Some("Y"));

    save_mapped_config(&cfg_file, &m2, &l2_map, &loaded_hist).expect("save after disconnect");
    let (reloaded_m, reloaded_l, _) = load_mapped_config(&cfg_file);
    assert_eq!(reloaded_m.len(), 1);
    assert!(!reloaded_l.contains_key(&k1));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_wants_credentials_detection() {
    assert!(wants_credentials("Authentication Required\nUser [alice]: "));
    assert!(wants_credentials("gio: smb://nas/priv/: Permission denied"));
    assert!(wants_credentials("NT_STATUS_LOGON_FAILURE"));
    assert!(!wants_credentials("gio: smb://nas/share/: Location is already mounted"));
    assert!(!wants_credentials("Connection timed out"));
}

#[test]
fn test_gvfs_fuse_lookup_and_sandbox_gate() {
    let tmp = PathBuf::from(format!(
        "/tmp/thanksos-rust-lab-gvfs-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    let share_dir = tmp.join("smb-share:server=nas01,share=media,user=alice");
    let sub_dir = share_dir.join("Movies");
    fs::create_dir_all(&sub_dir).unwrap();

    let prev_gvfs = env::var_os("THANKSOS_EXPLORER_GVFS_DIR");
    let prev_auto = env::var_os("THANKSOS_AUTOMATION");
    unsafe {
        env::set_var("THANKSOS_EXPLORER_GVFS_DIR", &tmp);
        env::set_var("THANKSOS_AUTOMATION", "1");
    }

    let t_mounted = parse_target(r"\\NAS01\Media\Movies").expect("parse mounted");
    assert_eq!(fuse_path(&t_mounted), Some(share_dir.clone()));
    assert_eq!(mount_target(&t_mounted, None), Ok(sub_dir.clone()));

    // Unmounted SMB share MUST NOT run live gio mount in test/automation mode
    let t_unmounted = parse_target(r"\\offline-host\Secret").expect("parse unmounted");
    assert_eq!(fuse_path(&t_unmounted), None);
    assert!(matches!(
        mount_target(&t_unmounted, None),
        Err(MapError::Failed(_))
    ));
    assert!(unmount_target(&t_unmounted).is_ok());

    unsafe {
        match prev_gvfs {
            Some(v) => env::set_var("THANKSOS_EXPLORER_GVFS_DIR", v),
            None => env::remove_var("THANKSOS_EXPLORER_GVFS_DIR"),
        }
        match prev_auto {
            Some(v) => env::set_var("THANKSOS_AUTOMATION", v),
            None => env::remove_var("THANKSOS_AUTOMATION"),
        }
    }
    let _ = fs::remove_dir_all(&tmp);
}
