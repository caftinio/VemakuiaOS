//! Instant Spacebar Quick-Look Floating Preview (`< 20 ms`, pure-Rust content loaders & THANKSOS 5.0 card overlay).
//!
//! Supported previews:
//! - Images (`.png`, `.jpg`, `.jpeg`, `.webp`, `.bmp`, `.gif`, `.ico`, `.svg`): decoded directly in Rust
//!   with aspect-fit downscaling and exact pixel dimensions in the header pill.
//! - Text / Code / Config (`.txt`, `.rs`, `.py`, `.json`, `.toml`, `.md`, `.sh`, `.yaml`, `.log`, `.c`,
//!   `.h`, `.html`, `.css`, `.js`, `.ts`, `.ini`, `.conf`, ...): bounded 32 KB UTF-8 lossy read with
//!   binary-byte guard, monospace line numbers, and theme-aware comment/heading tinting.
//! - Archives (`.zip`, `.tar`, `.tar.gz`, `.tgz`, `.tar.zst`, `.7z`, ...): lists top entries, file count,
//!   and uncompressed/packed sizes via Explorer's cached `archive_fs` reader.
//! - Folders: item count and sorted top direct contents preview.
//! - Videos / Audio / PDFs / Other files: clean metadata card (cached thumbnail if available or large
//!   file-type icon, type, size, modified date, path, and 1-click Open pill button).

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, Read};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use image::{GenericImageView, ImageReader, Limits};
use thanksos_common_rs::i18n::{self, MsgKey};
use thanksos_common_rs::icon_loader::{self, IconPixmap};
use thanksos_common_rs::modern_ui::{fill_rounded_rect, fill_rounded_rect_alpha, mix_rgb};
use thanksos_common_rs::scrollbar::VScrollbar;
use thanksos_common_rs::shm_surface::ShmSurface;
use thanksos_common_rs::text::{FontRole, TextEngine};
use thanksos_common_rs::theme;
use thanksos_ui::widgets::{self, ButtonKind, WidgetState};

use crate::archive_fs;
use crate::fs_ops::{self, DirEntryItem};
use crate::icons::ExplorerIcons;
use crate::render::{sp, HitRect, LayoutOutput};
use crate::theme_pal::{ExplorerPalette, Rgb};

/// Maximum bytes read for text/code previews (never stalls on multi-gigabyte files).
pub const MAX_TEXT_BYTES: usize = 32 * 1024;
const MAX_IMAGE_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_IMAGE_DIM: u32 = 16384;
const MAX_IMAGE_RGBA_BYTES: u64 = 256 * 1024 * 1024;
const MAX_SVG_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ARCHIVE_PREVIEW_ENTRIES: usize = 300;
const MAX_FOLDER_SCAN_ENTRIES: usize = 4096;
const MAX_FOLDER_PREVIEW_ENTRIES: usize = 200;
const MAX_LINE_DISPLAY_CHARS: usize = 512;
const CACHE_MAX_ENTRIES: usize = 8;

/// Extensions decoded directly as Quick-Look images in pure Rust.
pub fn is_quicklook_image_ext(ext: &str) -> bool {
    matches!(
        ext,
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "ico" | "svg"
    )
}

