// Tests moved from src/index.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::config::SearchPaths;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{symlink, PermissionsExt};

fn budget_sandbox(tag: &str, files: usize) -> (PathBuf, SearchConfig, Excluder) {
    let dir = std::env::temp_dir().join(format!("thanksos-searchd-budget-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("sub")).unwrap();
    for i in 0..files {
        fs::write(dir.join(format!("sub/budget_file_{i:04}.txt")), "budgetword plain text").unwrap();
    }
    let cfg = SearchConfig {
        locations: vec![dir.to_string_lossy().into_owned()],
        content_skip_private: false,
        ..SearchConfig::default()
    };
    let excluder = Excluder::from_config(&cfg, &SearchPaths::resolve());
    (dir, cfg, excluder)
}

#[test]
fn test_snapshot_counts_are_checked_against_file_size_and_budget() {
    let dir = std::env::temp_dir().join(format!("thanksos-searchd-snapcheck-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    // A forged header claiming 9M entries in a 20-byte file must be refused before any
    // reservation (it would otherwise reserve ~360 MB up front).
    let forged = dir.join("forged.db");
    let mut raw = INDEX_SNAP_MAGIC.to_vec();
    raw.extend_from_slice(&0u32.to_le_bytes());
    raw.extend_from_slice(&9_000_000u32.to_le_bytes());
    raw.extend_from_slice(&[0u8; 4]);
    fs::write(&forged, &raw).unwrap();
    assert!(SearchIndex::load_from_disk(&forged).is_none());

    // Same for a forged postings count after a valid (empty) entry table.
    let mut raw = INDEX_SNAP_MAGIC.to_vec();
    raw.extend_from_slice(&0u32.to_le_bytes());
    raw.extend_from_slice(&0u32.to_le_bytes());
    raw.extend_from_slice(&4_000_000u32.to_le_bytes());
    fs::write(&forged, &raw).unwrap();
    assert!(SearchIndex::load_from_disk(&forged).is_none());

    // A real snapshot loads, but not past an entry or byte budget smaller than itself.
    let (src, cfg, excluder) = budget_sandbox("snap", 40);
    let mut idx = SearchIndex::new();
    idx.full_build(&cfg, &excluder);
    let snap = dir.join("index.db");
    idx.save_to_disk(&snap).unwrap();
    let n = idx.live_entries;
    assert!(SearchIndex::load_from_disk(&snap).is_some());
    let tight = IndexLimits { bytes: usize::MAX, entries: n - 1 };
    assert!(SearchIndex::load_from_disk_within(&snap, tight).is_none());
    let tiny = IndexLimits { bytes: 1024, entries: MAX_TOTAL_ENTRIES };
    assert!(SearchIndex::load_from_disk_within(&snap, tiny).is_none());
    let fits = IndexLimits { bytes: 64 << 20, entries: n };
    let back = SearchIndex::load_from_disk_within(&snap, fits).expect("fits");
    assert_eq!(back.live_entries, n);
    assert_eq!(back.limits, fits);

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&src);
}

#[test]
fn test_builds_and_live_inserts_stop_at_the_budget() {
    let (dir, cfg, excluder) = budget_sandbox("live", 200);

    // Byte budget stops the crawl and marks the index truncated.
    let mut small = SearchIndex::with_limits(IndexLimits { bytes: 4096, entries: MAX_TOTAL_ENTRIES });
    small.full_build(&cfg, &excluder);
    assert!(small.truncated);
    assert_eq!(small.budget_stop, Some(BudgetStop::Bytes));
    assert!(small.live_entries < 200, "entries={}", small.live_entries);

    // Bytes held elsewhere (an old copy) count against the same budget.
    let mut shared = SearchIndex::new();
    shared.set_reserved_bytes(usize::MAX / 2);
    shared.limits.bytes = usize::MAX / 2;
    shared.full_build(&cfg, &excluder);
    assert_eq!(shared.budget_stop, Some(BudgetStop::Bytes));
    assert!(shared.live_entries <= 1);

    // Unbounded build sees everything.
    let mut idx = SearchIndex::new();
    idx.full_build(&cfg, &excluder);
    assert!(!idx.truncated);
    assert!(idx.live_entries >= 202);

    // At the entry ceiling a live insert is refused (and reported), the index unchanged.
    idx.limits.entries = idx.entries.len();
    let late = dir.join("sub/latebudgetnote.txt");
    fs::write(&late, "x").unwrap();
    let before = idx.live_entries;
    let _ = idx.upsert_path(&late, &cfg, &excluder);
    assert!(idx.truncated);
    assert_eq!(idx.live_entries, before);
    assert!(idx.prefix_name_candidates("latebudgetnote", 5).is_empty());
    assert_eq!(idx.room().entries, 0);
    // A whole new folder is refused too, without walking it.
    let newdir = dir.join("sub/new_folder");
    fs::create_dir_all(&newdir).unwrap();
    fs::write(newdir.join("innerbudget.txt"), "y").unwrap();
    let _ = idx.upsert_path(&newdir, &cfg, &excluder);
    assert!(idx.prefix_name_candidates("innerbudget", 5).is_empty());

    // With room again the same insert goes through.
    idx.limits.entries = MAX_TOTAL_ENTRIES;
    let _ = idx.upsert_path(&late, &cfg, &excluder);
    assert!(!idx.prefix_name_candidates("latebudgetnote", 5).is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_prepared_walk_is_bounded_by_room_and_skips_blocked_mounts() {
    let (dir, cfg, excluder) = budget_sandbox("walk", 50);
    let root = dir.to_string_lossy().into_owned();
    let dev = fs::symlink_metadata(&dir).unwrap().dev();

    let all = walk_prepared_subtree(&dir, 0, false, &root, dev, true, &cfg, &excluder, Room::UNBOUNDED);
    assert!(!all.truncated);
    assert_eq!(all.nodes.len(), 51);

    let capped = walk_prepared_subtree(
        &dir, 0, false, &root, dev, true, &cfg, &excluder,
        Room { entries: 10, bytes: usize::MAX },
    );
    assert!(capped.truncated);
    assert_eq!(capped.nodes.len(), 10);

    let by_bytes = walk_prepared_subtree(
        &dir, 0, false, &root, dev, true, &cfg, &excluder,
        Room { entries: usize::MAX, bytes: 600 },
    );
    assert!(by_bytes.truncated);
    assert!(by_bytes.nodes.len() < 10);

    // A folder that is the mount point of a network share is never `lstat()`ed or walked,
    // in the full crawl and in live inserts alike.
    let share = dir.join("share");
    fs::create_dir_all(&share).unwrap();
    fs::write(share.join("ontheshare.txt"), "z").unwrap();
    let blocked = excluder.clone().with_blocked_mounts([share.clone()].into_iter().collect());
    let mut idx = SearchIndex::new();
    idx.full_build(&cfg, &blocked);
    assert!(idx.lookup_path(&share.to_string_lossy()).is_none());
    assert!(idx.prefix_name_candidates("ontheshare", 5).is_empty());
    assert!(idx.upsert_path(&share, &cfg, &blocked).is_none());
    assert!(idx.lookup_path(&share.to_string_lossy()).is_none());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_throttle_hard_pause_follows_the_shared_manual_flag() {
    let dir = std::env::temp_dir().join(format!("thanksos-searchd-hardpause-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let flag = Arc::new(AtomicBool::new(false));
    let mut thr = SysThrottle::with_sysroot(dir.clone(), 4.0).with_manual_flag(Arc::clone(&flag));
    let _ = thr.sample_delay();
    assert!(!thr.hard_paused());
    flag.store(true, Ordering::SeqCst);
    assert!(thr.hard_paused());
    // A stop request ends the wait at once.
    let stop = AtomicBool::new(true);
    let t0 = Instant::now();
    thr.wait_while_paused(Some(&stop));
    assert!(t0.elapsed() < Duration::from_millis(500));
    flag.store(false, Ordering::SeqCst);
    assert!(!thr.hard_paused());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_full_build_and_incremental_upsert_remove() {
    let dir = std::env::temp_dir().join(format!("thanksos-rust-lab-idx-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(dir.join("hello.txt"), "secretive quantum mechanics notes").unwrap();
    fs::write(dir.join("sub/Привіт_світ.md"), "Український текст").unwrap();
    fs::write(dir.join("ignored.tmp"), "temp").unwrap();

    let cfg = SearchConfig {
        locations: vec![dir.to_string_lossy().into_owned()],
        content_skip_private: false,
        ..SearchConfig::default()
    };
    let spaths = SearchPaths::resolve();
    let excluder = Excluder::from_config(&cfg, &spaths);

    let mut idx = SearchIndex::new();
    idx.full_build(&cfg, &excluder);
    assert!(idx.live_entries >= 4); // root + sub + hello.txt + Привіт_світ.md
    assert!(!idx.prefix_name_candidates("привіт", 10).is_empty());
    assert!(!idx.prefix_content_candidates("quantum", 10).is_empty());
    assert!(idx.prefix_name_candidates("ignored", 10).is_empty());

    // Incremental upsert
    let new_f = dir.join("sub/fresh_note.txt");
    fs::write(&new_f, "hyperdrive").unwrap();
    idx.upsert_path(&new_f, &cfg, &excluder);
    assert!(!idx.prefix_name_candidates("fresh", 10).is_empty());
    assert!(!idx.prefix_content_candidates("hyperdrive", 10).is_empty());

    // Incremental remove
    let _ = fs::remove_file(&new_f);
    idx.remove_path(&new_f);
    assert!(idx.prefix_name_candidates("fresh", 10).is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_resilience_symlink_loop_eacces_non_utf8_and_markers() {
    let dir =
        std::env::temp_dir().join(format!("thanksos-rust-lab-resilience-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("loop_dir")).unwrap();
    fs::create_dir_all(dir.join("locked_dir")).unwrap();
    fs::create_dir_all(dir.join("marked_dir")).unwrap();
    fs::create_dir_all(dir.join("target")).unwrap();
    fs::create_dir_all(dir.join("wine_pfx/drive_c")).unwrap();

    // Symlink loop pointing back to parent
    let _ = symlink(&dir, dir.join("loop_dir/back_to_root"));
    // Unreadable directory (EACCES)
    fs::write(dir.join("locked_dir/hidden_inside.txt"), "secret").unwrap();
    let _ = fs::set_permissions(dir.join("locked_dir"), fs::Permissions::from_mode(0o000));
    // CACHEDIR.TAG marker
    fs::write(dir.join("marked_dir/CACHEDIR.TAG"), "Signature").unwrap();
    fs::write(dir.join("marked_dir/should_skip.txt"), "skip").unwrap();
    // target/ excluded by default
    fs::write(dir.join("target/build_artifact.txt"), "skip").unwrap();
    // Wine prefix excluded
    fs::write(dir.join("wine_pfx/system.reg"), "reg").unwrap();
    fs::write(dir.join("wine_pfx/drive_c/game.exe"), "bin").unwrap();
    // Non-UTF-8 filename alongside valid sibling
    let bad_name = OsStr::from_bytes(b"bad_\xff\xfe_file.txt");
    let _ = fs::write(dir.join(bad_name), "invalid utf8 name");
    fs::write(dir.join("valid_sibling.txt"), "survives gracefully").unwrap();
    // Private key block content must be marked secret and NOT indexed
    fs::write(
        dir.join("pem_disguised.txt"),
        "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjE=\n",
    )
    .unwrap();

    let cfg = SearchConfig {
        locations: vec![dir.to_string_lossy().into_owned()],
        content_skip_private: false,
        ..SearchConfig::default()
    };
    let spaths = SearchPaths::resolve();
    let excluder = Excluder::from_config(&cfg, &spaths);

    let mut idx = SearchIndex::new();
    idx.full_build(&cfg, &excluder);

    assert!(!idx.prefix_name_candidates("valid", 10).is_empty());
    assert!(idx.prefix_name_candidates("should_skip", 10).is_empty());
    assert!(idx.prefix_name_candidates("build_artifact", 10).is_empty());
    assert!(idx.prefix_name_candidates("game", 10).is_empty());
    assert!(idx.prefix_content_candidates("b3blbn", 10).is_empty());
    assert!(idx.secret_files >= 1);

    // Restore permissions so cleanup succeeds
    let _ = fs::set_permissions(dir.join("locked_dir"), fs::Permissions::from_mode(0o755));
    let _ = fs::remove_dir_all(&dir);
}

fn make_minimal_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    // Minimal valid ZIP (method 0 = stored) with local headers + central directory + EOCD.
    let mut buf = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in entries {
        let offset = buf.len() as u32;
        let nb = name.as_bytes();
        let sz = data.len() as u32;
        // Local file header
        buf.extend_from_slice(b"PK\x03\x04");
        buf.extend_from_slice(&20u16.to_le_bytes()); // version needed
        buf.extend_from_slice(&0u16.to_le_bytes()); // flags
        buf.extend_from_slice(&0u16.to_le_bytes()); // method=stored
        buf.extend_from_slice(&0u16.to_le_bytes()); // mod time
        buf.extend_from_slice(&0u16.to_le_bytes()); // mod date
        buf.extend_from_slice(&0u32.to_le_bytes()); // crc32 (0 accepted by fallback/unzip -p? let's compute real crc32!)
        let crc = crc32_ieee(data);
        let crc_pos = buf.len() - 4;
        buf[crc_pos..crc_pos + 4].copy_from_slice(&crc.to_le_bytes());
        buf.extend_from_slice(&sz.to_le_bytes());
        buf.extend_from_slice(&sz.to_le_bytes());
        buf.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes()); // extra len
        buf.extend_from_slice(nb);
        buf.extend_from_slice(data);

        // Central directory header
        central.extend_from_slice(b"PK\x01\x02");
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&sz.to_le_bytes());
        central.extend_from_slice(&sz.to_le_bytes());
        central.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(nb);
    }
    let cd_off = buf.len() as u32;
    let cd_sz = central.len() as u32;
    buf.extend_from_slice(&central);
    // End of central directory
    buf.extend_from_slice(b"PK\x05\x06");
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    buf.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    buf.extend_from_slice(&cd_sz.to_le_bytes());
    buf.extend_from_slice(&cd_off.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf
}

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

#[test]
fn test_rich_extractors_rtf_zip_office_odf_epub_and_pdf() {
    let dir = std::env::temp_dir().join(format!("thanksos-rust-lab-rich-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    // 1. RTF with fonttbl skip, control words, and unicode escape
    let rtf_raw = br"{\rtf1\ansi{\fonttbl\f0 Arial;}{\colortbl;\red0\green0\blue0;}Hello \b astrophysical\b0\par second\tab paragraph \u1055?}";
    fs::write(dir.join("notes.rtf"), rtf_raw).unwrap();
    let rtf_text = extract_rtf(rtf_raw);
    assert!(rtf_text.contains("astrophysical"));
    assert!(!rtf_text.contains("Arial"));
    assert!(rtf_text.contains("second paragraph"));

    // 2. DOCX (OOXML)
    let docx = make_minimal_stored_zip(&[(
        "word/document.xml",
        b"<w:document><w:body><w:p><w:r><w:t>Quaternion calibration guide</w:t></w:r></w:p></w:body></w:document>",
    )]);
    fs::write(dir.join("manual.docx"), docx).unwrap();

    // 3. ODT (OpenDocument)
    let odt = make_minimal_stored_zip(&[(
        "content.xml",
        b"<office:text><text:p>Supernova telemetry report</text:p></office:text>",
    )]);
    fs::write(dir.join("report.odt"), odt).unwrap();

    // 4. EPUB
    let epub = make_minimal_stored_zip(&[(
        "OEBPS/ch1.xhtml",
        b"<html><body><h1>Exobiology Primer</h1><p>Tardigrade survival</p></body></html>",
    )]);
    fs::write(dir.join("book.epub"), epub).unwrap();

    // 5. XLSX
    let xlsx = make_minimal_stored_zip(&[(
        "xl/sharedStrings.xml",
        b"<sst><si><t>QuarterlyRevenueForecast</t></si></sst>",
    )]);
    fs::write(dir.join("budget.xlsx"), xlsx).unwrap();

    let cfg = SearchConfig {
        locations: vec![dir.to_string_lossy().into_owned()],
        content_skip_private: false,
        ..SearchConfig::default()
    };
    let spaths = SearchPaths::resolve();
    let excluder = Excluder::from_config(&cfg, &spaths);

    let mut idx = SearchIndex::new();
    idx.full_build(&cfg, &excluder);

    assert!(!idx.prefix_content_candidates("astrophysical", 10).is_empty());
    assert!(!idx.prefix_content_candidates("quaternion", 10).is_empty());
    assert!(!idx.prefix_content_candidates("supernova", 10).is_empty());
    assert!(!idx.prefix_content_candidates("tardigrade", 10).is_empty());
    assert!(!idx.prefix_content_candidates("quarterlyrevenueforecast", 10).is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_persistent_snapshot_save_load_and_incremental_mtime_size_reuse() {
    let dir = std::env::temp_dir().join(format!("thanksos-rust-lab-snap-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("docs")).unwrap();
    fs::write(dir.join("docs/alpha.txt"), "cryogenic propulsion").unwrap();
    fs::write(dir.join("docs/beta.txt"), "orbital mechanics").unwrap();

    let snap_path = dir.join("index.db");
    let cfg = SearchConfig {
        locations: vec![dir.join("docs").to_string_lossy().into_owned()],
        content_skip_private: false,
        ..SearchConfig::default()
    };
    let spaths = SearchPaths::resolve();
    let excluder = Excluder::from_config(&cfg, &spaths);

    let mut idx1 = SearchIndex::new();
    idx1.full_build(&cfg, &excluder);
    assert_eq!(idx1.content_docs, 2);
    idx1.save_to_disk(&snap_path).unwrap();
    assert!(snap_path.is_file());

    // Reload and verify content postings survived round-trip
    let loaded = SearchIndex::load_from_disk(&snap_path).expect("load snapshot");
    assert_eq!(loaded.live_entries, idx1.live_entries);
    assert_eq!(loaded.content_docs, 2);
    assert!(!loaded.prefix_content_candidates("cryogenic", 10).is_empty());

    // Add one new file; alpha.txt and beta.txt keep identical (mtime, size) -> reused without re-extraction!
    fs::write(dir.join("docs/gamma.txt"), "antimatter containment").unwrap();
    let mut idx2 = SearchIndex::new();
    idx2.sync_from_snapshot(&loaded, &cfg, &excluder, None, None);
    assert_eq!(idx2.reused_content_files, 2);
    assert_eq!(idx2.content_docs, 3);
    assert!(!idx2.prefix_content_candidates("cryogenic", 10).is_empty());
    assert!(!idx2.prefix_content_candidates("orbital", 10).is_empty());
    assert!(!idx2.prefix_content_candidates("antimatter", 10).is_empty());

    // Corrupt snapshot returns None gracefully without panicking
    fs::write(&snap_path, b"BADMAGIC123").unwrap();
    assert!(SearchIndex::load_from_disk(&snap_path).is_none());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_rescan_symlink_dir_does_not_escape_root_and_truncated_snapshots_never_panic() {
    let base = std::env::temp_dir().join(format!("thanksos-searchd-rescan-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let root = base.join("root");
    let outside = base.join("outside");
    fs::create_dir_all(root.join("sub")).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(root.join("sub/inside.txt"), "x").unwrap();
    fs::write(outside.join("escapedsecretfile.txt"), "x").unwrap();
    symlink(&outside, root.join("link")).unwrap();

    let cfg = SearchConfig {
        locations: vec![root.to_string_lossy().into_owned()],
        ..SearchConfig::default()
    };
    let spaths = SearchPaths::resolve();
    let excluder = Excluder::from_config(&cfg, &spaths);
    let mut idx = SearchIndex::new();
    idx.full_build(&cfg, &excluder);
    assert!(idx.lookup_path(&root.join("link").to_string_lossy()).is_some());
    assert!(idx.prefix_name_candidates("escapedsecretfile", 5).is_empty());

    // Rescanning the link (as a raw IPC path) re-walks its parent, never the link target.
    let dirs = idx.rescan_subtree(&root.join("link"), &cfg, &excluder).expect("in root");
    assert!(!dirs.iter().any(|d| d.starts_with(&outside)));
    assert!(idx.prefix_name_candidates("escapedsecretfile", 5).is_empty());
    assert!(idx.lookup_path(&root.join("sub/inside.txt").to_string_lossy()).is_some());
    // Outside every root: no targeted rescan.
    assert!(idx.rescan_subtree(&outside, &cfg, &excluder).is_none());
    // eid 0 is never a valid slot.
    idx.mark_dead(0);

    // Every truncated prefix of a valid snapshot loads as None or a sane index, never panics.
    let snap = base.join("index.db");
    idx.save_to_disk(&snap).unwrap();
    let full = fs::read(&snap).unwrap();
    let cut = base.join("cut.db");
    for n in 0..full.len() {
        fs::write(&cut, &full[..n]).unwrap();
        assert!(SearchIndex::load_from_disk(&cut).is_none(), "prefix {n} loaded");
    }
    // Hostile counts / parent ids are bounded and never loop.
    let mut evil = INDEX_SNAP_MAGIC.to_vec();
    evil.extend_from_slice(&0u32.to_le_bytes()); // no roots
    evil.extend_from_slice(&2u32.to_le_bytes()); // two entries forming a parent cycle
    for parent in [2u32, 1u32] {
        evil.extend_from_slice(&parent.to_le_bytes());
        evil.extend_from_slice(&0u16.to_le_bytes());
        evil.extend_from_slice(&[F_DIR, K_FOLDER, C_NONE]);
        evil.extend_from_slice(&0u64.to_le_bytes());
        evil.extend_from_slice(&0i64.to_le_bytes());
        evil.extend_from_slice(&1u32.to_le_bytes());
        evil.push(b'a');
    }
    evil.extend_from_slice(&u32::MAX.to_le_bytes()); // absurd posting count
    fs::write(&cut, &evil).unwrap();
    assert!(SearchIndex::load_from_disk(&cut).is_none());
    evil.truncate(evil.len() - 4);
    evil.extend_from_slice(&0u32.to_le_bytes());
    fs::write(&cut, &evil).unwrap();
    let loaded = SearchIndex::load_from_disk(&cut).expect("structurally valid");
    assert!(loaded.entry_path(1).is_none());
    let _ = ReuseCache::from_index(&loaded);

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_sys_throttle_loadavg_and_battery_backoff() {
    let dir = std::env::temp_dir().join(format!("thanksos-rust-lab-thr-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("proc")).unwrap();
    fs::create_dir_all(dir.join("sys/class/power_supply/BAT0")).unwrap();
    fs::create_dir_all(dir.join("sys/class/power_supply/AC")).unwrap();

    // Low load + AC online -> zero backoff
    fs::write(dir.join("proc/loadavg"), "0.25 0.20 0.15 1/200 1234\n").unwrap();
    fs::write(dir.join("sys/class/power_supply/AC/type"), "Mains\n").unwrap();
    fs::write(dir.join("sys/class/power_supply/AC/online"), "1\n").unwrap();
    fs::write(dir.join("sys/class/power_supply/BAT0/type"), "Battery\n").unwrap();
    fs::write(dir.join("sys/class/power_supply/BAT0/status"), "Full\n").unwrap();
    let mut t1 = SysThrottle::with_sysroot(dir.clone(), 4.0);
    assert_eq!(t1.sample_delay(), Duration::ZERO);
    assert!(!t1.on_battery);
    assert!(!t1.high_load);

    // Battery discharging + low load -> gentle battery backoff (20ms)
    fs::write(dir.join("sys/class/power_supply/AC/online"), "0\n").unwrap();
    fs::write(dir.join("sys/class/power_supply/BAT0/status"), "Discharging\n").unwrap();
    let mut t2 = SysThrottle::with_sysroot(dir.clone(), 4.0);
    assert_eq!(t2.sample_delay(), Duration::from_millis(20));
    assert!(t2.on_battery);
    assert!(!t2.high_load);

    // High load + battery discharging -> stronger backoff (100ms)
    fs::write(dir.join("proc/loadavg"), "5.50 4.20 3.10 4/300 1234\n").unwrap();
    let mut t3 = SysThrottle::with_sysroot(dir.clone(), 4.0);
    assert_eq!(t3.sample_delay(), Duration::from_millis(100));
    assert!(t3.on_battery);
    assert!(t3.high_load);

    // Fullscreen / Game Mode sched.json & state.json yielding (with symlink refusal + sched.json precedence)
    let gm_dir = dir.join("run/thanksos/gamemode");
    fs::create_dir_all(&gm_dir).unwrap();
    fs::write(dir.join("proc/loadavg"), "0.10 0.10 0.10 1/100 1\n").unwrap();
    fs::write(dir.join("sys/class/power_supply/AC/online"), "1\n").unwrap();
    fs::write(dir.join("sys/class/power_supply/BAT0/status"), "Full\n").unwrap();

    fs::write(gm_dir.join("state.json"), r#"{"on": true}"#).unwrap();
    let mut t_fs = SysThrottle::with_sysroot(dir.clone(), 4.0);
    assert_eq!(t_fs.sample_delay(), Duration::from_millis(250));
    assert_eq!(t_fs.auto_pause_reason, "fullscreen");
    assert!(t_fs.fullscreen_active);

    // sched.json with on:false wins over stale state.json on:true
    fs::write(gm_dir.join("sched.json"), r#"{"on": false}"#).unwrap();
    t_fs.reset_poll_timer();
    assert_eq!(t_fs.sample_delay(), Duration::ZERO);
    assert_eq!(t_fs.auto_pause_reason, "");

    // Symlinked sched.json is rejected safely
    let decoy = dir.join("decoy.json");
    fs::write(&decoy, r#"{"on": true}"#).unwrap();
    fs::remove_file(gm_dir.join("sched.json")).unwrap();
    std::os::unix::fs::symlink(&decoy, gm_dir.join("sched.json")).unwrap();
    assert!(!SysThrottle::read_gamemode_active(&dir.join("run")));
    fs::remove_file(gm_dir.join("sched.json")).unwrap();
    fs::remove_file(gm_dir.join("state.json")).unwrap();

    // /proc/stat CPU busy-percent thresholding
    fs::write(dir.join("proc/stat"), "cpu  100 0 50 850 0 0 0 0 0 0\n").unwrap();
    let mut t_cpu = SysThrottle::with_sysroot(dir.clone(), 4.0);
    t_cpu.set_pause_policy(false, 60);
    assert_eq!(t_cpu.sample_delay(), Duration::ZERO); // first sample seeds baseline
    // Next delta: +70 busy, +30 idle => 70% busy >= 60% threshold
    fs::write(dir.join("proc/stat"), "cpu  150 0 70 880 0 0 0 0 0 0\n").unwrap();
    t_cpu.reset_poll_timer();
    assert_eq!(t_cpu.sample_delay(), Duration::from_millis(250));
    assert_eq!(t_cpu.cpu_percent, 70);
    assert_eq!(t_cpu.auto_pause_reason, "cpu");

    // Setting cpu_percent = 0 disables CPU threshold auto-pause
    t_cpu.set_pause_policy(false, 0);
    assert_eq!(t_cpu.auto_pause_reason, "");
    assert_eq!(t_cpu.sample_delay(), Duration::ZERO);

    let _ = fs::remove_dir_all(&dir);
}
/// Heap bytes currently in use by this process (glibc), for the diagnostic print only.
fn malloc_in_use() -> usize {
    #[cfg(target_env = "gnu")]
    // SAFETY: `mallinfo2` has no preconditions.
    unsafe {
        let mi = libc::mallinfo2();
        mi.uordblks + mi.hblkhd
    }
    #[cfg(not(target_env = "gnu"))]
    0
}

/// Build a crawl-shaped synthetic index (~10 % folders, camera / document / hash-like /
/// versioned names, plus content tokens for every 4th file) entirely in memory.
fn synthetic_index(n: u32) -> SearchIndex {
    let mut idx = SearchIndex::new();
    idx.roots.push(RootRecord {
        path: "/home/user".into(),
        eid: 0,
        dev: 1,
        fstype: "ext4".into(),
        network: false,
        state: "complete",
        online: true,
        content: true,
        last_full: 0.0,
        last_quick: 0.0,
        scan_s: 0.0,
    });
    let mk = |parent: u32, flags: u8| Entry {
        parent,
        name_off: 0,
        name_len: 0,
        first_child: 0,
        next_sibling: 0,
        root_idx: 0,
        flags,
        kind: 0,
        cstate: C_NONE,
        alive: true,
        size: 1234,
        mtime: 1_700_000_000,
    };
    idx.begin_bulk();
    let root = idx.add_entry(mk(0, F_DIR), "user", false);
    idx.roots[0].eid = root;
    let mut dirs = vec![root];
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let words = [
        "report", "holiday", "invoice", "photo", "backup", "notes", "project", "draft",
        "final", "music", "video", "readme", "config", "module", "index", "test", "data",
        "shader", "texture", "level",
    ];
    let exts = ["jpg", "png", "txt", "md", "rs", "pdf", "docx", "mp3", "mkv", "json", "py", "js"];
    for i in 1..n {
        let r = rnd();
        let parent = dirs[(r as usize >> 8) % dirs.len()];
        let is_dir = r % 10 == 0;
        let name = match r % 4 {
            0 => format!("IMG_{}_{:06}.jpg", 20_200_000 + (r >> 20) % 100_000, i),
            1 => format!(
                "{}_{}{}.{}",
                words[(r >> 3) as usize % 20],
                words[(r >> 9) as usize % 20],
                i % 97,
                exts[(r >> 15) as usize % 12]
            ),
            2 => format!("{:016x}", rnd()),
            _ => format!("{}-{}-v{}", words[(r >> 5) as usize % 20], i, r % 9),
        };
        let eid = idx.add_entry(mk(parent, if is_dir { F_DIR } else { 0 }), &name, true);
        if is_dir {
            dirs.push(eid);
        } else if i % 4 == 0 {
            for k in 0..12u64 {
                let w = format!("{}{}", words[((r >> k) as usize + k as usize) % 20], k % 5);
                idx.push_content_posting(&w, eid);
            }
            idx.entries[(eid - 1) as usize].cstate = C_DONE;
            idx.content_docs += 1;
        }
    }
    idx.finish_bulk();
    idx.shrink_to_fit();
    idx
}

#[test]
fn test_memory_footprint_and_query_speed_on_50k_synthetic_entries() {
    const N: u32 = 50_000;
    let heap_before = malloc_in_use();
    let mut idx = synthetic_index(N);
    trim_heap();
    let heap_after = malloc_in_use();
    let n = idx.entries.len();
    assert_eq!(n, N as usize);
    assert_eq!(std::mem::size_of::<Entry>(), 40);

    let per_entry = idx.heap_bytes() as f64 / n as f64;
    eprintln!(
        "searchd memory: {} entries, {} name tokens, {} content tokens, {:.1} B/entry \
         (structures), {:.1} B/entry (malloc delta, noisy under parallel tests)",
        n,
        idx.name_postings.len(),
        idx.content_postings.len(),
        per_entry,
        heap_after.saturating_sub(heap_before) as f64 / n as f64
    );
    assert!(per_entry < 100.0, "index uses {per_entry:.1} bytes/entry (limit 100)");

    // Accuracy: every candidate really carries the token; paths rebuild from the parent chain.
    let probe = |idx: &SearchIndex, tok: &str| -> Vec<u32> {
        let c = idx.prefix_name_candidates(tok, 100_000);
        for &eid in &c {
            let e = idx.get(eid).unwrap();
            let toks = name_tokens(idx.entry_name(e));
            assert!(toks.iter().any(|t| t.starts_with(tok)), "{tok} -> {}", idx.entry_name(e));
        }
        c
    };
    let holiday = probe(&idx, "holiday");
    assert!(holiday.len() > 1000);
    let brute = (1..=n as u32)
        .filter(|&eid| {
            let e = idx.get(eid).unwrap();
            e.parent != 0
                && name_tokens(idx.entry_name(e)).iter().any(|t| t.starts_with("holiday"))
        })
        .count();
    assert_eq!(holiday.len(), brute, "prefix index must find every match");
    let (path, dir) = idx.entry_path_and_dir(holiday[0]).unwrap();
    assert!(path.starts_with("/home/user/") && path.starts_with(&dir));
    assert_eq!(idx.lookup_path(&path).map(|(e, _)| e), Some(holiday[0]));
    assert!(!idx.prefix_content_candidates("report", 50).is_empty());

    // Latency: rarest-word seeding + capped candidate pulls stay in the low-ms range.
    let queries = ["holiday", "img", "inv", "readme", "shad", "fin", "2020", "zzz", "dat", "tex"];
    let t0 = Instant::now();
    let mut hits = 0usize;
    for _ in 0..20 {
        for q in &queries {
            let _ = idx.name_prefix_freq_hint(q);
            hits += idx.prefix_name_candidates(q, 400).len();
            hits += idx.prefix_content_candidates(q, 200).len();
        }
    }
    let per_query_ms = t0.elapsed().as_secs_f64() * 1000.0 / (20 * queries.len()) as f64;
    eprintln!("searchd query: {per_query_ms:.3} ms/query ({hits} candidates)");
    assert!(per_query_ms < 20.0, "query took {per_query_ms:.3} ms");

    // Live updates land in the delta, are immediately searchable, and compact cleanly.
    let parent = idx.roots[0].eid;
    let mut entry = idx.entries[(holiday[0] - 1) as usize];
    entry.parent = parent;
    entry.cstate = C_NONE;
    let fresh = idx.add_entry(entry, "Zebracorn_Holiday.txt", true);
    assert!(idx.prefix_name_candidates("zebracorn", 10).contains(&fresh));
    assert_eq!(idx.children_of(parent).last().copied(), Some(fresh));
    idx.mark_dead(holiday[1]);
    let before = idx.prefix_name_candidates("holiday", 100_000).len();
    idx.name_postings.compact(|eid| idx.entries[(eid - 1) as usize].alive);
    assert_eq!(idx.prefix_name_candidates("holiday", 100_000).len(), before);
    assert!(idx.prefix_name_candidates("zebracorn", 10).contains(&fresh));
}

#[test]
fn test_snapshot_roundtrip_keeps_compact_index_identical() {
    let idx = synthetic_index(20_000);
    let dir = std::env::temp_dir().join(format!("thanksos-rust-lab-idx-rt-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let db = dir.join("index.db");
    idx.save_to_disk(&db).unwrap();
    let back = SearchIndex::load_from_disk(&db).unwrap();
    assert_eq!(back.live_entries, idx.live_entries);
    assert_eq!(back.content_docs, idx.content_docs);
    assert_eq!(back.name_postings.len(), idx.name_postings.len());
    assert_eq!(back.content_postings.len(), idx.content_postings.len());
    for q in ["holiday", "img", "report", "fin"] {
        assert_eq!(back.prefix_name_candidates(q, 5000), idx.prefix_name_candidates(q, 5000));
        assert_eq!(
            back.prefix_content_candidates(q, 5000),
            idx.prefix_content_candidates(q, 5000)
        );
    }
    for eid in [2u32, 777, 19_999] {
        assert_eq!(back.entry_path(eid), idx.entry_path(eid));
        assert_eq!(back.children_of(eid), idx.children_of(eid));
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_dynamic_upsert_honors_nosearch_cachedir_tag_and_depth_limit() {
    let dir = std::env::temp_dir().join(format!(
        "thanksos-searchd-dyn-limits-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let cfg = SearchConfig {
        locations: vec![dir.to_string_lossy().into_owned()],
        content_skip_private: false,
        ..SearchConfig::default()
    };
    let spaths = SearchPaths::resolve();
    let excluder = Excluder::from_config(&cfg, &spaths);

    let mut idx = SearchIndex::new();
    idx.full_build(&cfg, &excluder);

    // Dynamically added folder containing .nosearch must NOT index its children.
    let ns_dir = dir.join("dyn_nosearch");
    fs::create_dir_all(ns_dir.join("nested")).unwrap();
    fs::write(ns_dir.join(".nosearch"), "").unwrap();
    fs::write(ns_dir.join("secret_nosearch_token.txt"), "x").unwrap();
    fs::write(ns_dir.join("nested/deep_nosearch_token.txt"), "x").unwrap();
    assert!(idx.upsert_path(&ns_dir, &cfg, &excluder).is_none());
    assert!(idx.prefix_name_candidates("secret_nosearch_token", 5).is_empty());
    assert!(idx.prefix_name_candidates("deep_nosearch_token", 5).is_empty());

    // Dynamically added folder containing CACHEDIR.TAG must NOT index its children.
    let cd_dir = dir.join("dyn_cachedir");
    fs::create_dir_all(&cd_dir).unwrap();
    fs::write(cd_dir.join("CACHEDIR.TAG"), "Signature").unwrap();
    fs::write(cd_dir.join("should_skip_cachedir_dyn.txt"), "x").unwrap();
    assert!(idx.upsert_path(&cd_dir, &cfg, &excluder).is_none());
    assert!(idx.prefix_name_candidates("should_skip_cachedir_dyn", 5).is_empty());

    // Dynamic subtree walk must stop at MAX_WALK_DEPTH.
    let deep_base = dir.join("dyn_deep");
    let mut cur = deep_base.clone();
    for d in 0..(MAX_WALK_DEPTH + 10) {
        cur = cur.join(format!("lvl_{d}"));
    }
    fs::create_dir_all(&cur).unwrap();
    fs::write(cur.join("beyond_depth_cap_file.txt"), "x").unwrap();
    let _ = idx.upsert_path(&deep_base, &cfg, &excluder);
    assert!(idx.prefix_name_candidates("beyond_depth_cap_file", 5).is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_flat_folder_over_50k_skips_content_and_caps_runaway() {
    let dir = std::env::temp_dir().join(format!(
        "thanksos-searchd-flat-cap-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    let small = dir.join("small");
    let huge = dir.join("huge");
    fs::create_dir_all(&small).unwrap();
    fs::create_dir_all(&huge).unwrap();

    fs::write(small.join("normal_doc.txt"), "uniquecontentsmallword").unwrap();
    for i in 0..=MAX_FLAT_FOLDER_CONTENT_FILES {
        let p = huge.join(format!("dump_{i:05}.txt"));
        if i == 0 {
            fs::write(&p, "uniquecontenthugeword").unwrap();
        } else {
            File::create(&p).unwrap();
        }
    }
    File::create(huge.join("uniquehugeflatfile.txt")).unwrap();

    let cfg = SearchConfig {
        locations: vec![dir.to_string_lossy().into_owned()],
        content_skip_private: false,
        ..SearchConfig::default()
    };
    let spaths = SearchPaths::resolve();
    let excluder = Excluder::from_config(&cfg, &spaths);

    let full_bounded = read_dir_bounded(
        &huge,
        &cfg,
        MAX_FLAT_FOLDER_CONTENT_FILES,
        MAX_FLAT_FOLDER_ENTRIES,
    )
    .unwrap();
    assert!(!full_bounded.marked);
    assert!(full_bounded.skip_content);
    assert_eq!(full_bounded.entries.len(), MAX_FLAT_FOLDER_CONTENT_FILES + 2);

    let capped = read_dir_bounded(&huge, &cfg, 50, 100).unwrap();
    assert!(capped.marked);
    assert!(capped.skip_content);
    assert!(capped.entries.is_empty());

    let mut idx = SearchIndex::new();
    idx.full_build(&cfg, &excluder);

    // Normal small folder gets full content indexed; mid-large flat folder (>2.5k, <=15k)
    // keeps filenames searchable while skipping full-content indexing (and dynamic upserts inherit it).
    assert!(!idx.prefix_content_candidates("uniquecontentsmallword", 5).is_empty());
    assert!(idx.prefix_content_candidates("uniquecontenthugeword", 5).is_empty());
    assert!(!idx.prefix_name_candidates("uniquehugeflatfile", 5).is_empty());

    let late = huge.join("lateupsertflatfile.txt");
    fs::write(&late, "uniquecontentlatehugeword").unwrap();
    let _ = idx.upsert_path(&late, &cfg, &excluder);
    assert!(!idx.prefix_name_candidates("lateupsertflatfile", 5).is_empty());
    assert!(idx.prefix_content_candidates("uniquecontentlatehugeword", 5).is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_runaway_bomb_global_cap_and_stop_flag_abort() {
    let dir = std::env::temp_dir().join(format!(
        "thanksos-searchd-bomb-guard-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    let bomb = dir.join("nested_bomb");
    for sub in 0..8 {
        let sd = bomb.join(format!("s{sub}"));
        fs::create_dir_all(&sd).unwrap();
        for f in 0..20 {
            File::create(sd.join(format!("item_{sub}_{f}.txt"))).unwrap();
        }
    }
    let cfg = SearchConfig {
        locations: vec![dir.to_string_lossy().into_owned()],
        content_enabled: false,
        ..SearchConfig::default()
    };
    let spaths = SearchPaths::resolve();
    let excluder = Excluder::from_config(&cfg, &spaths);

    // 1. Global entry cap stops nested directory bombs cleanly.
    let mut idx = SearchIndex::new();
    idx.build_internal(&cfg, &excluder, None, None, None, 40);
    assert!(idx.entries.len() <= 40, "entries={} exceeded cap", idx.entries.len());
    assert!(idx.entries.len() >= 10);

    // 2. Pre-set STOP_FLAG aborts immediately with zero entries walked.
    let stop = AtomicBool::new(true);
    let mut idx_aborted = SearchIndex::new();
    idx_aborted.build_internal(&cfg, &excluder, None, None, Some(&stop), MAX_TOTAL_ENTRIES);
    assert_eq!(idx_aborted.entries.len(), 0);

    let _ = fs::remove_dir_all(&dir);
}
