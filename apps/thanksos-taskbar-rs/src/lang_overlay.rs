//! Native `Win+Space` / `Win+Shift+Space` Keyboard Language Switcher Overlay for `thanksos-taskbar-rs`.
//!
//! Renders a crisp HiDPI override-redirect popup anchored to the right edge of the primary
//! monitor's work area, vertically centered, matching ThanksOS Classic & Modern themes.
//!
//! Interaction modes:
//! - **Interactive** (`Super` held): acquires an active X11 keyboard grab on the overlay window
//!   so `Space` / `Shift+Space` / `Up` / `Down` cycle layouts, `Enter` or clicking a row commits,
//!   `Escape` cancels without changing layout, and releasing `Super` commits immediately.
//! - **Toast** (fast `Win+Space` tap where `Super` is already released right after the grab):
//!   releases the keyboard grab immediately, commits the next layout, and displays a brief 450 ms
//!   confirmation overlay without stealing typing or window focus.
//! - **Fail-safe watchdog**: checks live modifier state via `query_pointer` on every event-loop
//!   tick while grabbed plus a hard 10 s cap so the keyboard grab can never become stuck.

use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ConfigureWindowAux, ConnectionExt, EventMask, GrabMode, GrabStatus, PropMode,
    StackMode, Window,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as WrapperExt;

use thanksos_common_rs::modern_ui::{fill_rounded_rect, mix_rgb};
use thanksos_common_rs::shm_surface::{self, create_popup_window, ShmSurface};
use thanksos_common_rs::text::{FontRole, TextEngine};
use thanksos_common_rs::theme::{ThemeMode, UiStyle};

use crate::glyphs::{draw_text_centered_hv, draw_text_centered_v, Rgb};
use crate::popup::{
    apply_popup_shape, draw_modern_flyout_frame, modern_tokens_for, popup_colors,
};

/// Auto-hide duration for a quick `Win+Space` tap confirmation toast (keyboard ungrabbed).
pub const TOAST_DURATION: Duration = Duration::from_millis(450);
/// Hard safety ceiling on any active keyboard grab so it can never wedge input.
pub const GRAB_WATCHDOG_MAX: Duration = Duration::from_secs(10);

const PANEL_WIDTH_LP: f32 = 268.0;
const ROW_HEIGHT_LP: f32 = 54.0;
const FOOTER_HEIGHT_LP: f32 = 28.0;
const SCREEN_MARGIN_LP: f32 = 16.0;

/// Human-readable display metadata for an XKB layout code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutMeta {
    pub tag: String,
    pub name: String,
    pub subtitle: String,
}

/// Map an XKB layout code (e.g. `"us"`, `"ua"`, `"de"`) to clean human-readable labels.
pub fn describe_layout(code: &str) -> LayoutMeta {
    let raw = code.trim().split('(').next().unwrap_or("").trim();
    let lower = raw.to_ascii_lowercase();
    let mapped = match lower.as_str() {
        "" | "us" => Some(("ENG", "English (United States)", "US keyboard")),
        "gb" | "uk" => Some(("ENG", "English (United Kingdom)", "UK keyboard")),
        "ua" => Some(("UKR", "Українська", "Ukrainian keyboard")),
        "de" => Some(("DEU", "Deutsch", "German keyboard")),
        "fr" => Some(("FRA", "Français", "French keyboard")),
        "pl" => Some(("POL", "Polski", "Polish keyboard")),
        "es" => Some(("ESP", "Español", "Spanish keyboard")),
        "it" => Some(("ITA", "Italiano", "Italian keyboard")),
        "pt" => Some(("POR", "Português", "Portuguese keyboard")),
        "nl" => Some(("NLD", "Nederlands", "Dutch keyboard")),
        "sv" | "se" => Some(("SWE", "Svenska", "Swedish keyboard")),
        "tr" => Some(("TUR", "Türkçe", "Turkish keyboard")),
        "jp" => Some(("JPN", "日本語", "Japanese keyboard")),
        "kr" => Some(("KOR", "한국어", "Korean keyboard")),
        "cz" => Some(("CES", "Čeština", "Czech keyboard")),
        "sk" => Some(("SLK", "Slovenčina", "Slovak keyboard")),
        "ro" => Some(("RON", "Română", "Romanian keyboard")),
        "hu" => Some(("HUN", "Magyar", "Hungarian keyboard")),
        "bg" => Some(("BUL", "Български", "Bulgarian keyboard")),
        "el" | "gr" => Some(("ELL", "Ελληνικά", "Greek keyboard")),
        "fi" => Some(("FIN", "Suomi", "Finnish keyboard")),
        "no" => Some(("NOR", "Norsk", "Norwegian keyboard")),
        "dk" => Some(("DAN", "Dansk", "Danish keyboard")),
        "lt" => Some(("LIT", "Lietuvių", "Lithuanian keyboard")),
        "lv" => Some(("LAV", "Latviešu", "Latvian keyboard")),
        "ee" => Some(("EST", "Eesti", "Estonian keyboard")),
        "il" => Some(("HEB", "עברית", "Hebrew keyboard")),
        "ara" | "ar" => Some(("ARA", "العربية", "Arabic keyboard")),
        _ => None,
    };

    if let Some((tag, name, sub)) = mapped {
        return LayoutMeta {
            tag: tag.into(),
            name: name.into(),
            subtitle: sub.into(),
        };
    }

    let tag: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(3)
        .collect::<String>()
        .to_ascii_uppercase();
    let tag = if tag.is_empty() {
        raw.chars().take(3).collect::<String>().to_uppercase()
    } else {
        tag
    };
    let display_name = if raw.len() <= 3 {
        raw.to_uppercase()
    } else {
        let mut chars = raw.chars();
        match chars.next() {
            Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str().to_lowercase()),
            None => tag.clone(),
        }
    };
    LayoutMeta {
        tag: if tag.is_empty() { "KEY".into() } else { tag },
        name: display_name,
        subtitle: format!("{} keyboard", raw.to_uppercase()),
    }
}

