// Tests moved from src/model.rs (module `tests`). Compiled only in test builds.
use super::*;
use thanksos_archive_core::budget::Declared;
use thanksos_archive_core::job::ListEntry;

fn entry(name: &str, size: u64, is_dir: bool) -> ListEntry {
    ListEntry { name: name.into(), size, is_dir, mtime: 1_700_000_000, ..Default::default() }
}

fn listing(entries: Vec<ListEntry>) -> Listing {
    Listing { format: ArchiveFormat::TarZst, entries, declared: Declared::default() }
}

#[test]
fn tree_makes_up_parents_and_leaves_out_unsafe_names() {
    let l = listing(vec![
        entry("src/ui/main.rs", 100, false),
        entry("src/", 0, true),
        entry("README", 10, false),
        entry("../evil", 5, false),
        entry("/etc/passwd", 5, false),
        entry("Звіт_2026/їжак ґанок є.txt", 7, false),
    ]);
    let t = Tree::build(&l, "a.tar.zst", 50);
    assert_eq!(t.rejected, 2);
    assert_eq!(t.files, 3);
    assert_eq!(t.folders, 3);
    assert_eq!(t.total, 117);
    let names: Vec<&str> = t.nodes[ROOT].children.iter().map(|&i| t.nodes[i].name.as_str()).collect();
    assert_eq!(names, ["src", "Звіт_2026", "README"], "folders first, then files");
    let src = t.nodes[ROOT].children[0];
    let ui = t.nodes[src].children[0];
    assert_eq!(t.breadcrumb(ui), "a.tar.zst \u{203a} src \u{203a} ui");
    assert_eq!(t.depth(ui), 2);
    assert_eq!(t.ancestors(ui), vec![src, ROOT]);
    assert!(t.has_subfolders(src));
    assert_eq!(t.visible(ROOT, "ЗВІТ"), vec![t.nodes[ROOT].children[1]]);
    assert_eq!(t.visible(ROOT, "").len(), 3);
    let rows = t.tree_rows(&|i| i == ROOT);
    assert_eq!(rows.len(), 3, "root and its two folders");
    let all = t.tree_rows(&|_| true);
    assert_eq!(all.len(), 4);
    let text = headless_text(&t);
    assert!(text.contains("Звіт_2026/їжак ґанок є.txt\t"));
    assert!(text.contains("src/ui/main.rs"));
    assert!(!text.contains("evil"));
}

#[test]
fn duplicates_merge_and_controls_are_replaced() {
    let l = listing(vec![entry("a.txt", 1, false), entry("a.txt", 9, false), entry("b\x1b[2J.txt", 1, false), entry("a.txt/x", 1, false)]);
    let t = Tree::build(&l, "x.zip", 5);
    assert_eq!(t.files, 2, "the second a.txt replaces the first");
    assert_eq!(t.rejected, 1, "nothing can live below a file");
    let a = t.nodes.iter().find(|n| n.name == "a.txt").unwrap();
    assert_eq!(a.size, 9);
    assert!(t.nodes.iter().any(|n| n.name == "b_[2J.txt"));
}

#[ignore = "locale pack cut"]
#[test]
fn completion_and_errors_read_right_in_both_languages() {
    assert_eq!(extracted_line_in("en", 1, "/tmp/a"), "1 file extracted to /tmp/a");
    assert_eq!(extracted_line_in("en", 12, "/tmp/a"), "12 files extracted to /tmp/a");
    assert_eq!(extracted_line_in("uk", 12, "/tmp/a"), "Видобуто файлів: 12. Тека: /tmp/a");
    let free = "Not enough free space: 1.5 GB needed, 300 MB free.";
    assert_eq!(localize_error_in("uk", free), "Недостатньо вільного місця: потрібно 1,5 ГБ, вільно 300 МБ.");
    assert_eq!(localize_error_in("en", free), free);
    assert_eq!(
        localize_error_in("uk", &format!("x.zip: {free}")),
        "x.zip: Недостатньо вільного місця: потрібно 1,5 ГБ, вільно 300 МБ.",
        "a prefix stays"
    );
    assert_eq!(localize_error_in("uk", "Not enough free space: 12 B needed, 0 B free."), "Недостатньо вільного місця: потрібно 12 Б, вільно 0 Б.");
    assert_eq!(localize_error_in("uk", "it is a named pipe, not a file"), "це іменований канал, а не файл");
    assert_eq!(localize_error_in("uk", "something else"), "something else");
}

#[ignore = "locale pack cut"]
#[test]
fn savings_are_sane_at_every_extreme() {
    // The report's numbers: a 10-byte file in a 25 KB archive, a big header, a bomb.
    assert_eq!(savings_percent(10, 25_600), Some(0));
    assert_eq!(savings_text_in("en", 10, 25_600).as_deref(), Some("no space saved"));
    assert_eq!(savings_text_in("uk", 10, 25_600).as_deref(), Some("без економії місця"));
    assert_eq!(savings_text_in("en", 1000, 1000).as_deref(), Some("no space saved"), "stored");
    assert_eq!(savings_text_in("en", 1000, 250).as_deref(), Some("saves 75%"));
    assert_eq!(savings_text_in("uk", 1000, 250).as_deref(), Some("економія 75%"));
    assert_eq!(savings_text_in("en", 1 << 30, 1 << 20).as_deref(), Some("saves >99%"), "a bomb is never 100%");
    assert_eq!(savings_text_in("en", 100_000, 99_999).as_deref(), Some("saves <1%"), "a tiny saving is never 0%");
    assert_eq!(savings_text_in("en", 1000, 994).as_deref(), Some("saves 1%"));
    assert_eq!(savings_text_in("en", 1000, 11).as_deref(), Some("saves 99%"));
    assert_eq!(savings_text_in("en", 0, 250), None, "unknown unpacked size");
    assert_eq!(savings_text_in("en", 0, 0), None);
    assert_eq!(savings_percent(u64::MAX, 1), Some(99));
    assert_eq!(savings_percent(u64::MAX, u64::MAX), Some(0));
}

#[ignore = "locale pack cut"]
#[test]
fn sizes_ratio_and_status() {
    if i18n::current_locale() == "uk" {
        return;
    }
    assert_eq!(format_size(0), "0 B");
    assert_eq!(format_size(1023), "1023 B");
    assert_eq!(format_size(1536), "1.5 KB");
    assert_eq!(format_size(150 * 1024 * 1024), "150 MB");
    let t = Tree::build(&listing(vec![entry("a", 4096, false), entry("b", 4096, false)]), "x.tar.zst", 2048);
    assert_eq!(status_line(&t), "2 files \u{b7} 8.0 KB \u{2192} 2.0 KB (saves 75%) \u{b7} tar.zst");
    assert_eq!(rejected_line(0), "");
    assert_eq!(rejected_line(3), "3 unsafe entries left out");
    assert_eq!(rejected_line_in("uk", 1), "Пропущено небезпечних записів: 1");
    assert_eq!(rejected_line_in("uk", 0), "");
    assert_eq!(uk_files(1), "файл");
    assert_eq!(uk_files(3), "файли");
    assert_eq!(uk_files(12), "файлів");
    assert_eq!(uk_files(21), "файл");
    assert_eq!(format_mtime(0), "");
    assert_eq!(format_mtime(1_700_000_000).len(), 16);
}
