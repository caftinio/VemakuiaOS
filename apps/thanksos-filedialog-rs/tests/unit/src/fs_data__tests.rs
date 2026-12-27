// Tests moved from src/fs_data.rs (module `tests`). Compiled only in test builds.
use super::*;

fn k(n: &str) -> ThumbKey {
    (PathBuf::from(format!("/pics/{n}.png")), 96)
}

#[test]
fn visible_thumbnails_decode_before_scrolled_past_ones() {
    let mut q = ThumbQueue::default();
    q.set_scope(Some(Path::new("/pics")));
    // Frame 1: rows 0-27 on screen
    q.begin_frame();
    for i in 0..28 {
        q.request(k(&format!("a{i}")));
    }
    // Frame 2: user scrolled; rows 1000-1027 on screen now
    q.begin_frame();
    for i in 0..28 {
        q.request(k(&format!("b{i}")));
    }
    // Newest requests first: the items on screen now
    assert_eq!(q.pop(), Some(k("b27")));
    // Frame 3: still at rows 1000-1027, the old rows are not drawn any more -> dropped
    let dropped = q.begin_frame();
    assert_eq!(dropped.len(), 28, "old screen's requests purged");
    assert!(dropped.contains(&k("a0")));
    for i in 0..27 {
        q.request(k(&format!("b{i}")));
    }
    let mut order = Vec::new();
    while let Some(x) = q.pop() {
        order.push(x);
    }
    assert_eq!(order.len(), 27);
    assert!(order.iter().all(|(p, _)| p.to_string_lossy().contains("/b")));

    // Re-requesting a queued item moves it to the top
    q.begin_frame();
    q.request(k("x"));
    q.request(k("y"));
    q.request(k("x"));
    assert_eq!(q.len(), 2);
    assert_eq!(q.pop(), Some(k("x")));
}

#[test]
fn switching_folders_drops_the_old_folders_requests_at_once() {
    let mut q = ThumbQueue::default();
    assert!(q.set_scope(Some(Path::new("/old"))).is_empty());
    q.begin_frame();
    for i in 0..50 {
        q.request(k(&format!("old{i}")));
    }
    assert!(q.set_scope(Some(Path::new("/old"))).is_empty(), "same folder keeps its queue");
    let dropped = q.set_scope(Some(Path::new("/new")));
    assert_eq!(dropped.len(), 50);
    assert!(q.is_empty());
    assert_eq!(q.set_scope(None).len(), 0);
}

#[test]
fn queue_is_bounded_and_drops_the_oldest_requests() {
    let mut q = ThumbQueue::default();
    q.begin_frame();
    let mut dropped = Vec::new();
    for i in 0..(THUMB_QUEUE_CAP + 10) {
        dropped.extend(q.request(k(&format!("i{i}"))));
    }
    assert_eq!(q.len(), THUMB_QUEUE_CAP);
    assert_eq!(dropped.len(), 10);
    assert_eq!(dropped[0], k("i0"));
    assert_eq!(q.pop(), Some(k(&format!("i{}", THUMB_QUEUE_CAP + 9))));
}

