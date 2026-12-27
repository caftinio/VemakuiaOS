// Tests moved from src/ui_main.rs (module `tests`). Compiled only in test builds.
use super::*;

use crate::i18n::TEST_LOCALE_LOCK as LOCALE_LOCK;

struct LocaleReset(String);
impl Drop for LocaleReset {
    fn drop(&mut self) {
        let _ = thanksos_common_rs::i18n::set_active_locale(&self.0);
    }
}

fn fake_state(tab: usize) -> AppState {
    AppState {
        active_tab: tab,
        theme_setting: "dark".into(),
        import_all: true,
        gate: None,
        helper_installed: true,
        info: ComputerInfo {
            static_name: "thanksos-workstation".into(),
            kernel_name: "thanksos-workstation".into(),
            pending: true,
            workgroup: Some("WORKGROUP".into()),
            tidy: true,
            old_name: "old-box".into(),
            base: "abc".into(),
        },
        pretty0: "Studio".into(),
        pretty_err: None,
        desc_in: TextInputState::new("Studio", 64),
        desc_focused: false,
        has_devmgr: true,
        restore_st: Some(json!({
            "protection": true,
            "points": 3,
            "used_bytes": 1_073_741_824u64,
            "helper": { "installed": true },
        })),
        prot_rows: vec![ProtRow::Restore(json!({
            "protection": true,
            "points": 3,
            "used_bytes": 1_073_741_824u64,
            "helper": { "installed": true },
        }))],
        prot_tbl: TableState {
            selected: Some(0),
            ..TableState::default()
        },
        remote_st: RemoteState::default(),
        ssh_job: None,
        ssh_note: None,
        ssh_connect: None,
        ssh_copied: false,
        remote_refresh: None,
        remote_again: false,
        hovered_tab: None,
        hovered_id: None,
        restart_needed: false,
    }
}

#[ignore = "locale pack cut"]
#[test]
fn ukrainian_all_tabs_render_cleanly_without_overlap() {
    let _guard = LOCALE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let prev = thanksos_common_rs::i18n::active_locale();
    let _reset = LocaleReset(prev);

    let scale = 2.0f32;
    let w = spx(500, scale);
    let h = spx(568, scale);
    let mut text = TextEngine::new(None).expect("TextEngine");
    let mut icons = IconLoader::new();
    let pal = Palette::for_mode(ThemeMode::Dark, "#000000");

    for tab in 0..5 {
        let _ = thanksos_common_rs::i18n::set_active_locale("en");
        let mut surf_en = ShmSurface::new_offscreen(w as u32, h as u32);
        let mut hits_en = MainHits::default();
        let st_en = fake_state(tab);
        paint_main(&mut surf_en, &mut text, &mut icons, &st_en, w, h, scale, &pal, &mut hits_en);

        let _ = thanksos_common_rs::i18n::set_active_locale("uk");
        let mut surf_uk = ShmSurface::new_offscreen(w as u32, h as u32);
        let mut hits_uk = MainHits::default();
        let st_uk = fake_state(tab);
        paint_main(&mut surf_uk, &mut text, &mut icons, &st_uk, w, h, scale, &pal, &mut hits_uk);

        assert_eq!(hits_uk.tabs.len(), 5);
        for win in hits_uk.tabs.windows(2) {
            assert!(win[0].x + win[0].w <= win[1].x, "tabs overlapped on tab {tab}");
        }
        assert!(hits_uk.btn_ok.x + hits_uk.btn_ok.w <= hits_uk.btn_cancel.x);
        assert!(hits_uk.btn_cancel.x + hits_uk.btn_cancel.w <= hits_uk.btn_apply.x);
        assert_ne!(surf_en.pixels(), surf_uk.pixels(), "tab {tab} rendered identically in en and uk");
    }
    assert_eq!(i18n::tr("System Properties"), "Властивості системи");
    assert!(i18n::restore_detail_tr(&json!({
        "protection": true,
        "points": 2,
        "used_bytes": 2048u64,
        "helper": { "installed": true },
    })).contains("точки відновлення"));
}

