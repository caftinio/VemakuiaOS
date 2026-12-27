// Tests moved from src/archive_text.rs (module `tests`). Compiled only in test builds.
use super::*;

/// The four letters Russian has and Ukrainian lacks, in either case (written as escapes so
/// this file passes its own check).
pub(crate) fn has_russian_letters(s: &str) -> bool {
    s.chars().any(|c| matches!(c, '\u{44b}' | '\u{42b}' | '\u{44d}' | '\u{42d}' | '\u{451}' | '\u{401}' | '\u{44a}' | '\u{42a}'))
}

#[ignore = "locale pack cut"]
#[test]
fn archive_text_tables_are_ukrainian() {
    for (en, u) in EXACT.iter().chain(TEMPLATES).chain(MENU) {
        assert!(!has_russian_letters(u), "{u}");
        assert_ne!(en, u, "{en}");
        assert!(u.chars().any(|c| ('а'..='я').contains(&c) || "іїєґІЇЄҐ".contains(c)), "{u}");
    }
    for (en, u) in TEMPLATES {
        assert_eq!(en.matches("{}").count(), u.matches("{}").count(), "{en}");
        assert_eq!(en.matches("{m}").count(), u.matches("{m}").count(), "{en}");
    }
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/archive_text.rs"));
    assert!(!has_russian_letters(src));
}

/// Every `archive_text::tr("…")` in Explorer has Ukrainian text.
#[ignore = "locale pack cut"]
#[test]
fn archive_text_menu_labels_are_ukrainian() {
    let mut n = 0;
    for src in [include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs")), include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/dialogs_ui.rs"))] {
        for chunk in src.split("archive_text::tr(\"").skip(1) {
            let en = chunk.split('"').next().unwrap();
            let u = tr_dyn_in("uk", en);
            assert_ne!(u, en, "{en}");
            assert!(!has_russian_letters(&u), "{u}");
            n += 1;
        }
    }
    assert!(n >= 8, "{n}");
    for (en, u) in MENU {
        assert_eq!(tr_dyn_in("uk", en), *u);
        assert_eq!(tr_dyn_in("en", en), *en);
    }
}

#[ignore = "locale pack cut"]
#[test]
fn archive_text_budget_question() {
    let en = "This archive expands to 40.0 GB from 4.0 MB (10240:1). Over the limit of 20.0 GB. One file is 40.0 GB, over the limit of 8.0 GB. Packed more than 1000:1. 200000 files, over the limit of 100000. Several files share the same packed bytes.";
    let u = localize_for("uk", en);
    assert_eq!(
        u,
        "Після розпакування цей архів займе 40,0 ГБ замість 4,0 МБ (10240:1). Перевищено ліміт 20,0 ГБ. Один файл має розмір 40,0 ГБ, а ліміт 8,0 ГБ. Стиснено більш ніж 1000:1. Файлів: 200000, а ліміт 100000. Кілька файлів використовують ті самі стиснені байти."
    );
    assert_eq!(localize_for("en", en), en);
    assert_eq!(localize_for("de", en), en);
    assert_eq!(
        localize_for("uk", "This archive cannot be unpacked (zstd): Permission denied (os error 13)"),
        "Цей архів не вдається розпакувати (zstd): Доступ заборонено (помилка ОС 13)"
    );
    assert_eq!(
        localize_for("uk", "This file has unpacked to 64 MB so far from 10 B (6710886:1) and is still growing."),
        "Цей файл уже розпакувався до 64 МБ із 10 Б (6710886:1) і далі росте."
    );
}

#[ignore = "locale pack cut"]
#[test]
fn archive_text_errors_keep_names_and_capitalise() {
    assert_eq!(localize_for("uk", "the password is wrong"), "Пароль неправильний");
    assert_eq!(localize_for("uk", "the archive is damaged: docs/a.txt: more data than declared"), "Архів пошкоджено: docs/a.txt: даних більше, ніж заявлено");
    assert_eq!(localize_for("uk", "not supported: ZIP compression method 99"), "Не підтримується: метод стиснення ZIP 99");
    assert_eq!(localize_for("uk", "Фото: Звіт.txt: already exists"), "Фото: Звіт.txt: уже існує");
    assert_eq!(localize_for("uk", "/home/u/Нова тека: Permission denied (os error 13)"), "/home/u/Нова тека: Доступ заборонено (помилка ОС 13)");
    assert_eq!(localize_for("uk", "the archive worker stopped (exit status: 1)"), "Обробник архівів зупинився (exit status: 1)");
    assert_eq!(localize_for("uk", "sandbox: Operation not permitted (os error 1)"), "Ізоляція: Операцію не дозволено (помилка ОС 1)");
    assert_eq!(localize_for("uk", "3 file(s): permissions could not be set on this drive"), "Файлів: 3, права доступу на цьому диску встановити не вдалося");
    assert_eq!(
        localize_for("uk", "the name \"/etc/x\" cannot be stored: it is an absolute path"),
        "Назву \"/etc/x\" не можна зберегти: це абсолютний шлях"
    );
    // Unknown text stays as it is.
    assert_eq!(localize_for("uk", "zstd: Unknown frame descriptor"), "zstd: Unknown frame descriptor");
    // Free space and paths that are not files.
    assert_eq!(
        localize_for("uk", "Not enough free space: 1.5 GB needed, 300 MB free."),
        "Недостатньо вільного місця: потрібно 1,5 ГБ, вільно 300 МБ."
    );
    assert_eq!(localize_for("uk", "Not enough free space: 12 KB needed."), "Недостатньо вільного місця: потрібно 12 КБ.");
    assert_eq!(localize_for("uk", "/tmp/a.zip: it is a named pipe, not a file"), "/tmp/a.zip: це іменований канал, а не файл");
    assert_eq!(localize_for("uk", "it is a folder, not a file"), "Це тека, а не файл");
    assert_eq!(localize_for("uk", "the path is not valid UTF-8"), "Шлях не є коректним UTF-8");
    assert_eq!(localize_for("en", "it is a device, not a file"), "it is a device, not a file");
    assert_eq!(uk_size("12 KB"), "12 КБ");
    assert_eq!(uk_size("1.5 GB"), "1,5 ГБ");
    assert_eq!(uk_size("12 files"), "12 files");
}