/// Wrap `current + delta` cleanly modulo `len.max(1)`.
pub fn wrap_step(current: usize, len: usize, delta: isize) -> usize {
    let n = len.max(1) as isize;
    ((current as isize + delta).rem_euclid(n)) as usize
}

/// Active display/input mode of the language switcher overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LangOverlayMode {
    Hidden,
    /// `Super` is held and the keyboard is actively grabbed on the overlay window.
    Interactive,
    /// Quick tap: layout already committed, keyboard ungrabbed, brief confirmation toast.
    Toast,
}

/// Outcome of handling a keyboard or mouse action inside the overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LangOverlayAction {
    None,
    Repaint,
    Commit(usize),
    Cancel,
}

#[derive(Debug, Clone, Copy)]
struct OverlayMetrics {
    w: i32,
    h: i32,
    pad_x: i32,
    pad_top: i32,
    pad_bottom: i32,
    row_h: i32,
    row_gap: i32,
    footer_gap: i32,
    footer_h: i32,
}

fn overlay_metrics(count: usize, scale: f32, ui_style: UiStyle) -> OverlayMetrics {
    let p = |l: f32| (l * scale).round().max(1.0) as i32;
    let modern = ui_style.is_modern();
    let n = count.max(1) as i32;
    let w = p(PANEL_WIDTH_LP);
    let pad_x = p(if modern { 8.0 } else { 6.0 });
    let pad_top = p(if modern { 8.0 } else { 6.0 });
    let pad_bottom = p(6.0);
    let row_h = p(ROW_HEIGHT_LP);
    let row_gap = p(if modern { 4.0 } else { 2.0 });
    let footer_gap = p(6.0);
    let footer_h = p(FOOTER_HEIGHT_LP);
    let rows_total = n * row_h + (n - 1).max(0) * row_gap;
    let h = pad_top + rows_total + footer_gap + footer_h + pad_bottom;
    OverlayMetrics {
        w,
        h,
        pad_x,
        pad_top,
        pad_bottom,
        row_h,
        row_gap,
        footer_gap,
        footer_h,
    }
}

/// Compute `[x, y, w, h]` anchored on the right edge of `workarea` (`[wx, wy, ww, wh]`)
/// with a `16 lp` right margin, vertically centered, and safely clamped inside `workarea`.
pub fn compute_overlay_rect(
    workarea: [i32; 4],
    count: usize,
    scale: f32,
    ui_style: UiStyle,
) -> [i32; 4] {
    let [wx, wy, ww, wh] = workarea;
    let m = overlay_metrics(count, scale, ui_style);
    let margin = (SCREEN_MARGIN_LP * scale).round().max(8.0) as i32;
    let w = m.w.min(ww.max(1));
    let h = m.h.min(wh.max(1));
    let min_x = wx;
    let max_x = wx + (ww - w).max(0);
    let desired_x = wx + ww - w - margin;
    let x = desired_x.clamp(min_x, max_x);
    let min_y = wy;
    let max_y = wy + (wh - h).max(0);
    let desired_y = wy + (wh - h) / 2;
    let y = desired_y.clamp(min_y, max_y);
    [x, y, w, h]
}