/// The SSH card of the Remote tab in English and Ukrainian at 100-200 %: the checkbox text
/// ends before "Services...", every status line the card can show fits its row in full, and
/// "Connect:" leaves room for the command.
#[ignore = "locale pack cut"]
#[test]
fn ssh_card_texts_fit_at_every_scale_in_both_languages() {
    use remote_ssh::{AccessStage, FirewallMode, SshPortState};
    let _guard = LOCALE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _reset = LocaleReset(thanksos_common_rs::i18n::active_locale());
    let mut text = TextEngine::new(None).expect("TextEngine");
    let mut icons = IconLoader::new();
    let pal = Palette::for_mode(ThemeMode::Dark, "#000000");
    let mut over = Vec::new();
    for &scale in &[1.0f32, 1.25, 1.5, 1.75, 2.0] {
        let (w, h) = (spx(500, scale), spx(568, scale));
        for loc in ["en", "uk"] {
            let _ = thanksos_common_rs::i18n::set_active_locale(loc);
            let mut st = fake_state(4);
            st.remote_st.tools.services = true;
            st.remote_st.tools.pkg_helper = true;
            // The streaming host card at its tallest.
            st.remote_st.thanksos_remote = sysinfo::ThanksOSRemoteState {
                installed: true,
                binary: Some("/usr/bin/thanksos-remote".into()),
                unit: sysinfo::THANKSOS_REMOTE_UNIT.into(),
                unit_loaded: true,
                active_state: "active".into(),
                unit_file_state: "enabled".into(),
                running: true,
                running_via_service: true,
                autostart: true,
                socket_live: true,
                launch_argv: Some(vec!["/usr/bin/thanksos-remote".into()]),
            };
            st.remote_st.ssh = sysinfo::ClassicRemoteState {
                installed: true,
                state: "running".into(),
                unit: "ssh.service".into(),
                service_enabled: true,
                ..Default::default()
            };
            st.ssh_connect = Some("ssh user@192.168.1.20".into());
            let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
            let mut hits = MainHits::default();
            paint_main(&mut surf, &mut text, &mut icons, &st, w, h, scale, &pal, &mut hits);
            let ctx = format!("{loc} {scale}");
            assert!(hits.chk_ssh.w > 0 && hits.btn_rem_services.w > 0 && hits.btn_ssh_copy.w > 0, "{ctx}: SSH card not painted");
            let m = |text: &mut TextEngine, s: &str| text.measure_width(s, UI_FONT_LPX, scale, FontRole::UiRegular);

            // Checkbox: box + gap + text, up to the gap before "Services...".
            let chk_room = hits.btn_rem_services.x - spx(10, scale) - hits.chk_ssh.x;
            let need = spx(15, scale) + spx(7, scale) + m(&mut text, i18n::tr("Enable SSH access (port 22)"));
            if need > chk_room {
                over.push(format!("{ctx}: checkbox {need} > {chk_room}"));
            }

            // Status lines span the card's content width.
            let text_w = hits.btn_rem_services.x + hits.btn_rem_services.w - hits.chk_ssh.x;
            let mut lines: Vec<String> = Vec::new();
            for ssh in ["Running", "Listening (socket)", "Stopped", "Not installed"] {
                for xrdp in ["Running", "Stopped", "Not installed"] {
                    lines.push(i18n::tr("OpenSSH server: {0}  ·  xrdp: {1}").replace("{0}", i18n::tr(ssh)).replace("{1}", i18n::tr(xrdp)));
                }
            }
            for stage in [
                AccessStage::Authorizing,
                AccessStage::Checking,
                AccessStage::Refreshing,
                AccessStage::Downloading(100.0),
                AccessStage::Installing(100.0),
                AccessStage::StartingService,
                AccessStage::OpeningPort,
                AccessStage::StoppingService,
                AccessStage::ClosingPort,
            ] {
                lines.push(i18n::ssh_access_status(&stage));
            }
            for (firewall, allowed) in [(FirewallMode::On, true), (FirewallMode::On, false), (FirewallMode::Off, false), (FirewallMode::Unknown, false)] {
                let p = SshPortState { firewall, allowed };
                lines.push(i18n::tr_dyn(remote_ssh::port_status_text(&p)).into_owned());
            }
            for l in &lines {
                let lw = m(&mut text, l);
                if lw > text_w {
                    over.push(format!("{ctx}: \"{l}\" {lw} > {text_w}"));
                }
            }

            // Connect row: the label, its gap and at least 120 logical px for the command.
            let cmd_w = hits.btn_ssh_copy.x - spx(10, scale) - hits.chk_ssh.x;
            let need = m(&mut text, i18n::tr("Connect:")) + spx(6, scale) + spx(120, scale);
            if need > cmd_w {
                over.push(format!("{ctx}: connect row {need} > {cmd_w}"));
            }

            // Notes after a job wrap: every one fits its rows, and the card (with the
            // connect row) still ends above the footer.
            let notes = [
                remote_ssh::ENABLE_INTERRUPTED,
                remote_ssh::DISABLE_INTERRUPTED,
                "SSH is on; port 22/tcp was not opened in the firewall (password window closed).",
                "SSH is off; the firewall rule for port 22/tcp was kept (password window closed).",
                "SSH is off; other firewall rules still allow port 22/tcp.",
                "SSH is on. This network is Public, so the firewall still blocks SSH here; set it to Private in the firewall to allow it.",
            ];
            for n in notes {
                // As `ssh_job_report` translates them: its own texts by key, job messages
                // as they come.
                let note = match i18n::tr(n) {
                    same if same == n => i18n::tr_dyn(n).into_owned(),
                    t => t.to_string(),
                };
                assert_ne!(loc == "uk", note == n, "note not translated: {n}");
                let rows = crate::widgets::wrap_lines(&mut text, &note, text_w, UI_FONT_LPX, scale, FontRole::UiRegular);
                if rows.len() > SSH_NOTE_ROWS || rows.iter().any(|r| m(&mut text, r) > text_w) {
                    over.push(format!("{ctx}: note needs {} rows: {note}", rows.len()));
                }
                st.ssh_note = Some(note);
                let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
                let mut nh = MainHits::default();
                paint_main(&mut surf, &mut text, &mut icons, &st, w, h, scale, &pal, &mut nh);
                assert!(nh.btn_ssh_copy.w > 0, "{ctx}: no connect row under a note");
                assert!(
                    nh.btn_remote_open_client.y + nh.btn_remote_open_client.h < nh.chk_ssh.y,
                    "{ctx}: the card above overlaps the SSH card with a note"
                );
                assert!(
                    nh.btn_ssh_copy.y + nh.btn_ssh_copy.h <= h - spx(48, scale),
                    "{ctx}: the card runs into the footer with a note"
                );
            }
        }
    }
    assert!(over.is_empty(), "{over:#?}");
}