#[test]
fn asset_icons_decode_only_what_is_still_on_screen() {
    let dir = std::env::temp_dir().join(format!("thanksos-fd-thumbq-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 30, 30, 255]));
    let mut paths = Vec::new();
    for i in 0..40 {
        let p = dir.join(format!("img{i:02}.png"));
        img.save(&p).unwrap();
        paths.push(p);
    }
    let mut icons = AssetIcons::new();
    icons.set_thumb_scope(Some(&dir));
    icons.begin_thumb_frame();
    for p in &paths {
        assert!(icons.get_thumbnail(p, 48).is_none());
    }
    // Next frame shows only the last 4; switching folder right after drops the rest
    icons.begin_thumb_frame();
    for p in &paths[36..] {
        let _ = icons.get_thumbnail(p, 48);
    }
    icons.begin_thumb_frame();
    assert!(icons.queued_thumbs() <= 4, "queued {}", icons.queued_thumbs());
    // Keep drawing the visible four until they are decoded
    let t0 = std::time::Instant::now();
    loop {
        icons.poll_thumbs();
        let ready = paths[36..].iter().filter(|p| icons.get_thumbnail(p, 48).is_some()).count();
        if ready == 4 {
            break;
        }
        assert!(t0.elapsed() < std::time::Duration::from_secs(10), "visible thumbs never decoded");
        std::thread::sleep(std::time::Duration::from_millis(5));
        icons.begin_thumb_frame();
    }
    icons.set_thumb_scope(Some(Path::new("/elsewhere")));
    assert_eq!(icons.queued_thumbs(), 0);
    drop(icons);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn folder_pref_parsing_matches_explorer_keys() {
    let p = FolderViewPref::from_json(&serde_json::json!({"sort": "date", "desc": true, "view": "large"}));
    assert_eq!(p.sort, Some((SortCol::Date, false)));
    assert_eq!(p.view, Some(ViewMode::Large));
    let p = FolderViewPref::from_json(&serde_json::json!({"sort": "size"}));
    assert_eq!(p.sort, Some((SortCol::Size, true)), "missing desc = ascending");
    assert_eq!(p.view, None);
    // Explorer-only columns / views fall back to dialog defaults
    let p = FolderViewPref::from_json(&serde_json::json!({"sort": "rating", "desc": true, "view": "tiles"}));
    assert_eq!(p, FolderViewPref::default());
    assert_eq!(FolderViewPref::from_json(&serde_json::json!("junk")), FolderViewPref::default());
    for c in [SortCol::Name, SortCol::Date, SortCol::Type, SortCol::Size] {
        assert_eq!(SortCol::from_key(c.as_key()), Some(c));
    }
    let e = FolderViewPref { sort: Some((SortCol::Date, false)), view: Some(ViewMode::Large) };
    let o = FolderViewPref { sort: Some((SortCol::Name, true)), view: None };
    assert_eq!(e.overlay(o), FolderViewPref { sort: Some((SortCol::Name, true)), view: Some(ViewMode::Large) });
    assert_eq!(
        explorer_folders_file(Path::new("/x/cfg")),
        PathBuf::from("/x/cfg/thanksos/explorer/folders.json")
    );
    assert_eq!(explorer_folder_pref(Path::new("/nonexistent/folders.json"), Path::new("/tmp")), None);
}
use std::ffi::OsStr;

#[test]
fn breadcrumbs_keep_raw_non_utf8_names_in_their_paths() {
    let _guard = crate::test_locale_guard("en");
    // A folder named with invalid UTF-8 shows a lossy label, but clicking the crumb must
    // navigate to the real folder, not to a path containing U+FFFD.
    let raw = OsStr::from_bytes(b"bad\xffname");
    let dir = PathBuf::from("/srv").join(raw).join("inner");
    let drives = vec![DriveInfo {
        label: "Data".into(),
        letter: None,
        mount_point: PathBuf::from("/srv"),
        is_network: false,
        is_os: false,
        total_bytes: 0,
        avail_bytes: 0,
    }];
    let crumbs = build_breadcrumbs(&Location::Dir(dir.clone()), &drives);
    let labels: Vec<&str> = crumbs.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(labels, ["My PC", "Data", "bad\u{fffd}name", "inner"]);
    assert_eq!(crumbs[2].1, Location::Dir(PathBuf::from("/srv").join(raw)));
    assert_eq!(crumbs[3].1, Location::Dir(dir.clone()));
    // Same without a matching drive (falls back to "/")
    let crumbs = build_breadcrumbs(&Location::Dir(dir.clone()), &[]);
    assert_eq!(crumbs.last().map(|c| &c.1), Some(&Location::Dir(dir)));
    assert!(!crumbs.is_empty());
}

#[test]
fn size_formatting_and_natural_sort_survive_extremes() {
    assert_eq!(format_with_commas(0), "0");
    assert_eq!(format_with_commas(1_234_567), "1,234,567");
    assert_eq!(format_with_commas(u64::MAX), "18,446,744,073,709,551,615");
    assert_eq!(format_size_kb(0, false), "0 KB");
    assert_eq!(format_size_kb(1, false), "1 KB");
    assert!(!format_size_kb(u64::MAX, false).is_empty());
    assert_eq!(format_size_kb(5, true), "");
    assert!(format_bytes_compact(u64::MAX).ends_with(" TB"));
    use std::cmp::Ordering::*;
    assert_eq!(natural_cmp("file2", "file10"), Less);
    assert_eq!(natural_cmp("", ""), Equal);
    assert_eq!(natural_cmp("", "a"), Less);
    // 60-digit runs saturate instead of overflowing
    let big = "9".repeat(60);
    assert_eq!(natural_cmp(&big, &big), Equal);
    assert_eq!(natural_cmp(&format!("{big}0"), &big), Greater);
    assert_eq!(natural_cmp("Ünïcode", "ünïcode"), Equal);
}

#[test]
fn zip_classifies_as_zip_folder_not_tar() {
    let (type_label, icon_key, gtk_icon) = classify_entry("archive.zip", false);
    assert_eq!(type_label, "Compressed (zipped) Folder");
    assert_eq!(icon_key, "zip_folder");
    assert_ne!(icon_key, "file_tar");
    assert_eq!(gtk_icon, "package-x-generic");
}

#[test]
fn find_asset_png_resolves_zip_folder_in_folders_classic() {
    let tmp_root = env::temp_dir().join(format!(
        "thanksos_fd_zip_icon_test_{}_{}",
        std::process::id(),
        0
    ));
    let _ = fs::remove_dir_all(&tmp_root);
    let classic = tmp_root.join("folders").join("classic");
    fs::create_dir_all(&classic).expect("create_dir_all");
    let expected = classic.join("zip_folder_48.png");
    fs::write(&expected, b"png").expect("write");

    let mut icons = AssetIcons::new();
    icons.icon_dirs = vec![tmp_root.clone()];
    let found = icons.find_asset_png("zip_folder", 48);
    assert_eq!(found, Some(expected));
    let _ = fs::remove_dir_all(&tmp_root);
}
