// Tests moved from src/catalog.rs (module `localized_name_tests`). Compiled only in test builds.
use super::*;

fn parse_in(file: &str, id: &str, locale: &str) -> DesktopApp {
    parse_desktop_entry_in(
        file,
        Path::new("/nonexistent/app.desktop"),
        id.to_string(),
        true,
        locale,
    )
    .expect("entry parses")
}

const EXPLORER: &str = "[Desktop Entry]\nType=Application\nName=File Explorer\n\
    GenericName=File Explorer\nComment=Browse files, folders and drives\n\
    Exec=thanksos-explorer %U\nIcon=folder\n";

#[test]
#[ignore = "uk locale test (not available in this VM)"]
fn builtin_app_without_name_uk_is_shown_in_ukrainian() {
    let app = parse_in(EXPLORER, "thanksos-explorer.desktop", "uk");
    assert_eq!(app.name, "Провідник");
    assert_eq!(app.name_en, "File Explorer");
    assert_eq!(app.generic, "Провідник");
    // Untranslated strings stay searchable.
    assert!(app.search_alt.contains("File Explorer"), "{:?}", app.search_alt);
    for (file, id, en) in [
        ("Name=Calculator\nExec=thanksos-calc\n", "thanksos-calc.desktop", "Calculator"),
        ("Name=Settings\nExec=thanksos-settings\n", "thanksos-settings.desktop", "Settings"),
        ("Name=Task Manager\nExec=thanksos-taskmgr\n", "thanksos-taskmgr.desktop", "Task Manager"),
        // Matched by command when the id isn't ours.
        ("Name=Notepad\nExec=/usr/bin/thanksos-notepad %F\n", "notes.desktop", "Notepad"),
        ("Name=Calculator\nExec=calc\n", "io.github.thanksos.Calc.desktop", "Calculator"),
    ] {
        let app = parse_in(&format!("[Desktop Entry]\nType=Application\n{file}"), id, "uk");
        assert_ne!(app.name, en, "{id} stays English under Ukrainian");
        assert_eq!(app.name, i18n::tr_locale("uk", en));
        assert_eq!(app.name_en, en);
    }
}

#[test]
fn name_uk_in_the_file_wins_and_third_party_apps_are_left_alone() {
    let with_uk = format!("{EXPLORER}Name[uk]=Мій провідник\nComment[uk]=Файли\n");
    let app = parse_in(&with_uk, "thanksos-explorer.desktop", "uk");
    assert_eq!(app.name, "Мій провідник");
    assert_eq!(app.comment, "Файли");
    assert!(app.search_alt.contains("Browse files"));

    // A third-party app named like one of ours keeps its own (English) name...
    let other = "[Desktop Entry]\nType=Application\nName=Settings\nExec=othersettings\n";
    let app = parse_in(other, "org.example.Settings.desktop", "uk");
    assert_eq!(app.name, "Settings");
    assert!(app.search_alt.is_empty());
    // ...unless it ships its own translation.
    let app = parse_in(
        &format!("{other}Name[uk_UA]=Налаштування прикладу\n"),
        "org.example.Settings.desktop",
        "uk",
    );
    assert_eq!(app.name, "Налаштування прикладу");
}

#[test]
fn english_ui_keeps_english_names() {
    let with_uk = format!("{EXPLORER}Name[uk]=Мій провідник\n");
    let app = parse_in(&with_uk, "thanksos-explorer.desktop", "en");
    assert_eq!(app.name, "File Explorer");
    assert_eq!(app.name_en, "File Explorer");
    assert!(app.search_alt.is_empty());
}

#[test]
fn locale_keys_follow_xdg_matching_order() {
    assert_eq!(desktop_locale_keys("uk"), vec!["uk"]);
    assert_eq!(desktop_locale_keys("pt-BR"), vec!["pt_BR", "pt"]);
    assert_eq!(desktop_locale_keys("zh-Hans"), vec!["zh_CN", "zh"]);
    let file = "[Desktop Entry]\nType=Application\nName=Viewer\nExec=viewer\n\
        Name[pt_BR@x]=ignored-mod\nName[pt]=Visualizador PT\nName[pt_BR]=Visualizador BR\n";
    assert_eq!(parse_in(file, "viewer.desktop", "pt-BR").name, "Visualizador BR");
    assert_eq!(parse_in(file, "viewer.desktop", "pt").name, "Visualizador PT");
    assert_eq!(parse_in(file, "viewer.desktop", "de").name, "Viewer");
}

#[test]
fn desktop_action_names_are_translated_too() {
    let file = "[Desktop Entry]\nType=Application\nName=Viewer\nExec=viewer\nActions=new;\n\
        [Desktop Action new]\nName=New window\nName[uk]=Нове вікно перегляду\nExec=viewer --new\n";
    let app = parse_in(file, "viewer.desktop", "uk");
    assert_eq!(app.actions[0].name, "Нове вікно перегляду");
    let app = parse_in(file, "viewer.desktop", "en");
    assert_eq!(app.actions[0].name, "New window");
}

#[test]
#[ignore = "uk locale test (not available in this VM)"]
fn search_matches_both_names_and_shows_the_translated_one() {
    let apps = vec![
        parse_in(EXPLORER, "thanksos-explorer.desktop", "uk"),
        parse_in(
            "[Desktop Entry]\nType=Application\nName=Calculator\nExec=thanksos-calc\n",
            "thanksos-calc.desktop",
            "uk",
        ),
    ];
    for q in ["провід", "Провідник", "file explorer", "explorer"] {
        let hits = local_search(&apps, &[], q, 10);
        let first = hits.iter().find(|h| h.kind == "app").unwrap_or_else(|| panic!("{q}"));
        assert_eq!(first.title, "Провідник", "query {q:?}");
        assert_eq!(first.path_or_id, "thanksos-explorer.desktop");
    }
    let hits = local_search(&apps, &[], "calculator", 10);
    assert_eq!(hits.iter().find(|h| h.kind == "app").unwrap().title, "Калькулятор");

    // Indexer hits carry the untranslated name; the menu shows its own.
    let mut sd = vec![SearchHit {
        kind: "app".into(),
        group: "Programs".into(),
        title: "File Explorer".into(),
        subtitle: String::new(),
        path_or_id: "thanksos-explorer.desktop".into(),
        icon: String::new(),
        argv: Vec::new(),
        terminal: false,
        searchd_key: String::new(),
        from_searchd: true,
    }];
    localize_app_hits(&mut sd, &apps);
    assert_eq!(sd[0].title, "Провідник");
}

#[test]
fn ukrainian_names_sort_in_alphabet_order() {
    let mut names = vec!["Їжак", "Яблуко", "Ґанок", "Дім", "Інструменти", "Гра", "Єнот", "Жук", "Calc", "Йод"];
    names.sort_by_key(|n| name_sort_key(n));
    assert_eq!(
        names,
        vec!["Calc", "Гра", "Ґанок", "Дім", "Єнот", "Жук", "Інструменти", "Їжак", "Йод", "Яблуко"]
    );
    // Case-insensitive.
    assert_eq!(name_sort_key("ПРОВІДНИК"), name_sort_key("провідник"));
}