/// Extensions eligible for bounded 32 KB text/code/config Quick-Look preview.
pub fn is_quicklook_text_ext(ext: &str, name_lower: &str) -> bool {
    if matches!(
        ext,
        "txt"
            | "rs"
            | "py"
            | "json"
            | "toml"
            | "md"
            | "sh"
            | "yaml"
            | "yml"
            | "log"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "cc"
            | "hh"
            | "html"
            | "htm"
            | "css"
            | "js"
            | "ts"
            | "jsx"
            | "tsx"
            | "ini"
            | "conf"
            | "cfg"
            | "xml"
            | "csv"
            | "sql"
            | "env"
            | "go"
            | "java"
            | "kt"
            | "bash"
            | "zsh"
            | "fish"
            | "service"
            | "desktop"
            | "gitignore"
            | "gitattributes"
            | "lock"
    ) {
        return true;
    }
    matches!(
        name_lower,
        "readme"
            | "readme.txt"
            | "license"
            | "copying"
            | "makefile"
            | "gnumakefile"
            | "dockerfile"
            | "changelog"
            | "authors"
            | ".gitignore"
            | ".gitattributes"
            | ".editorconfig"
            | ".env"
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextLineKind {
    Normal,
    Comment,
    Heading,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextLine {
    pub text: String,
    pub kind: TextLineKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivePreviewRow {
    pub rel_path: String,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderPreviewRow {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub icon_name: String,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum QuickLookKind {
    Image {
        pix: IconPixmap,
        orig_w: u32,
        orig_h: u32,
        has_alpha: bool,
    },
    Text {
        lines: Vec<TextLine>,
        truncated: bool,
        total_bytes: u64,
    },
    Archive {
        summary: String,
        file_count: usize,
        dir_count: usize,
        total_bytes: u64,
        packed_bytes: u64,
        encrypted: bool,
        loading: bool,
        error: Option<String>,
        entries: Vec<ArchivePreviewRow>,
    },
    Folder {
        item_count: usize,
        dir_count: usize,
        file_count: usize,
        truncated_count: bool,
        entries: Vec<FolderPreviewRow>,
    },
    Metadata {
        icon_name: String,
        thumb: Option<IconPixmap>,
        type_label: String,
        size: u64,
        mtime: i64,
        path_display: String,
        is_dir: bool,
        mode_str: String,
        rating: u8,
        note: Option<String>,
    },
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct QuickLookState {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub mtime: i64,
    pub is_dir: bool,
    pub archive_member: Option<String>,
    pub meta_pill: String,
    pub kind: QuickLookKind,
    pub scroll: usize,
    pub list_pos: usize,
    pub list_len: usize,
    pub max_img_w: u32,
    pub max_img_h: u32,
    pub loaded_ms: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CacheKey {
    path: PathBuf,
    mtime: i64,
    size: u64,
    max_img_w: u32,
    max_img_h: u32,
}

#[derive(Default)]
pub struct QuickLookCache {
    items: VecDeque<(CacheKey, QuickLookKind, String)>,
}

impl QuickLookCache {
    pub fn clear(&mut self) {
        self.items.clear();
    }

    fn get(&mut self, key: &CacheKey) -> Option<(QuickLookKind, String)> {
        let pos = self.items.iter().position(|(k, _, _)| k == key)?;
        let entry = self.items.remove(pos)?;
        let out = (entry.1.clone(), entry.2.clone());
        self.items.push_front(entry);
        Some(out)
    }

    fn insert(&mut self, key: CacheKey, kind: QuickLookKind, meta_pill: String) {
        self.items.retain(|(k, _, _)| k != &key);
        self.items.push_front((key, kind, meta_pill));
        while self.items.len() > CACHE_MAX_ENTRIES {
            self.items.pop_back();
        }
    }
}

impl QuickLookState {
    /// Load Quick-Look preview for a `DirEntryItem` in Explorer (`< 20 ms`).
    pub fn from_entry(
        entry: &DirEntryItem,
        icons: &mut ExplorerIcons,
        cache: &mut QuickLookCache,
        list_pos: usize,
        list_len: usize,
        max_img_w: u32,
        max_img_h: u32,
    ) -> Self {
        let t0 = Instant::now();
        let max_w = max_img_w.max(120);
        let max_h = max_img_h.max(100);

        if entry.archive_member.is_some() {
            let kind = QuickLookKind::Metadata {
                icon_name: entry.icon_name.clone(),
                thumb: None,
                type_label: entry.kind_label.clone(),
                size: entry.size,
                mtime: entry.mtime,
                path_display: entry.path.display().to_string(),
                is_dir: entry.is_dir,
                mode_str: String::new(),
                rating: 0,
                note: Some("Archive entry".to_string()),
            };
            let pill = if entry.is_dir {
                i18n::tr("Folder").to_owned()
            } else {
                format!(
                    "{} · {}",
                    i18n::tr_dyn(&entry.kind_label),
                    fs_ops::fmt_size(entry.size)
                )
            };
            return Self {
                path: entry.path.clone(),
                name: entry.name.clone(),
                size: entry.size,
                mtime: entry.mtime,
                is_dir: entry.is_dir,
                archive_member: entry.archive_member.clone(),
                meta_pill: pill,
                kind,
                scroll: 0,
                list_pos,
                list_len,
                max_img_w: max_w,
                max_img_h: max_h,
                loaded_ms: t0.elapsed().as_secs_f32() * 1000.0,
            };
        }

        let (kind, meta_pill) = load_quick_look_for_path(
            &entry.path,
            Some(entry),
            icons,
            Some(cache),
            max_w,
            max_h,
            Duration::from_millis(12),
        );

        Self {
            path: entry.path.clone(),
            name: entry.name.clone(),
            size: entry.size,
            mtime: entry.mtime,
            is_dir: entry.is_dir,
            archive_member: None,
            meta_pill,
            kind,
            scroll: 0,
            list_pos,
            list_len,
            max_img_w: max_w,
            max_img_h: max_h,
            loaded_ms: t0.elapsed().as_secs_f32() * 1000.0,
        }
    }

    /// Poll a pending background archive read while Quick-Look is open. Returns `true` when updated.
    pub fn poll_pending_archive(&mut self) -> bool {
        let QuickLookKind::Archive { loading: true, .. } = self.kind else {
            return false;
        };
        let Some(res) = archive_fs::index_within(&self.path, Duration::ZERO) else {
            return false;
        };
        let (kind, pill) = build_archive_kind(&self.path, self.size, Some(res));
        self.kind = kind;
        self.meta_pill = pill;
        self.scroll = 0;
        true
    }

    pub fn is_loading(&self) -> bool {
        matches!(self.kind, QuickLookKind::Archive { loading: true, .. })
    }
}

/// Compute target image stage pixel bounds `(max_w, max_h)` from the Explorer window dimensions.
pub fn preview_viewport_for_window(win_w: i32, win_h: i32, scale: f32) -> (u32, u32) {
    let (_, _, cw, ch) = card_rect((0, 0, win_w.max(320), win_h.max(240)), scale);
    let pad = sp(16, scale);
    let hdr_h = sp(44, scale);
    let ftr_h = sp(26, scale);
    let stage_w = (cw - pad * 2).max(120) as u32;
    let stage_h = (ch - hdr_h - ftr_h - pad * 2).max(100) as u32;
    (stage_w, stage_h)
}

/// Centered card geometry inside `bounds`.
pub fn card_rect(bounds: (i32, i32, i32, i32), scale: f32) -> (i32, i32, i32, i32) {
    let (bx, by, bw, bh) = bounds;
    let margin = sp(32, scale);
    let max_w = (bw - margin).max(sp(280, scale)).min(bw.max(1));
    let max_h = (bh - margin).max(sp(220, scale)).min(bh.max(1));
    let cw = ((bw as f32 * 0.74).round() as i32)
        .clamp(sp(420, scale), sp(860, scale))
        .min(max_w)
        .max(1);
    let ch = ((bh as f32 * 0.78).round() as i32)
        .clamp(sp(300, scale), sp(620, scale))
        .min(max_h)
        .max(1);
    let cx = bx + (bw - cw) / 2;
    let cy = by + (bh - ch) / 2;
    (cx, cy, cw, ch)
}

/// Pure-Rust content loader for any filesystem path (used by Explorer and deterministic tests).
pub fn load_quick_look_for_path(
    path: &Path,
    entry: Option<&DirEntryItem>,
    icons: &mut ExplorerIcons,
    mut cache: Option<&mut QuickLookCache>,
    max_img_w: u32,
    max_img_h: u32,
    archive_grace: Duration,
) -> (QuickLookKind, String) {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .or_else(|| entry.map(|e| e.name.as_str()))
        .unwrap_or("File");
    let name_lower = name.to_ascii_lowercase();
    let ext = fs_ops::ext_of(name);
    let meta = fs::metadata(path).ok();
    let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or_else(|| entry.is_some_and(|e| e.is_dir));
    let file_size = meta.as_ref().map(|m| m.len()).unwrap_or_else(|| entry.map_or(0, |e| e.size));
    let mtime = meta.as_ref().map(|m| m.mtime()).unwrap_or_else(|| entry.map_or(0, |e| e.mtime));

    if is_dir {
        let kind = load_folder_preview(path);
        let pill = match &kind {
            QuickLookKind::Folder {
                item_count,
                truncated_count,
                ..
            } => format_item_count(*item_count, *truncated_count),
            _ => "Folder".to_string(),
        };
        return (kind, pill);
    }

    let ckey = CacheKey {
        path: path.to_path_buf(),
        mtime,
        size: file_size,
        max_img_w,
        max_img_h,
    };
    if let Some(ref mut c) = cache {
        if let Some(hit) = c.get(&ckey) {
            return hit;
        }
    }

    // 1. Images (.png, .jpg, .jpeg, .webp, .bmp, .gif, .ico, .svg)
    if is_quicklook_image_ext(&ext) {
        if let Some((pix, orig_w, orig_h, has_alpha)) = decode_quicklook_image(path, max_img_w, max_img_h) {
            let pill = format!("{orig_w} \u{00d7} {orig_h} · {}", fs_ops::fmt_size(file_size));
            let kind = QuickLookKind::Image {
                pix,
                orig_w,
                orig_h,
                has_alpha,
            };
            if let Some(c) = cache {
                c.insert(ckey, kind.clone(), pill.clone());
            }
            return (kind, pill);
        }
    }

    // 2. Archives (.zip, .tar, .tar.gz, .tgz, .tar.zst, .7z, ...)
    if archive_fs::is_browsable_archive(path) {
        let res = archive_fs::index_within(path, archive_grace);
        return build_archive_kind(path, file_size, res);
    }

    // 3. Text / Code / Config (bounded 32 KB UTF-8 lossy with binary guard)
    if is_quicklook_text_ext(&ext, &name_lower) {
        if let Some((lines, truncated)) = load_text_preview(path, &ext, file_size) {
            let n = lines.len();
            let line_lbl = if n == 1 { "1 line".to_string() } else { format!("{n} lines") };
            let pill = if truncated {
                format!("{line_lbl}+ · 32 KB / {}", fs_ops::fmt_size(file_size))
            } else {
                format!("{line_lbl} · {}", fs_ops::fmt_size(file_size))
            };
            let kind = QuickLookKind::Text {
                lines,
                truncated,
                total_bytes: file_size,
            };
            if let Some(c) = cache {
                c.insert(ckey, kind.clone(), pill.clone());
            }
            return (kind, pill);
        }
    }

    // 4. Other files / Videos / Audio / PDFs -> clean metadata card
    let type_label = fs_ops::type_name(name, false);
    let note = if is_quicklook_image_ext(&ext) {
        Some("Could not decode image preview".to_string())
    } else if is_quicklook_text_ext(&ext, &name_lower) {
        Some("Binary content — preview omitted".to_string())
    } else {
        None
    };
    let kind = load_metadata_preview(path, entry, icons, meta.as_ref(), note);
    let pill = format!("{} · {}", i18n::tr_dyn(&type_label), fs_ops::fmt_size(file_size));
    (kind, pill)
}

fn format_item_count(count: usize, truncated: bool) -> String {
    let loc = i18n::active_locale();
    if loc != "en" {
        let base = crate::status_info::format_count_for(&loc, count);
        return if truncated { format!("{base}+") } else { base };
    }
    if truncated {
        format!("{count}+ items")
    } else if count == 1 {
        "1 item".to_string()
    } else {
        format!("{count} items")
    }
}

/// Decode raster (PNG/JPG/WEBP/BMP/GIF/ICO) or SVG image directly in Rust with aspect-fit sizing.
pub fn decode_quicklook_image(
    path: &Path,
    max_w: u32,
    max_h: u32,
) -> Option<(IconPixmap, u32, u32, bool)> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 {
        return None;
    }
    let ext = fs_ops::ext_of(path.file_name().and_then(|s| s.to_str()).unwrap_or(""));
    let mw = max_w.max(32);
    let mh = max_h.max(32);

    if ext == "svg" {
        if meta.len() > MAX_SVG_BYTES {
            return None;
        }
        let bytes = fs::read(path).ok()?;
        let svg_dims = parse_svg_dimensions(&bytes);
        let sz = mw.max(mh).clamp(64, 512);
        let mut pix = icon_loader::decode_svg_bytes(&bytes, sz)?;
        let (orig_w, orig_h) = svg_dims
            .map(|(w, h)| ((w.round() as u32).max(1), (h.round() as u32).max(1)))
            .unwrap_or((pix.w, pix.h));
        if let Some((sw, sh)) = svg_dims {
            pix = crop_svg_letterbox(pix, sw, sh);
        }
        if pix.w > mw || pix.h > mh {
            let (dw, dh) = aspect_fit_dims(pix.w, pix.h, mw, mh);
            pix = downscale_rgba_fit(&pix.rgba, pix.w, pix.h, dw, dh);
        }
        let has_alpha = pixmap_has_transparency(&pix);
        return Some((pix, orig_w, orig_h, has_alpha));
    }

    if meta.len() > MAX_IMAGE_FILE_BYTES {
        return None;
    }
    let (orig_w, orig_h, rgba) = decode_raster_rgba(path)?;
    let (dw, dh) = if orig_w <= mw && orig_h <= mh {
        (orig_w, orig_h)
    } else {
        aspect_fit_dims(orig_w, orig_h, mw, mh)
    };
    let pix = if dw == orig_w && dh == orig_h {
        IconPixmap {
            w: orig_w,
            h: orig_h,
            rgba,
        }
    } else {
        downscale_rgba_fit(&rgba, orig_w, orig_h, dw, dh)
    };
    let has_alpha = pixmap_has_transparency(&pix);
    Some((pix, orig_w, orig_h, has_alpha))
}

fn decode_raster_rgba(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut limits = Limits::default();
        limits.max_image_width = Some(MAX_IMAGE_DIM);
        limits.max_image_height = Some(MAX_IMAGE_DIM);
        limits.max_alloc = Some(MAX_IMAGE_RGBA_BYTES);

        let mut reader = ImageReader::open(path).ok()?;
        reader.limits(limits.clone());
        let dyn_img = match reader.decode() {
            Ok(img) => img,
            Err(_) => {
                let mut guessed = ImageReader::new(BufReader::new(File::open(path).ok()?))
                    .with_guessed_format()
                    .ok()?;
                guessed.limits(limits);
                guessed.decode().ok()?
            }
        };
        let (w, h) = dyn_img.dimensions();
        if w == 0 || h == 0 || w > MAX_IMAGE_DIM || h > MAX_IMAGE_DIM {
            return None;
        }
        let rgba_bytes = u64::from(w).checked_mul(u64::from(h))?.checked_mul(4)?;
        if rgba_bytes > MAX_IMAGE_RGBA_BYTES {
            return None;
        }
        Some((w, h, dyn_img.into_rgba8().into_raw()))
    }))
    .ok()
    .flatten()
}

/// Compute `(dst_w, dst_h)` inside `(max_w, max_h)` preserving aspect ratio.
pub fn aspect_fit_dims(sw: u32, sh: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if sw == 0 || sh == 0 || max_w == 0 || max_h == 0 {
        return (1, 1);
    }
    let scale = (max_w as f32 / sw as f32).min(max_h as f32 / sh as f32);
    let dw = ((sw as f32 * scale).round() as u32).clamp(1, max_w);
    let dh = ((sh as f32 * scale).round() as u32).clamp(1, max_h);
    (dw, dh)
}

/// Fast premultiplied area-average downscale into straight RGBA8 `(dw, dh)`.
fn downscale_rgba_fit(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> IconPixmap {
    if dw == sw && dh == sh {
        return IconPixmap {
            w: sw,
            h: sh,
            rgba: src.to_vec(),
        };
    }
    let sw_u = sw as usize;
    let dw_u = dw as usize;
    let dh_u = dh as usize;
    let mut out = vec![0u8; dw_u * dh_u * 4];
    for dy in 0..dh_u {
        let sy0 = ((dy * sh as usize) / dh_u).min(sh as usize - 1);
        let sy1 = (((dy + 1) * sh as usize).div_ceil(dh_u)).clamp(sy0 + 1, sh as usize);
        let step_y = ((sy1 - sy0) / 3).max(1);
        for dx in 0..dw_u {
            let sx0 = ((dx * sw_u) / dw_u).min(sw_u - 1);
            let sx1 = (((dx + 1) * sw_u).div_ceil(dw_u)).clamp(sx0 + 1, sw_u);
            let step_x = ((sx1 - sx0) / 3).max(1);

            let mut acc_r = 0u64;
            let mut acc_g = 0u64;
            let mut acc_b = 0u64;
            let mut acc_a = 0u64;
            let mut cnt = 0u64;

            let mut sy = sy0;
            while sy < sy1 {
                let row = sy * sw_u;
                let mut sx = sx0;
                while sx < sx1 {
                    let off = (row + sx) * 4;
                    if off + 3 < src.len() {
                        let a = u64::from(src[off + 3]);
                        acc_r += u64::from(src[off]) * a;
                        acc_g += u64::from(src[off + 1]) * a;
                        acc_b += u64::from(src[off + 2]) * a;
                        acc_a += a;
                        cnt += 1;
                    }
                    sx += step_x;
                }
                sy += step_y;
            }
            if cnt == 0 || acc_a == 0 {
                continue;
            }
            let avg_a = (acc_a / cnt).min(255) as u8;
            if avg_a == 0 {
                continue;
            }
            let di = (dy * dw_u + dx) * 4;
            out[di] = (acc_r / acc_a).min(255) as u8;
            out[di + 1] = (acc_g / acc_a).min(255) as u8;
            out[di + 2] = (acc_b / acc_a).min(255) as u8;
            out[di + 3] = avg_a;
        }
    }
    IconPixmap {
        w: dw,
        h: dh,
        rgba: out,
    }
}

fn pixmap_has_transparency(pix: &IconPixmap) -> bool {
    pix.rgba.as_chunks::<4>().0.iter().any(|px| px[3] < 250)
}

fn parse_svg_dimensions(bytes: &[u8]) -> Option<(f32, f32)> {
    let head_len = bytes.len().min(4096);
    let text = std::str::from_utf8(&bytes[..head_len]).ok()?;
    let lower = text.to_ascii_lowercase();
    let start = lower.find("<svg")?;
    let end = lower[start..].find('>')? + start;
    let tag = &text[start..end];

    let parse_len_attr = |attr: &str| -> Option<f32> {
        let tag_low = tag.to_ascii_lowercase();
        let mut idx = 0;
        while let Some(pos) = tag_low[idx..].find(attr) {
            let abs = idx + pos;
            let prev_ok = abs == 0
                || tag_low.as_bytes()[abs - 1].is_ascii_whitespace()
                || tag_low.as_bytes()[abs - 1] == b'<';
            let after = abs + attr.len();
            if prev_ok && tag_low[after..].trim_start().starts_with('=') {
                let eq = tag[after..].find('=')? + after;
                let rest = tag[eq + 1..].trim_start();
                let quote = rest.chars().next()?;
                if quote == '"' || quote == '\'' {
                    let inner = &rest[quote.len_utf8()..];
                    let close = inner.find(quote)?;
                    let val = inner[..close].trim();
                    if val.ends_with('%') {
                        return None;
                    }
                    let num_s = val
                        .trim_end_matches("px")
                        .trim_end_matches("pt")
                        .trim();
                    if let Ok(v) = num_s.parse::<f32>() {
                        if v.is_finite() && v > 0.0 {
                            return Some(v);
                        }
                    }
                }
            }
            idx = after;
        }
        None
    };

    if let (Some(w), Some(h)) = (parse_len_attr("width"), parse_len_attr("height")) {
        return Some((w, h));
    }

    let tag_low = tag.to_ascii_lowercase();
    if let Some(pos) = tag_low.find("viewbox") {
        let rest = tag[pos + "viewbox".len()..].trim_start();
        if let Some(after_eq) = rest.strip_prefix('=') {
            let after_eq = after_eq.trim_start();
            if let Some(q) = after_eq.chars().next().filter(|c| *c == '"' || *c == '\'') {
                let inner = &after_eq[q.len_utf8()..];
                if let Some(close) = inner.find(q) {
                    let nums: Vec<f32> = inner[..close]
                        .split(|c: char| c.is_ascii_whitespace() || c == ',')
                        .filter(|s| !s.is_empty())
                        .filter_map(|s| s.parse::<f32>().ok())
                        .collect();
                    if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
                        return Some((nums[2], nums[3]));
                    }
                }
            }
        }
    }
    None
}

fn crop_svg_letterbox(pix: IconPixmap, sw: f32, sh: f32) -> IconPixmap {
    if sw <= 0.0 || sh <= 0.0 || (sw - sh).abs() < 0.5 || pix.w == 0 || pix.h == 0 {
        return pix;
    }
    let sz = pix.w.min(pix.h) as f32;
    let scale = (sz / sw).min(sz / sh);
    let dw = (sw * scale).round().max(1.0) as u32;
    let dh = (sh * scale).round().max(1.0) as u32;
    let ox = (((sz - sw * scale) * 0.5).floor().max(0.0) as u32).min(pix.w - 1);
    let oy = (((sz - sh * scale) * 0.5).floor().max(0.0) as u32).min(pix.h - 1);
    let cw = dw.min(pix.w - ox).max(1);
    let ch = dh.min(pix.h - oy).max(1);
    if cw == pix.w && ch == pix.h {
        return pix;
    }
    let mut out = vec![0u8; (cw as usize) * (ch as usize) * 4];
    let src_stride = (pix.w as usize) * 4;
    let dst_stride = (cw as usize) * 4;
    for y in 0..ch as usize {
        let s0 = (oy as usize + y) * src_stride + (ox as usize) * 4;
        let d0 = y * dst_stride;
        out[d0..d0 + dst_stride].copy_from_slice(&pix.rgba[s0..s0 + dst_stride]);
    }
    IconPixmap {
        w: cw,
        h: ch,
        rgba: out,
    }
}

/// Check if a byte slice looks like binary data (contains NUL or high ratio of control bytes).
pub fn is_likely_binary(buf: &[u8]) -> bool {
    if buf.is_empty() {
        return false;
    }
    if buf.contains(&0) {
        return true;
    }
    let ctrl_count = buf
        .iter()
        .filter(|&&b| (b < 0x09) || (b > 0x0d && b < 0x20) || b == 0x7f)
        .count();
    ctrl_count >= 4 && ctrl_count * 100 / buf.len() > 15
}

/// Read at most `MAX_TEXT_BYTES` (32 KB) safely, decode with UTF-8 lossy, and classify lines.
///
/// Refuses FIFOs/sockets/devices and opens with `O_NONBLOCK` + post-open metadata verification so
/// pressing Space on a named pipe never hangs Explorer.
pub fn load_text_preview(path: &Path, ext: &str, file_size: u64) -> Option<(Vec<TextLine>, bool)> {
    let pre = fs::metadata(path).ok()?;
    if !pre.is_file() {
        return None;
    }
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    if !f.metadata().ok().is_some_and(|m| m.is_file()) {
        return None;
    }
    let mut buf = Vec::with_capacity(MAX_TEXT_BYTES.min(file_size as usize).max(256));
    f.take(MAX_TEXT_BYTES as u64).read_to_end(&mut buf).ok()?;
    if is_likely_binary(&buf) {
        return None;
    }
    let truncated = file_size > buf.len() as u64;
    let text = String::from_utf8_lossy(&buf);
    let lines = classify_text_lines(ext, &text);
    Some((lines, truncated))
}

fn sanitize_line_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(MAX_LINE_DISPLAY_CHARS));
    let mut chars_added = 0usize;
    let mut cut = false;
    for ch in raw.chars() {
        if chars_added >= MAX_LINE_DISPLAY_CHARS {
            cut = true;
            break;
        }
        match ch {
            '\r' => {}
            '\t' => {
                for _ in 0..4 {
                    if chars_added >= MAX_LINE_DISPLAY_CHARS {
                        cut = true;
                        break;
                    }
                    out.push(' ');
                    chars_added += 1;
                }
            }
            c if c.is_control() => {
                out.push(' ');
                chars_added += 1;
            }
            c => {
                out.push(c);
                chars_added += 1;
            }
        }
    }
    if cut {
        out.push('…');
    }
    out
}

fn classify_text_lines(ext: &str, text: &str) -> Vec<TextLine> {
    let mut out = Vec::new();
    let mut in_block_comment = false;
    let mut in_html_comment = false;

    for raw in text.lines() {
        let clean = sanitize_line_text(raw);
        let tr = clean.trim_start();
        let kind = match ext {
            "md" => {
                if tr.starts_with('#') {
                    TextLineKind::Heading
                } else if tr.starts_with("<!--") || in_html_comment {
                    if tr.contains("<!--") && !tr.contains("-->") {
                        in_html_comment = true;
                    } else if tr.contains("-->") {
                        in_html_comment = false;
                    }
                    TextLineKind::Comment
                } else {
                    TextLineKind::Normal
                }
            }
            "toml" | "ini" | "conf" | "cfg" | "desktop" | "service" => {
                if tr.starts_with('[') && tr.trim_end().ends_with(']') {
                    TextLineKind::Heading
                } else if tr.starts_with('#') || tr.starts_with(';') {
                    TextLineKind::Comment
                } else {
                    TextLineKind::Normal
                }
            }
            "py" | "sh" | "bash" | "zsh" | "fish" | "yaml" | "yml" | "env" | "gitignore"
            | "gitattributes" => {
                if tr.starts_with("#!") || ((ext == "yaml" || ext == "yml") && (tr == "---" || tr == "...")) {
                    TextLineKind::Heading
                } else if tr.starts_with('#') {
                    TextLineKind::Comment
                } else {
                    TextLineKind::Normal
                }
            }
            "html" | "htm" | "xml" => {
                if in_html_comment {
                    if tr.contains("-->") {
                        in_html_comment = false;
                    }
                    TextLineKind::Comment
                } else if tr.starts_with("<!--") {
                    if !tr.contains("-->") {
                        in_html_comment = true;
                    }
                    TextLineKind::Comment
                } else if tr.to_ascii_lowercase().starts_with("<!doctype") {
                    TextLineKind::Heading
                } else {
                    TextLineKind::Normal
                }
            }
            "sql" => {
                if in_block_comment {
                    if tr.contains("*/") {
                        in_block_comment = false;
                    }
                    TextLineKind::Comment
                } else if tr.starts_with("--") {
                    TextLineKind::Comment
                } else if tr.starts_with("/*") {
                    if !tr.contains("*/") {
                        in_block_comment = true;
                    }
                    TextLineKind::Comment
                } else {
                    TextLineKind::Normal
                }
            }
            "rs" | "c" | "h" | "cpp" | "hpp" | "cc" | "hh" | "js" | "ts" | "jsx" | "tsx"
            | "css" | "go" | "java" | "kt" => {
                if in_block_comment {
                    if tr.contains("*/") {
                        in_block_comment = false;
                    }
                    TextLineKind::Comment
                } else if tr.starts_with("//") {
                    TextLineKind::Comment
                } else if tr.starts_with("/*") {
                    if !tr.contains("*/") {
                        in_block_comment = true;
                    }
                    TextLineKind::Comment
                } else if matches!(ext, "c" | "h" | "cpp" | "hpp" | "cc" | "hh") && tr.starts_with('#') {
                    TextLineKind::Heading
                } else {
                    TextLineKind::Normal
                }
            }
            "log" => {
                if tr.starts_with('#') {
                    TextLineKind::Comment
                } else if tr.starts_with("===") || tr.starts_with("---") {
                    TextLineKind::Heading
                } else {
                    TextLineKind::Normal
                }
            }
            _ => {
                if tr.starts_with('#') || tr.starts_with("//") {
                    TextLineKind::Comment
                } else {
                    TextLineKind::Normal
                }
            }
        };
        out.push(TextLine { text: clean, kind });
    }
    out
}

fn build_archive_kind(
    _path: &Path,
    file_size: u64,
    res: Option<Result<std::sync::Arc<archive_fs::ArchiveIndex>, String>>,
) -> (QuickLookKind, String) {
    match res {
        None => {
            let kind = QuickLookKind::Archive {
                summary: i18n::tr("Reading archive contents...").to_owned(),
                file_count: 0,
                dir_count: 0,
                total_bytes: 0,
                packed_bytes: file_size,
                encrypted: false,
                loading: true,
                error: None,
                entries: Vec::new(),
            };
            let pill = format!("{} · {}", i18n::tr("Archive"), fs_ops::fmt_size(file_size));
            (kind, pill)
        }
        Some(Err(err)) => {
            let kind = QuickLookKind::Archive {
                summary: format!("{}: {err}", i18n::tr("Error")),
                file_count: 0,
                dir_count: 0,
                total_bytes: 0,
                packed_bytes: file_size,
                encrypted: false,
                loading: false,
                error: Some(err),
                entries: Vec::new(),
            };
            let pill = format!("{} · {}", i18n::tr("Archive"), fs_ops::fmt_size(file_size));
            (kind, pill)
        }
        Some(Ok(index)) => {
            let members = &index.members;
            let file_count = members.iter().filter(|m| !m.is_dir).count();
            let dir_count = members.iter().filter(|m| m.is_dir).count();
            let total_bytes: u64 = members.iter().map(|m| m.size).sum();
            let packed_bytes: u64 = members.iter().map(|m| m.packed).sum();
            let encrypted = members.iter().any(|m| m.encrypted);

            let is_en = i18n::active_locale() == "en";
            let summary = if is_en {
                let mut s = format!(
                    "{file_count} {}, {dir_count} {} — {} uncompressed",
                    if file_count == 1 { "file" } else { "files" },
                    if dir_count == 1 { "folder" } else { "folders" },
                    fs_ops::fmt_size(total_bytes)
                );
                if packed_bytes > 0 {
                    s.push_str(&format!(" ({} packed)", fs_ops::fmt_size(packed_bytes)));
                }
                if encrypted {
                    s.push_str(" [Encrypted]");
                }
                s
            } else {
                let mut s = format!(
                    "{} — {}: {}",
                    crate::status_info::format_count_for(&i18n::active_locale(), file_count + dir_count),
                    i18n::tr("Uncompressed"),
                    fs_ops::fmt_size(total_bytes)
                );
                if packed_bytes > 0 {
                    s.push_str(&format!(" ({})", fs_ops::fmt_size(packed_bytes)));
                }
                s
            };
            let entries = members
                .iter()
                .take(MAX_ARCHIVE_PREVIEW_ENTRIES)
                .map(|m| ArchivePreviewRow {
                    rel_path: m.rel_path.clone(),
                    is_dir: m.is_dir,
                    size: m.size,
                })
                .collect();
            let pill = if is_en {
                format!(
                    "{file_count} {} · {}",
                    if file_count == 1 { "file" } else { "files" },
                    fs_ops::fmt_size(if total_bytes > 0 { total_bytes } else { file_size })
                )
            } else {
                format!(
                    "{} · {}",
                    crate::status_info::format_count_for(&i18n::active_locale(), file_count),
                    fs_ops::fmt_size(if total_bytes > 0 { total_bytes } else { file_size })
                )
            };
            let kind = QuickLookKind::Archive {
                summary,
                file_count,
                dir_count,
                total_bytes,
                packed_bytes,
                encrypted,
                loading: false,
                error: None,
                entries,
            };
            (kind, pill)
        }
    }
}

/// Load a folder's direct item count and sorted top entries safely (`< 20 ms`).
pub fn load_folder_preview(path: &Path) -> QuickLookKind {
    let Ok(rd) = fs::read_dir(path) else {
        return QuickLookKind::Folder {
            item_count: 0,
            dir_count: 0,
            file_count: 0,
            truncated_count: false,
            entries: Vec::new(),
        };
    };

    let mut dir_count = 0usize;
    let mut file_count = 0usize;
    let mut truncated_count = false;
    let mut rows: Vec<FolderPreviewRow> = Vec::new();

    for (seen, ent_res) in rd.enumerate() {
        if seen >= MAX_FOLDER_SCAN_ENTRIES {
            truncated_count = true;
            break;
        }
        let Ok(ent) = ent_res else {
            continue;
        };
        let name = ent.file_name().to_string_lossy().into_owned();
        let ent_path = ent.path();
        let ft = ent.file_type().ok();
        let is_dir = ft.as_ref().is_some_and(|t| t.is_dir()) || ent_path.is_dir();
        if is_dir {
            dir_count += 1;
        } else {
            file_count += 1;
        }
        let size = if is_dir {
            0
        } else {
            ent.metadata().map(|m| m.len()).unwrap_or(0)
        };
        let icon_name = fs_ops::icon_name_for(&ent_path, &name, is_dir);
        rows.push(FolderPreviewRow {
            name,
            is_dir,
            size,
            icon_name,
        });
    }

    rows.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| fs_ops::natural_cmp(&a.name, &b.name))
    });
    rows.truncate(MAX_FOLDER_PREVIEW_ENTRIES);

    QuickLookKind::Folder {
        item_count: dir_count + file_count,
        dir_count,
        file_count,
        truncated_count,
        entries: rows,
    }
}