fn srgb_luminance(rgb: Rgb) -> f32 {
    let lin = |c: u8| {
        let s = c as f32 / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(rgb.0) + 0.7152 * lin(rgb.1) + 0.0722 * lin(rgb.2)
}

fn high_contrast_on_accent(accent: Rgb) -> (Rgb, Rgb) {
    let l_acc = srgb_luminance(accent);
    let c_white = (1.0 + 0.05) / (l_acc + 0.05);
    let c_dark = (l_acc + 0.05) / (srgb_luminance((0x14, 0x14, 0x14)) + 0.05);
    if c_white >= c_dark {
        ((255, 255, 255), mix_rgb(accent, (255, 255, 255), 0.78))
    } else {
        ((0x14, 0x14, 0x14), mix_rgb(accent, (0x14, 0x14, 0x14), 0.75))
    }
}

pub struct LangOverlayPopup {
    win: Option<(Window, u32)>,
    surf: Option<ShmSurface>,
    pub rect: [i32; 4],
    pub row_rects: Vec<[i32; 4]>,
    pub layouts: Vec<String>,
    original_group: usize,
    selected_idx: usize,
    hover_idx: Option<usize>,
    mode: LangOverlayMode,
    grab_active: bool,
    grab_started_at: Option<Instant>,
    toast_hide_at: Option<Instant>,
    shaped_radius: i32,
    last_style: UiStyle,
}

impl Default for LangOverlayPopup {
    fn default() -> Self {
        Self::new()
    }
}

impl LangOverlayPopup {
    pub fn new() -> Self {
        Self {
            win: None,
            surf: None,
            rect: [0; 4],
            row_rects: Vec::new(),
            layouts: Vec::new(),
            original_group: 0,
            selected_idx: 0,
            hover_idx: None,
            mode: LangOverlayMode::Hidden,
            grab_active: false,
            grab_started_at: None,
            toast_hide_at: None,
            shaped_radius: 0,
            last_style: UiStyle::Classic,
        }
    }

    pub fn window(&self) -> Option<Window> {
        self.win.map(|(w, _)| w)
    }

    pub fn visible(&self) -> bool {
        self.win.is_some() && self.mode != LangOverlayMode::Hidden
    }

    pub fn is_interactive(&self) -> bool {
        self.mode == LangOverlayMode::Interactive && self.grab_active
    }

    pub fn selected_idx(&self) -> usize {
        self.selected_idx
    }

    #[cfg(test)]
    pub fn original_group(&self) -> usize {
        self.original_group
    }

    #[cfg(test)]
    pub fn mode(&self) -> LangOverlayMode {
        self.mode
    }

    /// Initialize or step layout state from `(layouts, current_group, delta)`.
    /// Pure logic helper (directly unit-testable without an X11 server).
    pub fn begin_cycle(&mut self, layouts: Vec<String>, current_group: usize, delta: isize) {
        let list = if layouts.is_empty() {
            vec!["us".to_string()]
        } else {
            layouts
        };
        let clamped = current_group.min(list.len().saturating_sub(1));
        self.original_group = clamped;
        self.selected_idx = wrap_step(clamped, list.len(), delta);
        self.layouts = list;
        self.hover_idx = None;
        self.mode = LangOverlayMode::Interactive;
        self.toast_hide_at = None;
    }

    /// Move selection by `delta` (wrapping cleanly).
    pub fn step(&mut self, delta: isize) -> LangOverlayAction {
        if self.layouts.is_empty() {
            return LangOverlayAction::None;
        }
        let next = wrap_step(self.selected_idx, self.layouts.len(), delta);
        if next != self.selected_idx {
            self.selected_idx = next;
            LangOverlayAction::Repaint
        } else {
            LangOverlayAction::None
        }
    }

    /// Pure keyboard state transition while in `Interactive` mode.
    #[allow(clippy::fn_params_excessive_bools)]
    pub fn handle_key_press_logic(
        &mut self,
        is_space: bool,
        shift: bool,
        is_up: bool,
        is_down: bool,
        is_enter: bool,
        is_escape: bool,
    ) -> LangOverlayAction {
        if is_escape {
            self.selected_idx = self.original_group;
            return LangOverlayAction::Cancel;
        }
        if is_enter {
            return LangOverlayAction::Commit(self.selected_idx);
        }
        if is_space {
            return self.step(if shift { -1 } else { 1 });
        }
        if is_down {
            return self.step(1);
        }
        if is_up {
            return self.step(-1);
        }
        LangOverlayAction::None
    }

    /// Return the layout row index under local coordinates `(x, y)`.
    pub fn hit_row(&self, x: i32, y: i32) -> Option<usize> {
        self.row_rects.iter().position(|r| {
            r[2] > 0 && r[3] > 0 && x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]
        })
    }

    /// Update mouse hover highlight; returns `true` if a repaint is needed.
    pub fn handle_motion(&mut self, x: i32, y: i32) -> bool {
        let next = self.hit_row(x, y);
        if next != self.hover_idx {
            self.hover_idx = next;
            true
        } else {
            false
        }
    }

    pub fn clear_hover(&mut self) -> bool {
        if self.hover_idx.is_some() {
            self.hover_idx = None;
            true
        } else {
            false
        }
    }

    /// Render the overlay contents into `surf` and update `self.row_rects`.
    /// Returns the resolved X11 SHAPE corner radius in physical pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_into(
        &mut self,
        surf: &mut ShmSurface,
        engine: &mut Option<TextEngine>,
        scale: f32,
        mode: ThemeMode,
        flyout_bg: Option<Rgb>,
        accent: Rgb,
        ui_style: UiStyle,
    ) -> i32 {
        let w = surf.width() as i32;
        let h = surf.height() as i32;
        if w <= 0 || h <= 0 {
            return 0;
        }
        let modern = ui_style.is_modern();
        let p = |l: f32| (l * scale).round().max(1.0) as i32;
        let bdr = p(1.0);
        let m = overlay_metrics(self.layouts.len(), scale, ui_style);

        let (shape_r, bg, text_col, dim_col, hover_col, sep_col, accent_col, row_r) = if modern {
            let tok = modern_tokens_for(mode, accent);
            let r = draw_modern_flyout_frame(surf, w, h, scale, &tok, flyout_bg, None, bdr);
            let panel_bg = flyout_bg.unwrap_or(tok.card);
            let row_radius = (8.0 * scale).round().max(4.0) as i32;
            (
                r,
                panel_bg,
                tok.text,
                tok.muted,
                tok.hover,
                tok.border,
                tok.accent,
                row_radius,
            )
        } else {
            let pal = popup_colors(mode, flyout_bg, accent);
            surf.clear(pal.bg);
            surf.stroke_rect(0, 0, w, h, bdr, pal.border);
            let sep = mix_rgb(pal.bg, pal.border, 0.45);
            (0, pal.bg, pal.text, pal.dim, pal.hover, sep, pal.accent, 0)
        };
        let _ = bg;

        let (sel_fg, sel_sub) = high_contrast_on_accent(accent_col);
        let layouts = if self.layouts.is_empty() {
            vec!["us".to_string()]
        } else {
            self.layouts.clone()
        };

        self.row_rects.clear();
        let row_x = m.pad_x.min((w - 2).max(0));
        let row_w = (w - row_x * 2).max(1);
        let mut cy = m.pad_top;
        let footer_top = (h - m.pad_bottom - m.footer_h).max(m.pad_top);

        for (idx, code) in layouts.iter().enumerate() {
            if cy + m.row_h > footer_top {
                self.row_rects.push([0; 4]);
                continue;
            }
            let r = [row_x, cy, row_w, m.row_h];
            self.row_rects.push(r);

            let selected = idx == self.selected_idx;
            let hovered = self.hover_idx == Some(idx) && !selected;

            if selected {
                if row_r > 0 {
                    fill_rounded_rect(surf, r[0], r[1], r[2], r[3], row_r, accent_col);
                } else {
                    surf.fill_rect(r[0], r[1], r[2], r[3], accent_col);
                }
            } else if hovered {
                if row_r > 0 {
                    fill_rounded_rect(surf, r[0], r[1], r[2], r[3], row_r, hover_col);
                } else {
                    surf.fill_rect(r[0], r[1], r[2], r[3], hover_col);
                }
            }

            let meta = describe_layout(code);
            let fg_primary = if selected { sel_fg } else { text_col };
            let fg_secondary = if selected { sel_sub } else { dim_col };

            let tag_pad_l = p(6.0);
            let tag_w = p(54.0);
            draw_text_centered_hv(
                surf,
                engine,
                r[0] + tag_pad_l,
                r[1],
                tag_w,
                r[3],
                &meta.tag,
                15.0,
                scale,
                FontRole::UiBold,
                fg_primary,
            );

            let text_x = r[0] + tag_pad_l + tag_w + p(8.0);
            let text_max_x = (r[0] + r[2] - p(10.0)).max(text_x + 4);
            let top_h = p(20.0);
            let sub_h = p(17.0);
            let block_h = top_h + p(2.0) + sub_h;
            let block_y = r[1] + (r[3] - block_h) / 2;

            draw_text_centered_v(
                surf,
                engine,
                text_x,
                block_y,
                top_h,
                text_max_x,
                &meta.name,
                12.5,
                scale,
                FontRole::UiBold,
                fg_primary,
            );
            draw_text_centered_v(
                surf,
                engine,
                text_x,
                block_y + top_h + p(2.0),
                sub_h,
                text_max_x,
                &meta.subtitle,
                10.5,
                scale,
                FontRole::UiRegular,
                fg_secondary,
            );

            cy += m.row_h + m.row_gap;
        }

        // Crisp 1 px hairline divider + compact 1-line footer hint
        let sep_y = (footer_top - m.footer_gap / 2).max(m.pad_top);
        let sep_h = p(1.0);
        surf.fill_rect(row_x, sep_y, row_w, sep_h, sep_col);
        draw_text_centered_hv(
            surf,
            engine,
            row_x,
            footer_top,
            row_w,
            m.footer_h,
            "Win + Space",
            10.0,
            scale,
            FontRole::UiRegular,
            dim_col,
        );

        shape_r
    }

    /// Create (if needed), paint-before-map, configure, and present the overlay popup window.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        conn: &RustConnection,
        screen_num: usize,
        depth: u8,
        wm_window_type: Atom,
        wm_window_type_popup_menu: Atom,
        engine: &mut Option<TextEngine>,
        workarea: [i32; 4],
        scale: f32,
        mode: ThemeMode,
        flyout_bg: Option<Rgb>,
        accent: Rgb,
        ui_style: UiStyle,
    ) {
        let rect = compute_overlay_rect(workarea, self.layouts.len(), scale, ui_style);
        let [x, y, w, h] = rect;
        let was_mapped = self.win.is_some();
        let old_rect = self.rect;
        self.rect = rect;
        self.last_style = ui_style;

        if self.win.is_none() {
            let mask = EventMask::EXPOSURE
                | EventMask::KEY_PRESS
                | EventMask::KEY_RELEASE
                | EventMask::BUTTON_PRESS
                | EventMask::POINTER_MOTION
                | EventMask::LEAVE_WINDOW;
            let Ok((win, gc)) = create_popup_window(
                conn,
                screen_num,
                x as i16,
                y as i16,
                w as u16,
                h as u16,
                mask,
            ) else {
                return;
            };
            let _ = conn.change_property32(
                PropMode::REPLACE,
                win,
                wm_window_type,
                AtomEnum::ATOM,
                &[wm_window_type_popup_menu],
            );
            self.win = Some((win, gc));
            self.surf = Some(ShmSurface::new(conn));
        }

        let Some((win, gc)) = self.win else { return };
        let mut surf = match self.surf.take() {
            Some(s) => s,
            None => ShmSurface::new(conn),
        };
        surf.ensure_size(conn, w as u32, h as u32);
        let shape_r = self.draw_into(&mut surf, engine, scale, mode, flyout_bg, accent, ui_style);

        let _ = conn.configure_window(
            win,
            &ConfigureWindowAux::new()
                .x(x)
                .y(y)
                .width(w as u32)
                .height(h as u32)
                .stack_mode(StackMode::ABOVE),
        );
        if (shape_r > 0 || self.shaped_radius > 0)
            && (!was_mapped || old_rect[2] != w || old_rect[3] != h || shape_r != self.shaped_radius)
        {
            apply_popup_shape(conn, win, w, h, shape_r);
            self.shaped_radius = shape_r;
        }
        if !was_mapped {
            let _ = conn.map_window(win);
        }
        let _ = surf.present(conn, win, gc, depth);
        self.surf = Some(surf);
        let _ = conn.flush();
    }

    /// Repaint the currently mapped overlay window in place.
    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &mut self,
        conn: &RustConnection,
        depth: u8,
        engine: &mut Option<TextEngine>,
        scale: f32,
        mode: ThemeMode,
        flyout_bg: Option<Rgb>,
        accent: Rgb,
        ui_style: UiStyle,
    ) {
        let Some((win, gc)) = self.win else { return };
        let Some(mut surf) = self.surf.take() else {
            return;
        };
        let [_, _, w, h] = self.rect;
        surf.ensure_size(conn, w.max(1) as u32, h.max(1) as u32);
        let shape_r = self.draw_into(&mut surf, engine, scale, mode, flyout_bg, accent, ui_style);
        if shape_r != self.shaped_radius {
            apply_popup_shape(conn, win, w, h, shape_r);
            self.shaped_radius = shape_r;
        }
        let _ = surf.present(conn, win, gc, depth);
        self.surf = Some(surf);
        let _ = conn.flush();
    }

    /// Acquire an active keyboard grab on the overlay window.
    pub fn acquire_keyboard_grab(&mut self, conn: &RustConnection, now: Instant) -> bool {
        let Some((win, _)) = self.win else {
            return false;
        };
        if self.grab_active {
            self.grab_started_at = Some(now);
            return true;
        }
        let ok = conn
            .grab_keyboard(
                true,
                win,
                x11rb::CURRENT_TIME,
                GrabMode::ASYNC,
                GrabMode::ASYNC,
            )
            .ok()
            .and_then(|c| c.reply().ok())
            .is_some_and(|r| r.status == GrabStatus::SUCCESS);
        if ok {
            self.grab_active = true;
            self.grab_started_at = Some(now);
            self.mode = LangOverlayMode::Interactive;
            self.toast_hide_at = None;
        }
        ok
    }

    /// Always release any held keyboard grab immediately.
    pub fn release_keyboard_grab(&mut self, conn: &RustConnection) {
        if self.grab_active {
            let _ = conn.ungrab_keyboard(x11rb::CURRENT_TIME);
            let _ = conn.flush();
            self.grab_active = false;
            self.grab_started_at = None;
        }
    }

    /// Switch to brief non-grabbing confirmation toast after an ultra-fast `Win+Space` tap.
    pub fn enter_toast(&mut self, conn: &RustConnection, now: Instant) {
        self.release_keyboard_grab(conn);
        self.mode = LangOverlayMode::Toast;
        self.toast_hide_at = Some(now + TOAST_DURATION);
    }

    /// Hide the overlay, unconditionally releasing any keyboard grab and SHM backing.
    pub fn hide(&mut self, conn: &RustConnection) {
        self.release_keyboard_grab(conn);
        if let Some(mut surf) = self.surf.take() {
            surf.release(conn);
        }
        if let Some((win, gc)) = self.win.take() {
            let _ = conn.unmap_window(win);
            let _ = conn.free_gc(gc);
            let _ = conn.destroy_window(win);
            let _ = conn.flush();
            shm_surface::trim_heap();
        }
        self.rect = [0; 4];
        self.row_rects.clear();
        self.hover_idx = None;
        self.mode = LangOverlayMode::Hidden;
        self.toast_hide_at = None;
        self.shaped_radius = 0;
    }

    /// Event-loop safety watchdog:
    /// - Auto-hides toast after `TOAST_DURATION`.
    /// - While keyboard-grabbed, checks live `query_pointer` modifier state so a lost
    ///   `KeyRelease` commits and ungrabs immediately, and enforces a hard 10 s safety cap.
    ///
    /// Returns `Some(group_to_commit)` if `Super` release was detected and should be committed.
    pub fn watchdog_tick(
        &mut self,
        conn: &RustConnection,
        root: Window,
        super_mask: u16,
        now: Instant,
    ) -> Option<usize> {
        match self.mode {
            LangOverlayMode::Hidden => None,
            LangOverlayMode::Toast => {
                if self.toast_hide_at.is_some_and(|deadline| now >= deadline) {
                    self.hide(conn);
                }
                None
            }
            LangOverlayMode::Interactive => {
                let super_held = super_mask != 0
                    && conn
                        .query_pointer(root)
                        .ok()
                        .and_then(|c| c.reply().ok())
                        .is_some_and(|rep| (u16::from(rep.mask) & super_mask) != 0);
                if !super_held {
                    let chosen = self.selected_idx;
                    self.hide(conn);
                    return Some(chosen);
                }
                if self
                    .grab_started_at
                    .is_some_and(|t| now.saturating_duration_since(t) >= GRAB_WATCHDOG_MAX)
                {
                    // Hard 10 s fail-safe: never leave a keyboard grab stuck.
                    self.hide(conn);
                }
                None
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/lang_overlay__tests.rs"]
mod tests;