/// Every error the archive core and the worker can send has Ukrainian text.
#[ignore = "locale pack cut"]
#[test]
fn archive_text_covers_every_worker_and_core_error() {
    let sources = [
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../thanksos-arcworker-rs/src/lib.rs")),
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/thanksos-archive-core/src/lib.rs")),
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/thanksos-archive-core/src/job.rs")),
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/thanksos-archive-core/src/sink.rs")),
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/thanksos-archive-core/src/tar.rs")),
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/thanksos-archive-core/src/sevenz.rs")),
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/thanksos-archive-core/src/budget.rs")),
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/thanksos-archive-core/src/client.rs")),
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/thanksos-archive-core/src/zip/read.rs")),
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/thanksos-archive-core/src/zip/write.rs")),
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/thanksos-archive-core/src/zip/mod.rs")),
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/thanksos-archive-core/src/zip/names.rs")),
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/thanksos-archive-core/src/zip/aes.rs")),
    ];
    let mut seen = 0;
    let mut missing = Vec::new();
    for src in sources {
        let src = src.split("#[cfg(test)]\n#[path = ").next().unwrap_or(src);
        for marker in ["Error::Refused(", "Error::Damaged(", "Error::Unsupported(", "return Err(\"", "refuse(\""] {
            for (at, _) in src.match_indices(marker) {
                let after = &src[at + marker.len()..];
                // `format!(` and the literal may each start on a line of their own.
                let after = after.trim_start();
                let after = after.strip_prefix("format!(").map_or(after, str::trim_start);
                let Some(body) = after.strip_prefix('"').or_else(|| marker.ends_with('"').then_some(after)) else {
                    continue;
                };
                let Some(lit) = rust_literal(body) else { continue };
                if lit.is_empty() || lit.contains('\n') {
                    continue;
                }
                // Fill placeholders with a name.
                let sample = fill_braces(&lit, "x1");
                seen += 1;
                let mut msg = sample.clone();
                if marker == "Error::Damaged(" {
                    msg = format!("the archive is damaged: {sample}");
                } else if marker == "Error::Unsupported(" {
                    msg = format!("not supported: {sample}");
                }
                let u = localize_for("uk", &msg);
                let only_ascii = u.is_ascii();
                let tail_ok = !matches!(marker, "Error::Damaged(" | "Error::Unsupported(") || uk(&sample) != sample || sample == "x1: x1";
                if only_ascii || !tail_ok {
                    missing.push(msg);
                }
            }
        }
    }
    assert!(seen > 50, "found {seen} messages");
    assert!(missing.is_empty(), "no Ukrainian text for: {missing:#?}");
}

/// The sentences for a path that is not a file, the worker client's path errors and
/// Explorer's own free-space refusal have Ukrainian text.
#[test]
fn archive_text_covers_not_a_file_and_free_space() {
    let core = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/thanksos-archive-core/src/lib.rs"));
    let body = core.split("fn not_regular_text(").nth(1).expect("not_regular_text").split("\n}\n").next().unwrap();
    let client = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/thanksos-archive-core/src/client.rs"));
    let paths = client.split("fn path_str(").nth(1).expect("path_str").split("\n}\n").next().unwrap();
    let mut seen = 0;
    for src in [body, paths] {
        for lit in src.split('"').skip(1).step_by(2) {
            if lit.contains(' ') {
                seen += 1;
                assert!(!localize_for("uk", lit).is_ascii(), "no Ukrainian text for {lit:?}");
            }
        }
    }
    assert_eq!(seen, 7);
    let own = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/archive_fs.rs"));
    let lit = own.split("Err(format!(\"Not enough free space").nth(1).expect("free-space error").split('"').next().unwrap();
    let msg = fill_braces(&format!("Not enough free space{lit}"), "4 GB");
    assert_eq!(localize_for("uk", &msg), "Недостатньо вільного місця: потрібно 4 ГБ.");
}

/// The body of a string literal that starts right after its opening quote.
fn rust_literal(body: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    None
}

/// `{rel}: {e}` -> `x1: x1`; `{s:?}` and `{}` alike.
fn fill_braces(lit: &str, with: &str) -> String {
    let mut out = String::new();
    let mut rest = lit;
    while let Some(at) = rest.find('{') {
        out.push_str(&rest[..at]);
        match rest[at..].find('}') {
            Some(end) => {
                out.push_str(with);
                rest = &rest[at + end + 1..];
            }
            None => {
                rest = &rest[at..];
                break;
            }
        }
    }
    out.push_str(rest);
    out
}