/// Load metadata card (cached thumbnail if available, icon, type, size, modified date, path).
pub fn load_metadata_preview(
    path: &Path,
    entry: Option<&DirEntryItem>,
    icons: &mut ExplorerIcons,
    meta: Option<&fs::Metadata>,
    note: Option<String>,
) -> QuickLookKind {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .or_else(|| entry.map(|e| e.name.as_str()))
        .unwrap_or("File");
    let is_dir = meta
        .map(|m| m.is_dir())
        .unwrap_or_else(|| entry.is_some_and(|e| e.is_dir));
    let size = meta.map(|m| m.len()).unwrap_or_else(|| entry.map_or(0, |e| e.size));
    let mtime = meta.map(|m| m.mtime()).unwrap_or_else(|| entry.map_or(0, |e| e.mtime));
    let mode_str = meta
        .map(|m| fs_ops::filemode_string(m.mode()))
        .unwrap_or_default();
    let icon_name = entry
        .map(|e| e.icon_name.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fs_ops::icon_name_for(path, name, is_dir));
    let thumb = if !is_dir {
        icons.cached_thumb_only(path)
    } else {
        None
    };
    let type_label = entry
        .map(|e| e.kind_label.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fs_ops::type_name(name, is_dir));
    let rating = fs_ops::get_rating(path);
    QuickLookKind::Metadata {
        icon_name,
        thumb,
        type_label,
        size,
        mtime,
        path_display: path.display().to_string(),
        is_dir,
        mode_str,
        rating,
        note,
    }
}