#[ignore = "locale pack cut"]
#[test]
fn remote_tab_thanksos_remote_layout_clean_across_all_scales_and_locales() {
    let _guard = LOCALE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let prev = thanksos_common_rs::i18n::active_locale();
    let _reset = LocaleReset(prev);

    let mut text = TextEngine::new(None).expect("TextEngine");
    let mut icons = IconLoader::new();
    let pal = Palette::for_mode(ThemeMode::Dark, "#000000");

    for &scale in &[1.0f32, 1.25, 1.5, 1.75, 2.0] {
        let w = spx(500, scale);
        let h = spx(568, scale);
        let body_bottom = h - spx(48, scale);

        for loc in ["en", "uk"] {
            let _ = thanksos_common_rs::i18n::set_active_locale(loc);

            for &(installed, running, via_svc) in &[
                (false, false, false),
                (true, false, false),
                (true, true, true),
            ] {
                let mut st = fake_state(4);
                st.remote_st.thanksos_remote = sysinfo::ThanksOSRemoteState {
                    installed,
                    binary: installed.then(|| "/usr/bin/thanksos-remote".into()),
                    unit: sysinfo::THANKSOS_REMOTE_UNIT.into(),
                    unit_loaded: via_svc,
                    active_state: if via_svc { "active".into() } else { "inactive".into() },
                    unit_file_state: if via_svc { "enabled".into() } else { "disabled".into() },
                    running,
                    running_via_service: via_svc,
                    autostart: via_svc,
                    socket_live: running,
                    launch_argv: installed.then(|| vec!["/usr/bin/thanksos-remote".into()]),
                };
                st.remote_st.tools.firewall = true;
                st.remote_st.tools.services = true;
                st.remote_st.tools.pkg_helper = true;

                let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
                let mut hits = MainHits::default();
                paint_main(&mut surf, &mut text, &mut icons, &st, w, h, scale, &pal, &mut hits);

                if installed {
                    // Row 1: Start at login checkbox & Start/Stop Host button do not overlap
                    assert!(
                        hits.chk_remote_auto.x + hits.chk_remote_auto.w <= hits.btn_remote_toggle.x,
                        "checkbox overlapped toggle at scale={scale} loc={loc}"
                    );
                    // Row 2: Open THANKSOS Remote... & Private Firewall... do not overlap
                    assert!(
                        hits.btn_remote_open_host.x + hits.btn_remote_open_host.w <= hits.btn_remote_fw.x,
                        "host buttons overlapped at scale={scale} loc={loc}"
                    );
                    // Row 1 sits above Row 2
                    assert!(
                        hits.btn_remote_toggle.y + hits.btn_remote_toggle.h <= hits.btn_remote_open_host.y,
                        "row1 overlapped row2 at scale={scale} loc={loc}"
                    );
                    // Card 1 sits above Card 2's client button
                    assert!(
                        hits.btn_remote_open_host.y + hits.btn_remote_open_host.h < hits.btn_remote_open_client.y,
                        "card1 overlapped card2 at scale={scale} loc={loc}"
                    );
                }
                // Card 2 sits above Card 3's SSH checkbox, and Card 3 fits above footer bar
                assert!(
                    hits.btn_remote_open_client.y + hits.btn_remote_open_client.h < hits.chk_ssh.y,
                    "card2 overlapped card3 at scale={scale} loc={loc}"
                );
                assert!(
                    hits.chk_ssh.y + hits.chk_ssh.h <= body_bottom,
                    "card3 overflowed footer at scale={scale} loc={loc}"
                );

                // SSH access on: the checkbox, then the `ssh user@address` row with Copy, all
                // inside the body and the window.
                st.remote_st.ssh = sysinfo::ClassicRemoteState {
                    installed: true,
                    state: "running".into(),
                    unit: "ssh.service".into(),
                    service_enabled: true,
                    ..Default::default()
                };
                st.ssh_connect = Some("ssh someone-with-a-long-name@192.168.100.200".into());
                let mut surf = ShmSurface::new_offscreen(w as u32, h as u32);
                let mut hits = MainHits::default();
                paint_main(&mut surf, &mut text, &mut icons, &st, w, h, scale, &pal, &mut hits);
                assert!(hits.chk_ssh.w > 0 && hits.btn_ssh_copy.w > 0, "no SSH row at scale={scale} loc={loc}");
                assert!(
                    hits.chk_ssh.y + hits.chk_ssh.h <= hits.btn_ssh_copy.y,
                    "copy row overlapped the checkbox at scale={scale} loc={loc}"
                );
                assert!(
                    hits.btn_ssh_copy.y + hits.btn_ssh_copy.h <= body_bottom
                        && hits.btn_ssh_copy.x + hits.btn_ssh_copy.w <= w,
                    "copy row overflowed at scale={scale} loc={loc}"
                );
            }
        }
    }
}

