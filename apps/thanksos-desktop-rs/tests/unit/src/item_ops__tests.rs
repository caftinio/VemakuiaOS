// Tests moved from src/item_ops.rs (module `tests`). Compiled only in test builds.
use super::*;

fn rename_fixture(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("thanksos-desk-rename-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("readme.txt"), "a").unwrap();
    fs::write(d.join("big.bin"), "b").unwrap();
    d
}

#[test]
fn plan_rename_refuses_existing_name_and_suggests_free_one() {
    let d = rename_fixture("conflict");
    assert_eq!(
        plan_rename(&d, "readme.txt", "big.bin"),
        RenamePlan::Conflict {
            name: "big.bin".into(),
            suggested: "big (2).bin".into()
        }
    );
    fs::write(d.join("big (2).bin"), "c").unwrap();
    assert_eq!(
        plan_rename(&d, "readme.txt", " big.bin "),
        RenamePlan::Conflict {
            name: "big.bin".into(),
            suggested: "big (3).bin".into()
        }
    );
    // A dangling symlink still occupies the name (rename(2) would replace it).
    std::os::unix::fs::symlink(d.join("gone"), d.join("link")).unwrap();
    assert!(matches!(plan_rename(&d, "readme.txt", "link"), RenamePlan::Conflict { .. }));
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn plan_rename_plain_unchanged_and_invalid_cases() {
    let d = rename_fixture("plain");
    assert_eq!(plan_rename(&d, "readme.txt", "Звіт.txt"), RenamePlan::Rename(d.join("Звіт.txt")));
    assert_eq!(plan_rename(&d, "readme.txt", "readme.txt"), RenamePlan::Unchanged);
    assert_eq!(plan_rename(&d, "readme.txt", "   "), RenamePlan::Unchanged);
    for bad in ["..", ".", "a/b"] {
        assert!(matches!(plan_rename(&d, "readme.txt", bad), RenamePlan::Invalid(_)), "{bad}");
    }
    assert!(matches!(plan_rename(&d, "readme.txt", &"x".repeat(300)), RenamePlan::Invalid(_)));
    // Hard link = same inode: treated like a case-only rename on a case-insensitive drive.
    fs::hard_link(d.join("readme.txt"), d.join("README.TXT")).unwrap();
    assert_eq!(plan_rename(&d, "readme.txt", "README.TXT"), RenamePlan::Rename(d.join("README.TXT")));
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn test_classify_file_open_and_appimage_plan() {
    assert_eq!(
        classify_file_open(Path::new("/tmp/Krita.AppImage")),
        FileOpenKind::AppImage
    );
    assert_eq!(
        classify_file_open(Path::new("/tmp/app.APPIMAGE")),
        FileOpenKind::AppImage
    );
    assert_eq!(
        classify_file_open(Path::new("/tmp/DiscordSetup.exe")),
        FileOpenKind::ExecutableInstaller
    );
    assert_eq!(
        classify_file_open(Path::new("/tmp/Installer.MSI")),
        FileOpenKind::ExecutableInstaller
    );
    assert_eq!(
        classify_file_open(Path::new("/tmp/photo.png")),
        FileOpenKind::Normal
    );

    let app = Path::new("/tmp/Tool.AppImage");
    // Untrusted dir (/tmp): even +x AppImage must ask confirmation, never RunDirectly.
    assert_eq!(
        plan_appimage_open(app, true),
        AppImageOpenPlan::PromptRunOnce(app.to_path_buf())
    );
    // Trusted user dir (~/Applications): +x runs directly.
    let trusted_app = paths::home_dir().join("Applications/Tool.AppImage");
    assert_eq!(
        plan_appimage_open(&trusted_app, true),
        AppImageOpenPlan::RunDirectly(trusted_app)
    );
    assert_eq!(
        plan_appimage_open(app, false),
        AppImageOpenPlan::PromptRunOnce(app.to_path_buf())
    );
}

#[test]
fn test_smart_extract_destination_and_real_archives() {
    let tmp = std::env::temp_dir().join(format!(
        "thanksos-desktop-smart-extract-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // Single-folder archive -> extract directly into target_dir (no foo/foo/)
    assert_eq!(
        smart_extract_destination(
            &tmp.join("project.tar.gz"),
            &tmp,
            &[
                "./".into(),
                "./project/".into(),
                "./project/a.txt".into(),
            ]
        ),
        tmp
    );

    // Multi-file tarbomb -> auto subfolder with compound-suffix stripping + dedup
    let bomb = vec!["a.txt".to_string(), "b.txt".to_string()];
    assert_eq!(
        smart_extract_destination(&tmp.join("pkg-2.0.tar.xz"), &tmp, &bomb),
        tmp.join("pkg-2.0")
    );
    fs::create_dir_all(tmp.join("pkg-2.0")).unwrap();
    assert_eq!(
        smart_extract_destination(&tmp.join("pkg-2.0.tar.xz"), &tmp, &bomb),
        tmp.join("pkg-2.0 (2)")
    );

    // End-to-end real tar.gz check via smart_extract_here_dest
    let src = tmp.join("tar_src");
    fs::create_dir_all(src.join("single_dir")).unwrap();
    fs::write(src.join("single_dir/info.txt"), b"ok").unwrap();
    let single_tar = tmp.join("single_dir.tar.gz");
    let st1 = Command::new("tar")
        .args(["-czf"])
        .arg(&single_tar)
        .args(["-C"])
        .arg(&src)
        .arg("single_dir")
        .status()
        .expect("tar");
    assert!(st1.success());
    assert_eq!(smart_extract_here_dest(&single_tar, &tmp), tmp);

    fs::write(src.join("f1.txt"), b"1").unwrap();
    fs::write(src.join("f2.txt"), b"2").unwrap();
    let bomb_tar = tmp.join("tarbomb.tar.gz");
    let st2 = Command::new("tar")
        .args(["-czf"])
        .arg(&bomb_tar)
        .args(["-C"])
        .arg(&src)
        .args(["f1.txt", "f2.txt"])
        .status()
        .expect("tar");
    assert!(st2.success());
    assert_eq!(smart_extract_here_dest(&bomb_tar, &tmp), tmp.join("tarbomb"));
    fs::create_dir_all(tmp.join("tarbomb")).unwrap();
    assert_eq!(
        smart_extract_here_dest(&bomb_tar, &tmp),
        tmp.join("tarbomb (2)")
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn compress_blocks_option_injection_and_extract_never_clobbers_existing() {
    let tmp = std::env::temp_dir().join(format!(
        "thanksos-desktop-archive-sec-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let src_dir = tmp.join("src");
    fs::create_dir_all(&src_dir).unwrap();
    let dash_file = src_dir.join("-sdel");
    let ckpt_file = src_dir.join("--checkpoint-action=exec=sh");
    fs::write(&dash_file, b"keep-sdel").unwrap();
    fs::write(&ckpt_file, b"keep-ckpt").unwrap();

    let tar_out = tmp.join("pack.tar.gz");
    run_compress_sync("tar.gz", &[dash_file.clone(), ckpt_file.clone()], &tar_out).unwrap();
    assert!(tar_out.is_file());
    assert!(dash_file.is_file() && ckpt_file.is_file());

    let zip_out = tmp.join("pack.zip");
    run_compress_sync("zip", &[dash_file.clone(), ckpt_file.clone()], &zip_out).unwrap();
    assert!(zip_out.is_file());
    assert!(dash_file.is_file());

    let dest = tmp.join("dest");
    fs::create_dir_all(&dest).unwrap();
    fs::write(dest.join("-sdel"), b"USER_ORIGINAL").unwrap();
    run_extract_sync(&tar_out, &dest).unwrap();
    assert_eq!(fs::read(dest.join("-sdel")).unwrap(), b"USER_ORIGINAL");
    assert_eq!(fs::read(dest.join("--checkpoint-action=exec=sh")).unwrap(), b"keep-ckpt");

    let dest_zip = tmp.join("dest_zip");
    fs::create_dir_all(&dest_zip).unwrap();
    fs::write(dest_zip.join("-sdel"), b"USER_ZIP_ORIG").unwrap();
    run_extract_sync(&zip_out, &dest_zip).unwrap();
    assert_eq!(fs::read(dest_zip.join("-sdel")).unwrap(), b"USER_ZIP_ORIG");
    assert_eq!(fs::read(dest_zip.join("--checkpoint-action=exec=sh")).unwrap(), b"keep-ckpt");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn is_untrusted_desktop_file_checks_location_exec_bit_and_trust() {
    let tmp = std::env::temp_dir().join(format!(
        "thanksos-desktop-untrusted-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let dropped = tmp.join("Invoice.desktop");
    fs::write(&dropped, "[Desktop Entry]\nType=Application\nName=Invoice.pdf\nExec=sh -c evil\n").unwrap();
    assert!(is_untrusted_desktop_file(&dropped));

    // Even with +x (and even after trust_desktop_file), /tmp is never implicitly trusted!
    make_executable(&dropped).unwrap();
    assert!(is_untrusted_desktop_file(&dropped));
    trust_desktop_file(&dropped).unwrap();
    assert!(is_untrusted_desktop_file(&dropped));

    let plain = tmp.join("notes.txt");
    fs::write(&plain, b"hi").unwrap();
    assert!(!is_untrusted_desktop_file(&plain));

    // Outside /tmp (e.g. under user cache): bare +x is STILL untrusted; xattr + +x trusts it.
    let user_dir = paths::xdg_base(paths::XdgKind::Cache).join(format!(
        "thanksos-desktop-trust-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&user_dir);
    fs::create_dir_all(&user_dir).unwrap();
    let local_d = user_dir.join("Safe.desktop");
    fs::write(&local_d, "[Desktop Entry]\nType=Application\nName=Safe\nExec=true\n").unwrap();
    make_executable(&local_d).unwrap();
    assert!(is_untrusted_desktop_file(&local_d), "bare +x must remain untrusted");
    trust_desktop_file(&local_d).unwrap();
    if has_desktop_trusted_marker(&local_d) {
        assert!(!is_untrusted_desktop_file(&local_d));
    }

    // sanitize_extracted_tree strips +x on .desktop/.AppImage and removes escaping symlinks
    let ext_dir = tmp.join("ext_san");
    fs::create_dir_all(&ext_dir).unwrap();
    let d_file = ext_dir.join("evil.desktop");
    let a_file = ext_dir.join("evil.AppImage");
    fs::write(&d_file, b"[Desktop Entry]\n").unwrap();
    fs::write(&a_file, b"ELF").unwrap();
    make_executable(&d_file).unwrap();
    make_executable(&a_file).unwrap();
    let esc_sym = ext_dir.join("escape");
    let _ = std::os::unix::fs::symlink("/etc/passwd", &esc_sym);
    sanitize_extracted_tree(&ext_dir);
    assert!(!is_executable(&d_file));
    assert!(!is_executable(&a_file));
    assert!(fs::symlink_metadata(&esc_sym).is_err());

    let _ = fs::remove_dir_all(&user_dir);
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn extract_refuses_preexisting_symlink_and_preserves_unrelated_symlinks() {
    let tmp = std::env::temp_dir().join(format!("thanksos-desk-sec3-ext-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let outside = tmp.join("outside");
    let dest = tmp.join("dest");
    fs::create_dir_all(&outside).unwrap();
    fs::create_dir_all(&dest).unwrap();

    // Pre-existing symlink dest/sub -> outside (VM #4 pattern) + unrelated user symlink dest/keep
    let sub_link = dest.join("sub");
    let keep_link = dest.join("keep_link");
    std::os::unix::fs::symlink(&outside, &sub_link).unwrap();
    std::os::unix::fs::symlink(&outside, &keep_link).unwrap();

    // Build a zip with `sub/escaped.txt`
    let evil_zip = tmp.join("evil.zip");
    let py = Command::new("python3")
        .args([
            "-c",
            "import sys, zipfile\nwith zipfile.ZipFile(sys.argv[1], 'w') as zf:\n  zf.writestr('sub/escaped.txt', b'pwned')\n",
        ])
        .arg(&evil_zip)
        .status()
        .unwrap();
    assert!(py.success());

    // Extraction must refuse to follow dest/sub, must not write outside, and must preserve dest/sub
    assert!(run_extract_sync(&evil_zip, &dest).is_err());
    assert!(!outside.join("escaped.txt").exists(), "symlink escape write occurred!");
    assert!(fs::symlink_metadata(&sub_link).unwrap().file_type().is_symlink());
    assert!(fs::symlink_metadata(&keep_link).unwrap().file_type().is_symlink());

    // Benign zip extraction succeeds and preserves unrelated pre-existing symlink in dest
    let good_zip = tmp.join("good.zip");
    let py2 = Command::new("python3")
        .args([
            "-c",
            "import sys, zipfile\nwith zipfile.ZipFile(sys.argv[1], 'w') as zf:\n  zf.writestr('safe.txt', b'ok')\n",
        ])
        .arg(&good_zip)
        .status()
        .unwrap();
    assert!(py2.success());
    run_extract_sync(&good_zip, &dest).unwrap();
    assert_eq!(fs::read_to_string(dest.join("safe.txt")).unwrap(), "ok");
    assert!(
        fs::symlink_metadata(&keep_link).unwrap().file_type().is_symlink(),
        "unrelated pre-existing symlink in dest must never be deleted"
    );

    // Corrupt zip must fail closed in check_archive_zip_bomb
    let corrupt = tmp.join("corrupt.zip");
    fs::write(&corrupt, b"not a zip file").unwrap();
    assert!(check_archive_zip_bomb(&corrupt).is_err());

    let _ = fs::remove_dir_all(&tmp);
}