// ---------------------------------------------------------------------------
// THANKSOS 5.0 Overlay Rendering & Hit-Testing
// ---------------------------------------------------------------------------

struct QlTheme {
    modern: bool,
    scrim_col: Rgb,
    scrim_alpha: u8,
    card_bg: Rgb,
    header_bg: Rgb,
    stage_bg: Rgb,
    pill_bg: Rgb,
    border: Rgb,
    rule: Rgb,
    text: Rgb,
    muted: Rgb,
    accent: Rgb,
    on_accent: Rgb,
    comment_ink: Rgb,
    heading_ink: Rgb,
    scroll_handle: Rgb,
    scroll_hover: Rgb,
    danger: Rgb,
}

impl QlTheme {
    fn from_palette(pal: &ExplorerPalette) -> Self {
        if pal.modern {
            let tok = &pal.tok;
            let header_bg = mix_rgb(tok.card, tok.sidebar, 0.72);
            let stage_bg = tok.canvas;
            let comment_seed = if tok.is_light {
                (54, 118, 72)
            } else {
                (118, 186, 138)
            };
            let comment_ink = theme::ensure_visible_on_bg(
                mix_rgb(tok.muted, comment_seed, 0.58),
                stage_bg,
                4.5,
            );
            let heading_ink = theme::ensure_visible_on_bg(tok.accent, stage_bg, 4.5);
            Self {
                modern: true,
                scrim_col: if tok.is_light { (22, 18, 16) } else { (0, 0, 0) },
                scrim_alpha: if tok.is_light { 96 } else { 145 },
                card_bg: tok.card,
                header_bg,
                stage_bg,
                pill_bg: tok.accent_soft,
                border: tok.border_strong,
                rule: tok.border,
                text: theme::ensure_visible_on_bg(tok.text, tok.card, 4.5),
                muted: theme::ensure_visible_on_bg(tok.muted, tok.card, 4.5),
                accent: tok.accent,
                on_accent: tok.accent_ink,
                comment_ink,
                heading_ink,
                scroll_handle: tok.border_strong,
                scroll_hover: tok.muted,
                danger: tok.danger,
            }
        } else {
            let stage_bg = pal.field;
            let comment_seed = if pal.light {
                (44, 116, 62)
            } else {
                (116, 184, 134)
            };
            let comment_ink = theme::ensure_visible_on_bg(
                mix_rgb(pal.dim, comment_seed, 0.55),
                stage_bg,
                4.5,
            );
            let heading_ink = theme::ensure_visible_on_bg(pal.link, stage_bg, 4.5);
            Self {
                modern: false,
                scrim_col: if pal.light { (20, 20, 20) } else { (0, 0, 0) },
                scrim_alpha: if pal.light { 96 } else { 140 },
                card_bg: pal.dialog,
                header_bg: pal.tabrow,
                stage_bg,
                pill_bg: pal.sel,
                border: pal.border,
                rule: pal.rule,
                text: pal.text,
                muted: pal.dim,
                accent: pal.accent,
                on_accent: pal.on_accent,
                comment_ink,
                heading_ink,
                scroll_handle: pal.scroll_handle,
                scroll_hover: pal.scroll_handle_hover,
                danger: pal.close_hover,
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_vcentered_text(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    s: &str,
    x: i32,
    box_y: i32,
    box_h: i32,
    clip_max_x: i32,
    logical_px: f32,
    scale: f32,
    role: FontRole,
    col: Rgb,
) -> i32 {
    let baseline = text.optical_baseline_y(box_y, box_h, logical_px, scale, role);
    surf.draw_text(text, x, baseline, clip_max_x, s, logical_px, scale, role, col)
}

#[allow(clippy::too_many_arguments)]
fn draw_action_pill_button(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    pal: &ExplorerPalette,
    th: &QlTheme,
    rect: (i32, i32, i32, i32),
    label: &str,
    kind: ButtonKind,
    hovered: bool,
    scale: f32,
) {
    let (bx, by, bw, bh) = rect;
    let thick1 = sp(1, scale).max(1);
    let fg = if th.modern {
        widgets::draw_button(
            surf,
            bx,
            by,
            bw,
            bh,
            &pal.tok,
            kind,
            WidgetState::hovered(hovered),
            scale,
        )
    } else {
        let (bg, border, ink) = match kind {
            ButtonKind::Primary => {
                let fill = if hovered {
                    mix_rgb(th.accent, (255, 255, 255), 0.14)
                } else {
                    th.accent
                };
                (fill, fill, th.on_accent)
            }
            ButtonKind::Danger => {
                let fill = if hovered { th.danger } else { pal.button };
                let ink = if hovered {
                    theme::contrast_ink(th.danger)
                } else {
                    th.text
                };
                (fill, if hovered { th.danger } else { pal.button_border }, ink)
            }
            _ => {
                let fill = if hovered { pal.button_hover } else { pal.button };
                let br = if hovered {
                    pal.button_border_hover
                } else {
                    pal.button_border
                };
                (fill, br, th.text)
            }
        };
        surf.fill_rect(bx, by, bw, bh, bg);
        if border != bg {
            surf.stroke_rect(bx, by, bw, bh, thick1, border);
        }
        ink
    };
    if !label.is_empty() {
        let tw = text.measure_width(label, 11.5, scale, FontRole::UiBold);
        let tx = bx + (bw - tw).max(0) / 2;
        draw_vcentered_text(
            surf,
            text,
            label,
            tx,
            by,
            bh,
            bx + bw - sp(4, scale),
            11.5,
            scale,
            FontRole::UiBold,
            fg,
        );
    }
}

/// Render the centered floating Quick-Look card overlay on top of the dimmed Explorer surface.
#[allow(clippy::too_many_arguments)]
pub fn render_quick_look_overlay(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    icons: &mut ExplorerIcons,
    pal: &ExplorerPalette,
    scale: f32,
    ql: &QuickLookState,
    hover_id: Option<&str>,
    bounds: (i32, i32, i32, i32),
    out: &mut LayoutOutput,
) {
    let (bx, by, bw, bh) = bounds;
    if bw <= 16 || bh <= 16 {
        return;
    }
    let th = QlTheme::from_palette(pal);
    let thick1 = sp(1, scale).max(1);

    // 1. Dimmed backdrop scrim covering Explorer window interior
    surf.blend_rect(bx, by, bw, bh, th.scrim_col, th.scrim_alpha);
    out.hits.push(HitRect {
        id: "quicklook:backdrop".into(),
        x: bx,
        y: by,
        w: bw,
        h: bh,
    });

    // 2. Centered elevated card
    let card = card_rect(bounds, scale);
    let (cx, cy, cw, ch) = card;
    out.quicklook_rect = Some(card);

    if th.modern {
        let r = thanksos_common_rs::modern_ui::ModernTokens::radius_px(pal.tok.r_card, cw, ch, scale);
        fill_rounded_rect_alpha(
            surf,
            cx - sp(2, scale),
            cy + sp(4, scale),
            cw + sp(4, scale),
            ch + sp(4, scale),
            r + sp(2, scale),
            (0, 0, 0),
            0.16,
        );
        fill_rounded_rect_alpha(
            surf,
            cx,
            cy + sp(2, scale),
            cw,
            ch + sp(2, scale),
            r,
            (0, 0, 0),
            0.22,
        );
        widgets::draw_card(surf, cx, cy, cw, ch, scale, &pal.tok);
    } else {
        let sh = sp(4, scale);
        surf.blend_rect(cx + sh, cy + sh, cw, ch, (0, 0, 0), 80);
        surf.fill_rect(cx, cy, cw, ch, th.card_bg);
        surf.stroke_rect(cx, cy, cw, ch, thick1, th.border);
    }
    out.hits.push(HitRect {
        id: "quicklook:card".into(),
        x: cx,
        y: cy,
        w: cw,
        h: ch,
    });

    let pad = sp(14, scale);
    let hdr_h = sp(44, scale);
    let ftr_h = sp(26, scale);

    // 3. Header bar (type icon, filename, metadata pill, Open pill button, × Close button)
    let inner_inset = thick1;
    if th.modern {
        let r_hdr = thanksos_common_rs::modern_ui::ModernTokens::radius_px(
            (pal.tok.r_card - 1).max(4),
            cw - inner_inset * 2,
            hdr_h,
            scale,
        );
        fill_rounded_rect(
            surf,
            cx + inner_inset,
            cy + inner_inset,
            cw - inner_inset * 2,
            hdr_h,
            r_hdr,
            th.header_bg,
        );
        // Square off bottom half of header strip so it joins the body cleanly
        let join_h = hdr_h / 2;
        surf.fill_rect(
            cx + inner_inset,
            cy + hdr_h - join_h,
            cw - inner_inset * 2,
            join_h,
            th.header_bg,
        );
    } else {
        surf.fill_rect(
            cx + inner_inset,
            cy + inner_inset,
            cw - inner_inset * 2,
            hdr_h - inner_inset,
            th.header_bg,
        );
    }
    surf.fill_rect(cx + inner_inset, cy + hdr_h - thick1, cw - inner_inset * 2, thick1, th.rule);

    // Header buttons right-to-left: × Close, Open pill
    let btn_h = sp(28, scale);
    let btn_y = cy + (hdr_h - btn_h) / 2;
    let close_w = sp(28, scale);
    let close_r = (cx + cw - pad - close_w, btn_y, close_w, btn_h);
    draw_action_pill_button(
        surf,
        text,
        pal,
        &th,
        close_r,
        "",
        ButtonKind::Danger,
        hover_id == Some("quicklook:close"),
        scale,
    );
    let x_col = if hover_id == Some("quicklook:close") {
        theme::contrast_ink(th.danger)
    } else {
        th.muted
    };
    let x_pad = sp(8, scale);
    let x_stroke = sp(2, scale).max(1);
    surf.draw_x_mark(close_r.0, close_r.1, close_r.2, close_r.3, x_pad, x_stroke, x_col);
    out.hits.push(HitRect {
        id: "quicklook:close".into(),
        x: close_r.0,
        y: close_r.1,
        w: close_r.2,
        h: close_r.3,
    });

    let open_lbl = i18n::t(MsgKey::Open);
    let open_tw = text.measure_width(open_lbl, 11.5, scale, FontRole::UiBold);
    let open_w = (open_tw + sp(24, scale)).max(sp(64, scale));
    let open_r = (close_r.0 - sp(8, scale) - open_w, btn_y, open_w, btn_h);
    draw_action_pill_button(
        surf,
        text,
        pal,
        &th,
        open_r,
        open_lbl,
        ButtonKind::Primary,
        hover_id == Some("quicklook:open"),
        scale,
    );
    out.hits.push(HitRect {
        id: "quicklook:open".into(),
        x: open_r.0,
        y: open_r.1,
        w: open_r.2,
        h: open_r.3,
    });

    // Header icon
    let ic18 = sp(18, scale) as u32;
    let icon_name = fs_ops::icon_name_for(&ql.path, &ql.name, ql.is_dir);
    let mut title_x = cx + pad;
    if let Some(pix) = icons.load(&icon_name, ic18) {
        surf.blit_icon(title_x, cy + (hdr_h - pix.h as i32) / 2, &pix);
        title_x += pix.w as i32 + sp(8, scale);
    }

    // Metadata pill + Filename
    let right_limit = open_r.0 - sp(10, scale);
    let pill_text = ql.meta_pill.as_str();
    let pill_tw = text.measure_width(pill_text, 10.5, scale, FontRole::UiRegular);
    let pill_w = pill_tw + sp(16, scale);
    let pill_h = sp(22, scale);
    let show_pill = !pill_text.is_empty() && right_limit - title_x > pill_w + sp(110, scale);
    let name_max_x = if show_pill {
        let px = right_limit - pill_w;
        let py = cy + (hdr_h - pill_h) / 2;
        if th.modern {
            let pr = thanksos_common_rs::modern_ui::ModernTokens::radius_px(
                pal.tok.r_pill,
                pill_w,
                pill_h,
                scale,
            );
            fill_rounded_rect(surf, px, py, pill_w, pill_h, pr, th.pill_bg);
        } else {
            surf.fill_rect(px, py, pill_w, pill_h, th.pill_bg);
            surf.stroke_rect(px, py, pill_w, pill_h, thick1, th.rule);
        }
        let pill_ink = theme::ensure_visible_on_bg(th.text, th.pill_bg, 4.5);
        draw_vcentered_text(
            surf,
            text,
            pill_text,
            px + sp(8, scale),
            py,
            pill_h,
            px + pill_w - sp(6, scale),
            10.5,
            scale,
            FontRole::UiRegular,
            pill_ink,
        );
        px - sp(10, scale)
    } else {
        right_limit
    };

    let name_avail = (name_max_x - title_x).max(sp(40, scale));
    let name_el = text.elide_right(&ql.name, name_avail, 13.0, scale, FontRole::UiBold);
    draw_vcentered_text(
        surf,
        text,
        &name_el,
        title_x,
        cy,
        hdr_h,
        name_max_x,
        13.0,
        scale,
        FontRole::UiBold,
        th.text,
    );

    // 4. Body Stage
    let stage_x = cx + pad;
    let stage_y = cy + hdr_h + sp(10, scale);
    let stage_w = (cw - pad * 2).max(sp(80, scale));
    let stage_h = (ch - hdr_h - ftr_h - sp(18, scale)).max(sp(60, scale));
    let stage = (stage_x, stage_y, stage_w, stage_h);

    match &ql.kind {
        QuickLookKind::Image {
            pix,
            has_alpha,
            ..
        } => {
            render_image_body(surf, pal, &th, stage, pix, *has_alpha, scale);
        }
        QuickLookKind::Text { lines, .. } => {
            render_text_body(surf, text, pal, &th, stage, lines, ql.scroll, hover_id, scale, out);
        }
        QuickLookKind::Archive {
            summary,
            loading,
            error,
            entries,
            ..
        } => {
            render_archive_body(
                surf,
                text,
                pal,
                &th,
                stage,
                summary,
                *loading,
                error.as_deref(),
                entries,
                ql.scroll,
                hover_id,
                scale,
                out,
            );
        }
        QuickLookKind::Folder {
            item_count,
            dir_count,
            file_count,
            truncated_count,
            entries,
        } => {
            render_folder_body(
                surf,
                text,
                icons,
                pal,
                &th,
                stage,
                ql,
                *item_count,
                *dir_count,
                *file_count,
                *truncated_count,
                entries,
                hover_id,
                scale,
                out,
            );
        }
        QuickLookKind::Metadata {
            icon_name,
            thumb,
            type_label,
            size,
            mtime,
            path_display,
            is_dir,
            mode_str,
            rating,
            note,
        } => {
            render_metadata_body(
                surf,
                text,
                icons,
                pal,
                &th,
                stage,
                icon_name,
                thumb.as_ref(),
                type_label,
                *size,
                *mtime,
                path_display,
                *is_dir,
                mode_str,
                *rating,
                note.as_deref(),
                hover_id,
                scale,
                out,
            );
        }
    }

    // 5. Subtle Footer Bar (item index counter + navigation hint)
    let ftr_y = cy + ch - ftr_h;
    surf.fill_rect(cx + inner_inset, ftr_y, cw - inner_inset * 2, thick1, th.rule);

    let mut left_parts: Vec<String> = Vec::new();
    if ql.list_len > 0 {
        left_parts.push(format!("{} / {}", ql.list_pos + 1, ql.list_len));
    }
    match &ql.kind {
        QuickLookKind::Image { pix, orig_w, orig_h, .. } => {
            if *orig_w > pix.w || *orig_h > pix.h {
                left_parts.push(format!("{orig_w} \u{00d7} {orig_h} fit"));
            } else {
                left_parts.push("1:1".to_string());
            }
        }
        QuickLookKind::Text { truncated: true, total_bytes, .. } => {
            left_parts.push(format!("First 32 KB of {}", fs_ops::fmt_size(*total_bytes)));
        }
        _ => {}
    }
    let left_hint = left_parts.join("  ·  ");
    let right_hint = if i18n::active_locale() == "en" {
        "↑↓←→ Navigate  ·  Space / Esc Close".to_string()
    } else {
        format!("↑↓←→  ·  Space / Esc: {}", i18n::tr("Close"))
    };
    let rw = text.measure_width(&right_hint, 10.5, scale, FontRole::UiRegular);
    let rx = (cx + cw - pad - rw).max(cx + pad);
    if !left_hint.is_empty() && rx - (cx + pad) > sp(60, scale) {
        draw_vcentered_text(
            surf,
            text,
            &left_hint,
            cx + pad,
            ftr_y,
            ftr_h,
            rx - sp(10, scale),
            10.5,
            scale,
            FontRole::UiRegular,
            th.muted,
        );
    }
    let r_avail = (cx + cw - pad - (cx + pad)).max(sp(40, scale));
    let rel = text.elide_right(&right_hint, r_avail, 10.5, scale, FontRole::UiRegular);
    let rel_w = text.measure_width(&rel, 10.5, scale, FontRole::UiRegular);
    draw_vcentered_text(
        surf,
        text,
        &rel,
        cx + cw - pad - rel_w,
        ftr_y,
        ftr_h,
        cx + cw - pad,
        10.5,
        scale,
        FontRole::UiRegular,
        th.muted,
    );
}

fn draw_stage_box(
    surf: &mut ShmSurface,
    pal: &ExplorerPalette,
    th: &QlTheme,
    stage: (i32, i32, i32, i32),
    scale: f32,
) {
    let (sx, sy, sw, sh) = stage;
    let thick1 = sp(1, scale).max(1);
    if th.modern {
        let r = thanksos_common_rs::modern_ui::ModernTokens::radius_px(
            (pal.tok.r_card - 4).max(6),
            sw,
            sh,
            scale,
        );
        widgets::draw_panel(surf, sx, sy, sw, sh, th.stage_bg, th.rule, r, scale);
    } else {
        surf.fill_rect(sx, sy, sw, sh, th.stage_bg);
        surf.stroke_rect(sx, sy, sw, sh, thick1, th.rule);
    }
}

fn render_image_body(
    surf: &mut ShmSurface,
    pal: &ExplorerPalette,
    th: &QlTheme,
    stage: (i32, i32, i32, i32),
    pix: &IconPixmap,
    has_alpha: bool,
    scale: f32,
) {
    draw_stage_box(surf, pal, th, stage, scale);
    let (sx, sy, sw, sh) = stage;
    let pad = sp(10, scale);
    let avail_w = (sw - pad * 2).max(16) as u32;
    let avail_h = (sh - pad * 2).max(16) as u32;
    let fitted = if pix.w > avail_w || pix.h > avail_h {
        let (dw, dh) = aspect_fit_dims(pix.w, pix.h, avail_w, avail_h);
        Some(downscale_rgba_fit(&pix.rgba, pix.w, pix.h, dw, dh))
    } else {
        None
    };
    let draw_pix = fitted.as_ref().unwrap_or(pix);
    let ix = sx + (sw - draw_pix.w as i32) / 2;
    let iy = sy + (sh - draw_pix.h as i32) / 2;

    if has_alpha {
        let cell = sp(8, scale).max(6);
        let c_a = th.stage_bg;
        let c_b = mix_rgb(th.stage_bg, th.muted, 0.14);
        let iw = draw_pix.w as i32;
        let ih = draw_pix.h as i32;
        let mut cy = 0;
        while cy < ih {
            let rh = (ih - cy).min(cell);
            let mut cx = 0;
            while cx < iw {
                let rw = (iw - cx).min(cell);
                let alt = ((cx / cell) + (cy / cell)) % 2 == 1;
                surf.fill_rect(ix + cx, iy + cy, rw, rh, if alt { c_b } else { c_a });
                cx += cell;
            }
            cy += cell;
        }
    }
    surf.blit_icon(ix, iy, draw_pix);
    let thick1 = sp(1, scale).max(1);
    surf.stroke_rect(ix, iy, draw_pix.w as i32, draw_pix.h as i32, thick1, th.rule);
}

#[allow(clippy::too_many_arguments)]
fn render_ql_scrollbar(
    surf: &mut ShmSurface,
    pal: &ExplorerPalette,
    th: &QlTheme,
    track_x: i32,
    track_y: i32,
    track_w: i32,
    track_h: i32,
    vis_rows: usize,
    total_rows: usize,
    scroll: usize,
    hover_id: Option<&str>,
    scale: f32,
    out: &mut LayoutOutput,
) {
    let max_scroll = total_rows.saturating_sub(vis_rows);
    out.quicklook_max_scroll = max_scroll;
    out.quicklook_page_rows = vis_rows;
    if max_scroll == 0 {
        out.quicklook_sb = None;
        return;
    }
    if let Some(sb) = VScrollbar::from_counts(
        track_x,
        track_y,
        track_w,
        track_h,
        vis_rows as i32,
        total_rows as i32,
        scroll.min(max_scroll) as i32,
        VScrollbar::min_thumb_px(track_w, track_h),
        sp(16, scale).max(16),
    ) {
        if !th.modern {
            surf.fill_rect(sb.track_x, sb.track_y, sb.track_w, sb.track_h, pal.scroll_track);
        }
        let col = if hover_id == Some("quicklook:scroll") {
            th.scroll_hover
        } else {
            th.scroll_handle
        };
        let thick1 = sp(1, scale).max(1);
        let tw = (sb.track_w - thick1 * 2).max(2);
        if th.modern {
            let iw = (tw - tw / 3).max(2);
            widgets::draw_hover_pill(
                surf,
                sb.track_x + thick1 + (tw - iw) / 2,
                sb.thumb_y + 1,
                iw,
                (sb.thumb_h - 2).max(iw),
                col,
                999,
                1.0,
            );
        } else {
            surf.fill_rect(sb.track_x + thick1, sb.thumb_y, tw, sb.thumb_h, col);
        }
        out.quicklook_sb = Some(sb);
        out.hits.push(HitRect {
            id: "quicklook:scroll".into(),
            x: sb.hit_x,
            y: sb.track_y,
            w: sb.hit_w,
            h: sb.track_h,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn render_text_body(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    pal: &ExplorerPalette,
    th: &QlTheme,
    stage: (i32, i32, i32, i32),
    lines: &[TextLine],
    scroll: usize,
    hover_id: Option<&str>,
    scale: f32,
    out: &mut LayoutOutput,
) {
    draw_stage_box(surf, pal, th, stage, scale);
    let (sx, sy, sw, sh) = stage;
    let thick1 = sp(1, scale).max(1);
    let sb_w = sp(12, scale);
    let pad_v = sp(8, scale);
    let lh = sp(18, scale).max(14);
    let vis = ((sh - pad_v * 2) / lh).max(1) as usize;

    if lines.is_empty() {
        let empty_lbl = i18n::tr("(Empty)");
        draw_vcentered_text(
            surf,
            text,
            empty_lbl,
            sx + sp(14, scale),
            sy + sp(10, scale),
            lh,
            sx + sw - sp(14, scale),
            11.5,
            scale,
            FontRole::Mono,
            th.muted,
        );
        out.quicklook_max_scroll = 0;
        out.quicklook_page_rows = vis;
        return;
    }

    let max_scroll = lines.len().saturating_sub(vis);
    let eff_scroll = scroll.min(max_scroll);
    let digits = (lines.len().max(1)).to_string().len().max(3);
    let sample_num = format!("{:>width$}", 0, width = digits);
    let num_w = text.measure_width(&sample_num, 11.0, scale, FontRole::Mono);
    let gutter_w = num_w + sp(16, scale);
    let gutter_x = sx + thick1;
    let code_x = gutter_x + gutter_w + sp(10, scale);
    let has_sb = max_scroll > 0;
    let code_max_x = sx + sw - sp(10, scale) - if has_sb { sb_w } else { 0 };
    let code_avail_w = (code_max_x - code_x).max(sp(40, scale));

    // Subtle gutter background & hairline divider
    let gutter_bg = mix_rgb(th.stage_bg, th.header_bg, 0.45);
    surf.fill_rect(gutter_x, sy + thick1, gutter_w, sh - thick1 * 2, gutter_bg);
    surf.fill_rect(gutter_x + gutter_w, sy + thick1, thick1, sh - thick1 * 2, th.rule);

    let mut ly = sy + pad_v;
    for (idx, line) in lines.iter().enumerate().skip(eff_scroll).take(vis) {
        let num = format!("{:>width$}", idx + 1, width = digits);
        draw_vcentered_text(
            surf,
            text,
            &num,
            gutter_x + sp(8, scale),
            ly,
            lh,
            gutter_x + gutter_w - sp(6, scale),
            11.0,
            scale,
            FontRole::Mono,
            th.muted,
        );
        let col = match line.kind {
            TextLineKind::Comment => th.comment_ink,
            TextLineKind::Heading => th.heading_ink,
            TextLineKind::Normal => th.text,
        };
        if !line.text.is_empty() {
            let le = text.elide_right(&line.text, code_avail_w, 11.0, scale, FontRole::Mono);
            draw_vcentered_text(
                surf,
                text,
                &le,
                code_x,
                ly,
                lh,
                code_max_x,
                11.0,
                scale,
                FontRole::Mono,
                col,
            );
        }
        ly += lh;
    }

    render_ql_scrollbar(
        surf,
        pal,
        th,
        sx + sw - sb_w - thick1,
        sy + thick1,
        sb_w,
        sh - thick1 * 2,
        vis,
        lines.len(),
        eff_scroll,
        hover_id,
        scale,
        out,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_archive_body(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    pal: &ExplorerPalette,
    th: &QlTheme,
    stage: (i32, i32, i32, i32),
    summary: &str,
    loading: bool,
    error: Option<&str>,
    entries: &[ArchivePreviewRow],
    scroll: usize,
    hover_id: Option<&str>,
    scale: f32,
    out: &mut LayoutOutput,
) {
    draw_stage_box(surf, pal, th, stage, scale);
    let (sx, sy, sw, sh) = stage;
    let thick1 = sp(1, scale).max(1);
    let sum_h = sp(32, scale);
    let sb_w = sp(12, scale);

    surf.fill_rect(sx + thick1, sy + thick1, sw - thick1 * 2, sum_h, th.header_bg);
    surf.fill_rect(sx + thick1, sy + sum_h, sw - thick1 * 2, thick1, th.rule);

    let sum_el = text.elide_right(summary, sw - sp(24, scale), 11.5, scale, FontRole::UiBold);
    draw_vcentered_text(
        surf,
        text,
        &sum_el,
        sx + sp(12, scale),
        sy + thick1,
        sum_h - thick1,
        sx + sw - sp(12, scale),
        11.5,
        scale,
        FontRole::UiBold,
        if error.is_some() { th.danger } else { th.text },
    );

    let list_y = sy + sum_h + sp(4, scale);
    let list_h = (sh - sum_h - sp(8, scale)).max(sp(30, scale));
    let rh = sp(20, scale).max(16);
    let vis = (list_h / rh).max(1) as usize;

    if loading || error.is_some() || entries.is_empty() {
        let read_lbl = i18n::tr("Reading archive contents...");
        let empty_lbl = i18n::tr("Empty archive (0 entries)");
        let msg = if loading {
            read_lbl
        } else {
            error.unwrap_or(empty_lbl.as_ref())
        };
        let msg_el = text.elide_right(msg, sw - sp(28, scale), 11.5, scale, FontRole::UiRegular);
        draw_vcentered_text(
            surf,
            text,
            &msg_el,
            sx + sp(14, scale),
            list_y + sp(8, scale),
            rh,
            sx + sw - sp(14, scale),
            11.5,
            scale,
            FontRole::UiRegular,
            th.muted,
        );
        out.quicklook_max_scroll = 0;
        out.quicklook_page_rows = vis;
        return;
    }

    let max_scroll = entries.len().saturating_sub(vis);
    let eff_scroll = scroll.min(max_scroll);
    let has_sb = max_scroll > 0;
    let right_pad = sp(12, scale) + if has_sb { sb_w } else { 0 };
    let size_col_w = sp(84, scale);
    let path_x = sx + sp(12, scale) + size_col_w + sp(10, scale);
    let path_max_x = sx + sw - right_pad;

    let mut ry = list_y;
    for row in entries.iter().skip(eff_scroll).take(vis) {
        let (tag, tag_col) = if row.is_dir {
            ("[DIR]".to_string(), th.heading_ink)
        } else {
            (fs_ops::fmt_size(row.size), th.muted)
        };
        let tag_w = text.measure_width(&tag, 10.5, scale, FontRole::Mono);
        let tag_x = (sx + sp(12, scale) + size_col_w - tag_w).max(sx + sp(8, scale));
        draw_vcentered_text(
            surf,
            text,
            &tag,
            tag_x,
            ry,
            rh,
            sx + sp(12, scale) + size_col_w,
            10.5,
            scale,
            FontRole::Mono,
            tag_col,
        );
        let display_rel = if row.is_dir && !row.rel_path.ends_with('/') {
            format!("{}/", row.rel_path)
        } else {
            row.rel_path.clone()
        };
        let rel_el = text.elide_right(
            &display_rel,
            (path_max_x - path_x).max(sp(40, scale)),
            11.0,
            scale,
            FontRole::Mono,
        );
        draw_vcentered_text(
            surf,
            text,
            &rel_el,
            path_x,
            ry,
            rh,
            path_max_x,
            11.0,
            scale,
            FontRole::Mono,
            th.text,
        );
        ry += rh;
    }

    render_ql_scrollbar(
        surf,
        pal,
        th,
        sx + sw - sb_w - thick1,
        sy + sum_h + thick1,
        sb_w,
        sh - sum_h - thick1 * 2,
        vis,
        entries.len(),
        eff_scroll,
        hover_id,
        scale,
        out,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_folder_body(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    icons: &mut ExplorerIcons,
    pal: &ExplorerPalette,
    th: &QlTheme,
    stage: (i32, i32, i32, i32),
    ql: &QuickLookState,
    item_count: usize,
    dir_count: usize,
    file_count: usize,
    truncated_count: bool,
    entries: &[FolderPreviewRow],
    hover_id: Option<&str>,
    scale: f32,
    out: &mut LayoutOutput,
) {
    draw_stage_box(surf, pal, th, stage, scale);
    let (sx, sy, sw, sh) = stage;
    let thick1 = sp(1, scale).max(1);
    let sum_h = sp(54, scale);
    let sb_w = sp(12, scale);

    surf.fill_rect(sx + thick1, sy + thick1, sw - thick1 * 2, sum_h, th.header_bg);
    surf.fill_rect(sx + thick1, sy + sum_h, sw - thick1 * 2, thick1, th.rule);

    let ic32 = sp(32, scale) as u32;
    let folder_ic = fs_ops::icon_name_for(&ql.path, &ql.name, true);
    let mut tx = sx + sp(12, scale);
    if let Some(pix) = icons.load(&folder_ic, ic32) {
        surf.blit_icon(tx, sy + (sum_h - pix.h as i32) / 2, &pix);
        tx += pix.w as i32 + sp(10, scale);
    }

    let is_en = i18n::active_locale() == "en";
    let summary_top = if item_count == 0 {
        i18n::tr("Empty folder").to_owned()
    } else if is_en {
        format!(
            "{} ({dir_count} {}, {file_count} {})",
            format_item_count(item_count, truncated_count),
            if dir_count == 1 { "folder" } else { "folders" },
            if file_count == 1 { "file" } else { "files" },
        )
    } else {
        format_item_count(item_count, truncated_count)
    };
    let top_el = text.elide_right(&summary_top, sx + sw - sp(12, scale) - tx, 12.0, scale, FontRole::UiBold);
    draw_vcentered_text(
        surf,
        text,
        &top_el,
        tx,
        sy + sp(6, scale),
        sp(20, scale),
        sx + sw - sp(12, scale),
        12.0,
        scale,
        FontRole::UiBold,
        th.text,
    );
    let path_str = ql.path.display().to_string();
    let path_el = text.elide_right(&path_str, sx + sw - sp(12, scale) - tx, 10.5, scale, FontRole::UiRegular);
    draw_vcentered_text(
        surf,
        text,
        &path_el,
        tx,
        sy + sp(26, scale),
        sp(18, scale),
        sx + sw - sp(12, scale),
        10.5,
        scale,
        FontRole::UiRegular,
        th.muted,
    );

    let list_y = sy + sum_h + sp(4, scale);
    let list_h = (sh - sum_h - sp(8, scale)).max(sp(30, scale));
    let rh = sp(24, scale).max(18);
    let vis = (list_h / rh).max(1) as usize;

    if entries.is_empty() {
        let empty_msg = i18n::tr("This folder is empty");
        draw_vcentered_text(
            surf,
            text,
            empty_msg,
            sx + sp(14, scale),
            list_y + sp(8, scale),
            rh,
            sx + sw - sp(14, scale),
            11.5,
            scale,
            FontRole::UiRegular,
            th.muted,
        );
        out.quicklook_max_scroll = 0;
        out.quicklook_page_rows = vis;
        return;
    }

    let max_scroll = entries.len().saturating_sub(vis);
    let eff_scroll = ql.scroll.min(max_scroll);
    let has_sb = max_scroll > 0;
    let right_limit = sx + sw - sp(14, scale) - if has_sb { sb_w } else { 0 };
    let ic16 = sp(16, scale) as u32;

    let mut ry = list_y;
    for row in entries.iter().skip(eff_scroll).take(vis) {
        let mut nx = sx + sp(12, scale);
        if let Some(pix) = icons.load(&row.icon_name, ic16) {
            surf.blit_icon(nx, ry + (rh - pix.h as i32) / 2, &pix);
            nx += pix.w as i32 + sp(8, scale);
        }
        let folder_lbl = i18n::tr("Folder");
        let right_lbl = if row.is_dir {
            folder_lbl.to_owned()
        } else {
            fs_ops::fmt_size(row.size)
        };
        let rw = text.measure_width(&right_lbl, 11.0, scale, FontRole::UiRegular);
        let name_max_x = (right_limit - rw - sp(12, scale)).max(nx + sp(30, scale));
        let name_el = text.elide_right(&row.name, name_max_x - nx, 11.5, scale, FontRole::UiRegular);
        draw_vcentered_text(
            surf,
            text,
            &name_el,
            nx,
            ry,
            rh,
            name_max_x,
            11.5,
            scale,
            FontRole::UiRegular,
            th.text,
        );
        draw_vcentered_text(
            surf,
            text,
            &right_lbl,
            right_limit - rw,
            ry,
            rh,
            right_limit,
            11.0,
            scale,
            FontRole::UiRegular,
            th.muted,
        );
        ry += rh;
    }

    render_ql_scrollbar(
        surf,
        pal,
        th,
        sx + sw - sb_w - thick1,
        sy + sum_h + thick1,
        sb_w,
        sh - sum_h - thick1 * 2,
        vis,
        entries.len(),
        eff_scroll,
        hover_id,
        scale,
        out,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_metadata_body(
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    icons: &mut ExplorerIcons,
    pal: &ExplorerPalette,
    th: &QlTheme,
    stage: (i32, i32, i32, i32),
    icon_name: &str,
    thumb: Option<&IconPixmap>,
    type_label: &str,
    size: u64,
    mtime: i64,
    path_display: &str,
    is_dir: bool,
    mode_str: &str,
    rating: u8,
    note: Option<&str>,
    hover_id: Option<&str>,
    scale: f32,
    out: &mut LayoutOutput,
) {
    draw_stage_box(surf, pal, th, stage, scale);
    let (sx, sy, sw, sh) = stage;
    out.quicklook_max_scroll = 0;
    out.quicklook_page_rows = 0;
    out.quicklook_sb = None;

    let pad = sp(22, scale);
    let preview_box = sp(148, scale).min((sw / 3).max(sp(96, scale))).min((sh - pad * 2).max(sp(80, scale)));
    let px = sx + pad;
    let py = sy + (sh - preview_box) / 2;

    if let Some(pix) = thumb {
        let fitted = if pix.w > preview_box as u32 || pix.h > preview_box as u32 {
            let (dw, dh) = aspect_fit_dims(pix.w, pix.h, preview_box as u32, preview_box as u32);
            Some(downscale_rgba_fit(&pix.rgba, pix.w, pix.h, dw, dh))
        } else {
            None
        };
        let dp = fitted.as_ref().unwrap_or(pix);
        let ix = px + (preview_box - dp.w as i32) / 2;
        let iy = py + (preview_box - dp.h as i32) / 2;
        surf.blit_icon(ix, iy, dp);
    } else if let Some(pix) = icons.load(icon_name, sp(96, scale) as u32) {
        let ix = px + (preview_box - pix.w as i32) / 2;
        let iy = py + (preview_box - pix.h as i32) / 2;
        surf.blit_icon(ix, iy, &pix);
    }

    let info_x = px + preview_box + sp(24, scale);
    let info_max_x = sx + sw - pad;
    let info_w = (info_max_x - info_x).max(sp(120, scale));
    let is_en = i18n::active_locale() == "en";

    let k_type = format!("{}:", i18n::tr("Type"));
    let k_size = format!("{}:", i18n::tr("Size"));
    let k_mod = format!("{}:", i18n::tr("Modified"));
    let k_path = if is_en {
        "Path:".to_string()
    } else {
        i18n::tr("File path:").to_owned()
    };
    let k_perm = format!("{}:", i18n::tr("Permissions"));
    let k_rat = format!("{}:", i18n::tr("Rating"));
    let k_note = if is_en {
        "Note:".to_string()
    } else {
        format!("{}:", i18n::tr("Details"))
    };

    let mut rows: Vec<(String, String)> = vec![(k_type, i18n::tr_dyn(type_label).into_owned())];
    if !is_dir {
        rows.push((
            k_size,
            format!("{} ({})", fs_ops::fmt_size(size), fs_ops::fmt_bytes_full(size)),
        ));
    }
    if mtime > 0 {
        rows.push((k_mod, fs_ops::fmt_mtime(mtime)));
    }
    rows.push((k_path, path_display.to_string()));
    if !mode_str.is_empty() {
        rows.push((k_perm, mode_str.to_string()));
    }
    if rating > 0 {
        rows.push((k_rat, "★".repeat(rating as usize)));
    }
    if let Some(n) = note {
        rows.push((k_note, i18n::tr_dyn(n).into_owned()));
    }

    let mut lbl_w = sp(90, scale);
    for (k, _) in &rows {
        lbl_w = lbl_w.max(text.measure_width(k, 12.0, scale, FontRole::UiRegular) + sp(12, scale));
    }
    lbl_w = lbl_w.min((info_w * 45) / 100);
    let val_x = info_x + lbl_w;
    let val_w = (info_max_x - val_x).max(sp(60, scale));

    let row_h = sp(24, scale);
    let btn_h = sp(32, scale);
    let total_block_h = (rows.len() as i32) * row_h + sp(16, scale) + btn_h;
    let mut ry = (sy + (sh - total_block_h) / 2).max(sy + pad);

    for (k, v) in &rows {
        if ry + row_h + btn_h + sp(12, scale) > sy + sh {
            break;
        }
        draw_vcentered_text(
            surf,
            text,
            k,
            info_x,
            ry,
            row_h,
            val_x - sp(6, scale),
            12.0,
            scale,
            FontRole::UiRegular,
            th.muted,
        );
        let ve = text.elide_right(v, val_w, 12.0, scale, FontRole::UiRegular);
        draw_vcentered_text(
            surf,
            text,
            &ve,
            val_x,
            ry,
            row_h,
            info_max_x,
            12.0,
            scale,
            FontRole::UiRegular,
            th.text,
        );
        ry += row_h;
    }

    let open_lbl = i18n::t(MsgKey::Open);
    let open_tw = text.measure_width(open_lbl, 11.5, scale, FontRole::UiBold);
    let open_w = (open_tw + sp(32, scale)).clamp(sp(88, scale), info_w);
    let open_y = (ry + sp(14, scale)).min(sy + sh - pad - btn_h);
    let open_r = (info_x, open_y, open_w, btn_h);
    draw_action_pill_button(
        surf,
        text,
        pal,
        th,
        open_r,
        open_lbl,
        ButtonKind::Primary,
        hover_id == Some("quicklook:open_body"),
        scale,
    );
    out.hits.push(HitRect {
        id: "quicklook:open_body".into(),
        x: open_r.0,
        y: open_r.1,
        w: open_r.2,
        h: open_r.3,
    });
}

#[cfg(test)]
#[path = "../tests/unit/src/quicklook__tests.rs"]
mod tests;
