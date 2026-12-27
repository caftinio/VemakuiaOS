// Tests moved from src/i18n/packs.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::sync::Mutex;

static ENV_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn test_external_pack_raw_and_zstd_lookup_and_normalization() {
    let _g = ENV_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join(format!("thanksos-pack-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let entries = [
        ("Display language", "لغة العرض"),
        ("Language & input", "اللغة والإدخال"),
        ("Search...", "بحث..."),
    ];
    let raw_bytes = encode_raw_pack(&entries);
    std::fs::write(dir.join("ar.thanksoslang"), &raw_bytes).unwrap();

    // Also test a real Zstd-compressed pack if python/zstd is available (or verify raw).
    let is_entries = [
        ("Display language", "Tungumál viðmóts"),
        ("Language & input", "Tungumál og innsláttur"),
    ];
    let is_raw = encode_raw_pack(&is_entries);
    let is_payload = &is_raw[8..];
    let zstd_ok = std::process::Command::new("zstd")
        .args(["-q", "-19", "-c"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            child.stdin.take().unwrap().write_all(is_payload)?;
            child.wait_with_output()
        });
    if let Ok(out) = zstd_ok {
        if out.status.success() && !out.stdout.is_empty() {
            let mut zpack = Vec::with_capacity(12 + out.stdout.len());
            zpack.extend_from_slice(MAGIC_ZSTD);
            zpack.extend_from_slice(&(is_payload.len() as u32).to_le_bytes());
            zpack.extend_from_slice(&out.stdout);
            std::fs::write(dir.join("is.thanksoslang"), &zpack).unwrap();
        } else {
            std::fs::write(dir.join("is.thanksoslang"), &is_raw).unwrap();
        }
    } else {
        std::fs::write(dir.join("is.thanksoslang"), &is_raw).unwrap();
    }

    // Blocked Russian pack must be ignored even if dropped on disk.
    std::fs::write(dir.join("ru.thanksoslang"), &raw_bytes).unwrap();

    unsafe {
        std::env::set_var(PACKS_ENV, &dir);
    }
    clear_missing_pack_cache();

    assert!(has_external_pack("ar"));
    assert!(has_external_pack("is"));
    assert!(!has_external_pack("ru"));

    let list = installed_external_packs();
    assert!(list.contains(&"ar".to_string()));
    assert!(list.contains(&"is".to_string()));
    assert!(!list.contains(&"ru".to_string()));

    assert_eq!(lookup("ar", "Display language"), Some("لغة العرض"));
    // Ellipsis normalization (`…` <-> `...`) works on external packs too!
    assert_eq!(lookup("ar", "Search…"), Some("بحث..."));
    assert_eq!(lookup("is", "Display language"), Some("Tungumál viðmóts"));
    assert_eq!(lookup("is", "Language & input"), Some("Tungumál og innsláttur"));

    unsafe {
        std::env::remove_var(PACKS_ENV);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_repo_locale_packs_valid_clean_and_synced() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/locales");
    if !dir.is_dir() {
        return;
    }
    let mut count = 0usize;
    for ent in std::fs::read_dir(&dir).unwrap().flatten() {
        let p = ent.path();
        if p.extension().and_then(|e| e.to_str()) != Some("thanksoslang") {
            continue;
        }
        let raw = std::fs::read(&p).unwrap();
        assert!(
            validate_pack_bytes(&raw),
            "invalid .thanksoslang pack: {}",
            p.display()
        );
        let payload = if &raw[0..8] == MAGIC_ZSTD {
            let expected = u32::from_le_bytes(raw[8..12].try_into().unwrap()) as usize;
            zstd_decompress(&raw[12..], expected).unwrap()
        } else {
            raw[8..].to_vec()
        };
        let spans = validate_payload(&payload).unwrap();
        let expected_total = super::super::phrases::PHRASE_COUNT + super::super::phrases_ext::EXT_PHRASE_COUNT;
        assert_eq!(
            spans.len(),
            expected_total,
            "pack {} out of sync with PHRASES+EXT_PHRASES",
            p.display()
        );
        let mut has_download = false;
        let mut has_scanning = false;
        for ((es, ee), _) in spans {
            let k = std::str::from_utf8(&payload[es..ee]).unwrap();
            assert_ne!(k, "Russia - Ruble", "Russia - Ruble leaked into {}", p.display());
            assert!(!k.contains("pl: "), "corrupt key leaked into {}: {k:?}", p.display());
            if k == "Download pack (~330 KB)" {
                has_download = true;
            } else if k == "Scanning disks…" {
                has_scanning = true;
            }
        }
        assert!(has_download && has_scanning, "missing synced keys in {}", p.display());
        count += 1;
    }
    assert_eq!(count, 33, "expected 33 external locale packs");
}