#[test]
fn scale_change_renders_crisp_and_preserves_tab_state() {
    use thanksos_common_rs::monitor_scale::{WindowScale, WindowScaleValue};
    let Some(mut text) = TextEngine::new(None) else {
        return;
    };
    let mut icons = IconLoader::new();
    let pal = Palette::for_mode(ThemeMode::Light, "#000000");
    let state = AppState::load(2);
    let mut hits = MainHits::default();
    let mut ws = WindowScale::detached(1, 2.0);
    for &(pct, want) in &[(100u16, 1.0f32), (150, 1.5), (200, 2.0)] {
        let ch = ws
            .apply(WindowScaleValue { pct, gen: 1, monitor: 1 })
            .expect("scale change");
        assert!((ch.new - want).abs() < 1e-4);
        icons.clear();
        let w = spx(500, ch.new).max(1) as u32;
        let h = spx(568, ch.new).max(1) as u32;
        let mut surf = ShmSurface::new_offscreen(w, h);
        paint_main(&mut surf, &mut text, &mut icons, &state, w as i32, h as i32, ch.new, &pal, &mut hits);
        assert!(surf.pixels().iter().any(|&b| b != 0));
        assert_eq!(state.active_tab, 2);
    }
    let src = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/ui_main.rs"));
    let code = src.split("#[cfg(test)]\n#[path = ").next().unwrap();
    assert!(code.contains("WindowScale::attach(&conn, created.root, created.window, scale)"));
    assert!(code.contains("win_scale.on_event(&conn, &ev)"));
}
