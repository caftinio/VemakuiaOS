// Tests moved from src/ui.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::sync::Mutex;

static LOCALE_LOCK: Mutex<()> = Mutex::new(());

struct LocaleRestore(&'static str);
impl Drop for LocaleRestore {
    fn drop(&mut self) {
        let _ = i18n::set_active_locale(self.0);
    }
}

#[test]
fn test_toolbar_all_buttons_fit_at_default_width_en_and_uk() {
    let _lock = LOCALE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _restore = LocaleRestore(i18n::current_locale());
    let lay = Layout {
        disks: Vec::new(),
        roms: Vec::new(),
        volumes: Vec::new(),
        volume_map: std::collections::HashMap::new(),
        keep: Vec::new(),
        keep_notes: std::collections::HashMap::new(),
        reboot: std::collections::HashMap::new(),
        reboot_names: std::collections::HashMap::new(),
        reboot_cmd: String::new(),
        user: String::new(),
        root_prefix: String::new(),
        proc_dir: std::path::PathBuf::new(),
    };
    let mut text = TextEngine::new(None).expect("TextEngine init");
    let pal = Palette::dark_with_accent((56, 189, 248));

    for loc in ["en", "uk"] {
        let _ = i18n::set_active_locale(loc);
        for scale in [1.0f32, 2.0f32] {
            let w = (1100.0 * scale).round() as u32;
            let h = (680.0 * scale).round() as u32;
            let mut surf = ShmSurface::new_offscreen(w, h);
            let mut ui = UiState::default();
            let hits = render_main_window(&mut surf, &mut text, &lay, &mut ui, scale, &pal);

            let expected_ids = [
                ToolId::Refresh,
                ToolId::Open,
                ToolId::Resize,
                ToolId::ChangeLetter,
                ToolId::MountToggle,
                ToolId::AutoMount,
                ToolId::Format,
                ToolId::NewVolume,
                ToolId::Properties,
                ToolId::WriteIso,
            ];
            assert_eq!(
                hits.tool_rects.len(),
                expected_ids.len(),
                "locale={loc} scale={scale}: expected all {} toolbar pills to fit at 1100 lpx, got {}",
                expected_ids.len(),
                hits.tool_rects.len()
            );
            for id in expected_ids {
                assert!(
                    hits.tool_rects.iter().any(|b| b.id == id),
                    "locale={loc} scale={scale}: missing toolbar button {id:?}"
                );
            }
            let ref_r = hits
                .tool_rects
                .iter()
                .find(|b| b.id == ToolId::Refresh)
                .unwrap()
                .rect;
            for btn in hits.tool_rects.iter().filter(|b| b.id != ToolId::Refresh) {
                assert!(
                    btn.rect.right() <= ref_r.x - px(10, scale),
                    "locale={loc} scale={scale}: button {:?} right={} overlaps Refresh x={}",
                    btn.id,
                    btn.rect.right(),
                    ref_r.x
                );
            }
        }
    }
}

#[test]
fn test_file_system_column_default_width_fits_uk_header() {
    let _lock = LOCALE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _restore = LocaleRestore(i18n::current_locale());
    assert_eq!(VOL_COL_DEFAULT_W[3], 136);
    let _ = i18n::set_active_locale("uk");
    let mut text = TextEngine::new(None).expect("TextEngine init");
    let hdr = vol_col_label(VOL_COL_NAMES[3]);
    assert_eq!(hdr, "Файлова система");
    let tw_200 = text
        .layout_line(hdr, 12.0, 2.0, FontRole::UiBold)
        .width_phys;
    assert!(
        tw_200 + px(16, 2.0) <= px(VOL_COL_DEFAULT_W[3], 2.0),
        "UK File System header width ({tw_200} + 32) must fit in {}px",
        px(VOL_COL_DEFAULT_W[3], 2.0)
    );
}
