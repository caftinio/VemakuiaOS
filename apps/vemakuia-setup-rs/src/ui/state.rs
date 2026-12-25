//! The wizard's model: every choice of the six pages, the rules that enable "Next", the plan it
//! builds and the install progress. No X11 here, so all of it is unit tested.

use crate::plan::{
    self, validate_plan, AccountConfig, InstallPlan, MonitorMode, OobeConfig, PlanSummaryStep, RegionConfig, RootFs,
    TargetMode, KB_SWITCHES, MIN_ROOT_PART_BYTES,
};
use crate::probe::{DiskInfo, PartInfo, SystemProbe};
use crate::runner::{ProgressEvent, STAGES};
use crate::system;

/// The six steps of the rail.
pub const STEPS: [&str; 6] = ["Welcome & Look", "Region & Keyboard", "Disk & Partitions", "Your Account", "Review & Confirm", "Installing"];
pub const STEP_WELCOME: usize = 0;
pub const STEP_REGION: usize = 1;
pub const STEP_DISK: usize = 2;
pub const STEP_ACCOUNT: usize = 3;
pub const STEP_REVIEW: usize = 4;
pub const STEP_INSTALL: usize = 5;

/// Scales on the first page.
pub const SCALE_PILLS: [f64; 4] = [1.0, 1.25, 1.5, 2.0];

/// Time zones offered as one-click picks.
pub const TZ_QUICK: &[(&str, &str)] = &[
    ("Europe/Kyiv", "Kyiv"),
    ("America/New_York", "New York"),
    ("Europe/London", "London"),
    ("Europe/Berlin", "Berlin"),
    ("Etc/UTC", "UTC"),
];

/// Keyboard quick presets: (label, main layout, second layout).
pub const KB_PRESETS: &[(&str, &str, Option<&str>)] = &[
    ("English (US) only", "us", None),
    ("English (US) + Ukrainian", "us", Some("ua")),
];

/// The two languages first in the list and as quick picks.
pub const LANG_QUICK: &[&str] = &["en_US.UTF-8", "uk_UA.UTF-8"];

/// Flagship quick-pick language codes on Step 1 (canonical BCP-47 tags from `vemakuia_common_rs::i18n`).
pub const LANG_FLAGSHIP_CODES: &[&str] = &["en", "uk", "de", "fr", "es", "pl", "ja"];

/// Number of visible rows in the Step 1 scrollable 50-language list.
pub const LANG_LIST_VISIBLE_ROWS: usize = 4;

/// System requirements (README 6): disk and RAM as the kernel counts it.
pub const REQ_DISK_GB: f64 = 18.0;
pub const REQ_RAM_GIB: f64 = 2.8;

/// Character range `[lo, hi)` of the word (or whitespace / punctuation run) containing `char_idx`.
pub fn word_bounds_at(s: &str, char_idx: usize) -> (usize, usize) {
    let chars: Vec<char> = s.chars().collect();
    let n = chars.len();
    if n == 0 {
        return (0, 0);
    }
    let idx = char_idx.min(n - 1);
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let target_word = is_word(chars[idx]);
    let target_ws = chars[idx].is_whitespace();
    let same_class = |c: char| {
        if target_word {
            is_word(c)
        } else if target_ws {
            c.is_whitespace()
        } else {
            !is_word(c) && !c.is_whitespace()
        }
    };
    let mut lo = idx;
    while lo > 0 && same_class(chars[lo - 1]) {
        lo -= 1;
    }
    let mut hi = idx + 1;
    while hi < n && same_class(chars[hi]) {
        hi += 1;
    }
    (lo, hi)
}

/// A one-line text input with caret and selection support.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextField {
    pub text: String,
    /// Caret position in characters.
    pub cursor: usize,
    /// Selection anchor in characters when a selection or mouse drag is active.
    pub sel_anchor: Option<usize>,
    /// True when the entire non-empty text is selected (kept in sync with `sel_anchor`).
    pub all: bool,
}

impl TextField {
    pub fn with(t: &str) -> Self {
        TextField { text: t.into(), cursor: t.chars().count(), sel_anchor: None, all: false }
    }

    pub fn set(&mut self, t: &str) {
        self.text = t.into();
        self.cursor = t.chars().count();
        self.sel_anchor = None;
        self.all = false;
    }

    fn byte(&self, ci: usize) -> usize {
        self.text.char_indices().nth(ci).map_or(self.text.len(), |(b, _)| b)
    }

    pub fn len(&self) -> usize {
        self.text.chars().count()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Active selection range `(lo, hi)` in characters, if non-empty.
    pub fn sel_range(&self) -> Option<(usize, usize)> {
        let n = self.len();
        let cur = self.cursor.min(n);
        if let Some(a) = self.sel_anchor {
            let a = a.min(n);
            if a != cur {
                return Some((a.min(cur), a.max(cur)));
            }
        }
        if self.all && n > 0 {
            return Some((0, n));
        }
        None
    }

    fn sync_all(&mut self) {
        let n = self.len();
        self.cursor = self.cursor.min(n);
        if let Some(a) = self.sel_anchor {
            self.sel_anchor = Some(a.min(n));
        }
        self.all = n > 0 && self.sel_range() == Some((0, n));
    }

    /// Currently selected slice, if any.
    pub fn selected_text(&self) -> Option<&str> {
        let (lo, hi) = self.sel_range()?;
        let lo_b = self.byte(lo);
        let hi_b = self.byte(hi);
        Some(&self.text[lo_b..hi_b])
    }

    /// Clear any active selection without moving the caret.
    pub fn clear_selection(&mut self) {
        self.sel_anchor = None;
        self.all = false;
    }

    /// Delete the active selection and place the caret at its start. Returns `true` if deleted.
    pub fn delete_selection(&mut self) -> bool {
        let Some((lo, hi)) = self.sel_range() else {
            return false;
        };
        let lo_b = self.byte(lo);
        let hi_b = self.byte(hi);
        self.text.replace_range(lo_b..hi_b, "");
        self.cursor = lo;
        self.sel_anchor = None;
        self.all = false;
        true
    }

    pub fn insert(&mut self, ch: char) {
        if ch.is_control() {
            return;
        }
        self.delete_selection();
        if self.len() >= 128 {
            return;
        }
        let cur = self.cursor.min(self.len());
        let b = self.byte(cur);
        self.text.insert(b, ch);
        self.cursor = cur + 1;
        self.clear_selection();
    }

    /// Insert a single-line string (replaces selection, drops control chars, obeys 128-char cap).
    pub fn insert_str(&mut self, s: &str) {
        let filtered: String = s.chars().filter(|c| !c.is_control()).collect();
        if filtered.is_empty() && !s.is_empty() {
            return;
        }
        self.delete_selection();
        let mut cur = self.cursor.min(self.len());
        for ch in filtered.chars() {
            if self.len() >= 128 {
                break;
            }
            let b = self.byte(cur);
            self.text.insert(b, ch);
            cur += 1;
        }
        self.cursor = cur;
        self.clear_selection();
    }

    pub fn backspace(&mut self) {
        if self.delete_selection() {
            return;
        }
        let cur = self.cursor.min(self.len());
        if cur > 0 {
            let b = self.byte(cur - 1);
            self.text.remove(b);
            self.cursor = cur - 1;
            self.clear_selection();
        }
    }

    pub fn delete(&mut self) {
        if self.delete_selection() {
            return;
        }
        let n = self.len();
        let cur = self.cursor.min(n);
        if cur < n {
            let b = self.byte(cur);
            self.text.remove(b);
            self.cursor = cur;
            self.clear_selection();
        }
    }

    /// Move the caret to `pos` (in characters), optionally extending the selection.
    pub fn move_cursor(&mut self, pos: usize, extend_sel: bool) {
        let n = self.len();
        let cur = self.cursor.min(n);
        let next = pos.min(n);
        if extend_sel {
            if self.sel_anchor.is_none() {
                let anchor = if self.all && n > 0 {
                    if next == 0 { n } else { 0 }
                } else {
                    cur
                };
                self.sel_anchor = Some(anchor);
            }
            self.cursor = next;
            if self.sel_anchor == Some(self.cursor) {
                self.sel_anchor = None;
            }
            self.sync_all();
        } else {
            self.cursor = next;
            self.clear_selection();
        }
    }

    pub fn move_left(&mut self, extend_sel: bool) {
        let cur = self.cursor.min(self.len());
        if extend_sel {
            self.move_cursor(cur.saturating_sub(1), true);
        } else if let Some((lo, _)) = self.sel_range() {
            self.move_cursor(lo, false);
        } else {
            self.move_cursor(cur.saturating_sub(1), false);
        }
    }

    pub fn move_right(&mut self, extend_sel: bool) {
        let n = self.len();
        let cur = self.cursor.min(n);
        if extend_sel {
            self.move_cursor((cur + 1).min(n), true);
        } else if let Some((_, hi)) = self.sel_range() {
            self.move_cursor(hi, false);
        } else {
            self.move_cursor((cur + 1).min(n), false);
        }
    }

    pub fn move_home(&mut self, extend_sel: bool) {
        self.move_cursor(0, extend_sel);
    }

    pub fn move_end(&mut self, extend_sel: bool) {
        self.move_cursor(self.len(), extend_sel);
    }

    /// Jump one word left (`dir < 0`) or right (`dir > 0`), optionally extending the selection.
    pub fn move_word(&mut self, dir: i32, extend_sel: bool) {
        let chars: Vec<char> = self.text.chars().collect();
        let n = chars.len();
        let mut target = self.cursor.min(n);
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        if dir < 0 {
            while target > 0 && chars[target - 1].is_whitespace() {
                target -= 1;
            }
            if target > 0 {
                let start_word = is_word(chars[target - 1]);
                while target > 0 && !chars[target - 1].is_whitespace() && is_word(chars[target - 1]) == start_word {
                    target -= 1;
                }
            }
        } else if dir > 0 {
            while target < n && chars[target].is_whitespace() {
                target += 1;
            }
            if target < n {
                let start_word = is_word(chars[target]);
                while target < n && !chars[target].is_whitespace() && is_word(chars[target]) == start_word {
                    target += 1;
                }
            }
        }
        self.move_cursor(target, extend_sel);
    }

    pub fn left(&mut self) {
        self.move_left(false);
    }

    pub fn right(&mut self) {
        self.move_right(false);
    }

    pub fn home(&mut self) {
        self.move_home(false);
    }

    pub fn end(&mut self) {
        self.move_end(false);
    }

    pub fn select_all(&mut self) {
        let n = self.len();
        self.cursor = n;
        self.sel_anchor = (n > 0).then_some(0);
        self.all = n > 0;
    }

    /// Select the word (or whitespace/punctuation run) containing character index `idx`.
    pub fn select_word_at(&mut self, idx: usize) {
        let (lo, hi) = word_bounds_at(&self.text, idx);
        self.sel_anchor = (lo != hi).then_some(lo);
        self.cursor = hi;
        self.sync_all();
    }

    /// Begin a mouse click/drag at character index `idx`.
    pub fn start_drag(&mut self, idx: usize, extend_sel: bool) {
        let n = self.len();
        let idx = idx.min(n);
        if extend_sel {
            let cur = self.cursor.min(n);
            if self.sel_anchor.is_none() {
                self.sel_anchor = Some(cur);
            }
            self.cursor = idx;
            self.sync_all();
        } else {
            self.cursor = idx;
            self.sel_anchor = Some(idx);
            self.all = false;
        }
    }

    /// Extend an active mouse drag to character index `idx`. Returns `true` if caret moved.
    pub fn drag_to(&mut self, idx: usize) -> bool {
        let idx = idx.min(self.len());
        if idx != self.cursor {
            self.cursor = idx;
            self.sync_all();
            true
        } else {
            false
        }
    }

    /// Finish a mouse drag, collapsing a zero-width anchor.
    pub fn end_drag(&mut self) {
        if self.sel_anchor == Some(self.cursor) {
            self.sel_anchor = None;
        }
        self.sync_all();
    }

    /// Insert clipboard text (single-line: drops control characters, obeys 128-char cap).
    pub fn paste(&mut self, s: &str) {
        self.insert_str(s);
    }

    /// Delete the word before the caret (`Ctrl+Backspace`), or active selection first.
    pub fn backspace_word(&mut self) {
        if self.delete_selection() {
            return;
        }
        if self.cursor == 0 {
            return;
        }
        let end = self.cursor.min(self.len());
        self.move_word(-1, false);
        let start = self.cursor;
        let start_b = self.byte(start);
        let end_b = self.byte(end);
        self.text.replace_range(start_b..end_b, "");
        self.cursor = start;
        self.clear_selection();
    }

    /// Delete the word after the caret (`Ctrl+Delete`), or active selection first.
    pub fn delete_word(&mut self) {
        if self.delete_selection() {
            return;
        }
        let n = self.len();
        let start = self.cursor.min(n);
        if start >= n {
            return;
        }
        self.move_word(1, false);
        let end = self.cursor;
        let start_b = self.byte(start);
        let end_b = self.byte(end);
        self.text.replace_range(start_b..end_b, "");
        self.cursor = start;
        self.clear_selection();
    }

    /// The text before the caret (for placing it).
    pub fn before_cursor(&self) -> &str {
        &self.text[..self.byte(self.cursor)]
    }

    /// Slice `[lo..hi)` by character indices (clamped safely).
    pub fn slice_chars(&self, lo: usize, hi: usize) -> &str {
        let n = self.len();
        let lo = lo.min(n);
        let hi = hi.min(n).max(lo);
        &self.text[self.byte(lo)..self.byte(hi)]
    }
}

/// Text inputs of the wizard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    LangFilter,
    TzFilter,
    TestTyping,
    LuksPassphrase,
    LuksConfirm,
    FullName,
    Username,
    Hostname,
    Password,
    Confirm,
}

impl Field {
    /// True for password and LUKS2 passphrase fields, which must never copy or cut plaintext to
    /// the system clipboard.
    pub fn is_secret(self) -> bool {
        matches!(self, Field::Password | Field::Confirm | Field::LuksPassphrase | Field::LuksConfirm)
    }
}

/// Tab order of the Region & Keyboard fields on Step 2.
pub const REGION_FIELDS: [Field; 2] = [Field::TzFilter, Field::TestTyping];

/// Tab order of the LUKS2 fields on the Disk page.
pub const DISK_LUKS_FIELDS: [Field; 2] = [Field::LuksPassphrase, Field::LuksConfirm];

/// Tab order of the account page.
pub const ACCOUNT_FIELDS: [Field; 5] = [Field::FullName, Field::Username, Field::Hostname, Field::Password, Field::Confirm];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskMode {
    Erase,
    Shrink,
    Replace,
    Manual,
}

/// Lists that open over the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dropdown {
    Language,
    KbMain,
    KbExtra,
    ShrinkPart,
    ShrinkEfi,
    ManualRoot,
    ManualEfi,
    ManualHome,
    ReplaceEfi,
}

/// The manual page's three format toggles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManualSlot {
    Root,
    Efi,
    Home,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    NotStarted,
    Running,
    Failed { stage: String, error: String },
    Done,
}

/// What the installing page shows.
#[derive(Debug, Clone)]
pub struct InstallView {
    pub phase: Phase,
    pub percent: f32,
    pub stage_idx: usize,
    pub stage: String,
    pub detail: String,
    pub speed_mbs: Option<f32>,
    pub eta_secs: Option<u32>,
    pub log: Vec<String>,
    pub show_log: bool,
    pub log_scroll: usize,
    /// Shown on the installing page when the user tries to close the window mid-install.
    pub close_blocked_notice: bool,
    /// Visual feedback after clicking "Copy log" on Failed / Done log views.
    pub log_copied: bool,
}

impl Default for InstallView {
    fn default() -> Self {
        InstallView {
            phase: Phase::NotStarted,
            percent: 0.0,
            stage_idx: 0,
            stage: STAGES[0].0.into(),
            detail: String::new(),
            speed_mbs: None,
            eta_secs: None,
            log: Vec::new(),
            show_log: false,
            log_scroll: 0,
            close_blocked_notice: false,
            log_copied: false,
        }
    }
}

/// Everything the wizard knows and has been told.
#[derive(Debug, Clone)]
pub struct Wizard {
    pub probe: SystemProbe,
    pub dry_run: bool,
    pub step: usize,
    /// Furthest step reached (the rail lets the user jump back to any of them).
    pub reached: usize,
    // page 1
    pub locale: String,
    pub locale_code: String,
    pub install_lang_extras: bool,
    pub lang_filter: TextField,
    pub lang_scroll: usize,
    pub scale: f64,
    pub recommended_scale: f64,
    pub light: bool,
    pub modern: bool,
    pub apply_live_display: bool,
    pub monitors: Vec<MonitorMode>,
    // page 2
    pub timezone: String,
    pub tz_filter: TextField,
    pub tz_scroll: usize,
    pub kb_main: String,
    pub kb_extra: Option<String>,
    pub kb_switch: String,
    /// The user changed time zone / keyboard by hand: a new language no longer overrides them.
    pub region_touched: bool,
    pub test_typing: TextField,
    // page 3
    pub disk: Option<String>,
    /// First visible disk index when `disks.len() >= 4`, clamped `0..=disks.len().saturating_sub(3)`.
    pub disk_scroll: usize,
    pub mode: DiskMode,
    pub root_fs: RootFs,
    /// Whether Btrfs is offered in the filesystem picker (disabled by Ext4-only live profiles).
    pub allow_btrfs: bool,
    pub shrink_part: Option<String>,
    pub shrink_vemakuia_bytes: u64,
    pub shrink_efi: Option<String>,
    pub replace_part: Option<String>,
    /// First visible Replace candidate index when `replace_candidates().len() > 4`.
    pub replace_scroll: usize,
    pub efi_part: Option<String>,
    pub manual_root: Option<String>,
    pub manual_format_root: bool,
    pub manual_efi: Option<String>,
    pub manual_format_efi: bool,
    pub manual_home: Option<String>,
    pub manual_format_home: bool,
    pub encrypt_luks2: bool,
    pub luks_passphrase: TextField,
    pub luks_confirm: TextField,
    pub show_luks_passphrase: bool,
    /// `true` while background `probe_enrich_slow` is in flight; cleared when matching enrichment
    /// arrives or finishes.
    pub probe_enriching: bool,
    /// A short note under the disk page's title (partition editor opened, disks refreshed).
    pub disk_status: Option<String>,
    // page 4
    pub full_name: TextField,
    pub username: TextField,
    pub hostname: TextField,
    pub password: TextField,
    pub confirm: TextField,
    pub username_edited: bool,
    pub hostname_edited: bool,
    pub show_password: bool,
    pub autologin: bool,
    // page 5
    pub confirm_erase: bool,
    pub review_scroll: usize,
    // page 6
    pub install: InstallView,
    // UI
    pub focus: Option<Field>,
    pub dropdown: Option<Dropdown>,
    pub dd_scroll: usize,
    /// Two-click confirmation state for "Cancel" on Steps 2–5.
    pub confirm_cancel: bool,
    /// Two-click confirmation state for "Restart now" on the Done page.
    pub confirm_restart: bool,
    /// Live Caps Lock modifier state (updated from X11 events) for password/LUKS warnings.
    pub caps_lock: bool,
    all_zones: Vec<String>,
}

/// Full time zone list: the curated one plus the system's `zone1970.tab`, never a zone of an
/// excluded country, sorted.
pub fn load_timezones(zone_tab: Option<&str>) -> Vec<String> {
    let mut v: Vec<String> = system::TIMEZONES.iter().map(|s| s.to_string()).collect();
    if let Some(t) = zone_tab {
        for l in t.lines().filter(|l| !l.starts_with('#')) {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() < 3 || f[0].split(',').any(|c| c == "RU") {
                continue;
            }
            if system::timezone_well_formed(f[2]) {
                v.push(f[2].to_string());
            }
        }
    }
    v.retain(|z| system::timezone_well_formed(z) && z != "Europe/Simferopol");
    v.sort();
    v.dedup();
    v
}

/// `America/Argentina/Buenos_Aires` -> (`Buenos Aires`, `America / Argentina`).
pub fn tz_parts(tz: &str) -> (String, String) {
    match tz.rsplit_once('/') {
        Some((region, city)) => (city.replace('_', " "), region.replace('/', " / ")),
        None => (tz.replace('_', " "), String::new()),
    }
}

/// The name of a keyboard layout code.
pub fn kb_name(code: &str) -> String {
    system::KEYBOARDS.iter().find(|k| k.code == code).map_or_else(|| code.to_string(), |k| k.name.to_string())
}

/// The label of a switch choice.
pub fn switch_label(v: &str) -> &'static str {
    KB_SWITCHES.iter().find(|s| s.0 == v).map_or("Custom", |s| s.1)
}

/// `1.0` -> `100 %`.
pub fn pct(s: f64) -> String {
    format!("{:.0} %", s * 100.0)
}

/// A size as people read it (`1 TB`, `512 GB`, `272 MB`), in decimal units like disk labels.
pub fn human_size(b: u64) -> String {
    let b = b as f64;
    if b >= 1e12 {
        format!("{:.1} TB", b / 1e12).replace(".0 ", " ")
    } else if b >= 1e9 {
        format!("{:.0} GB", b / 1e9)
    } else {
        format!("{:.0} MB", b / 1e6)
    }
}

/// `nvme` -> `NVMe`.
pub fn transport_label(d: &DiskInfo) -> &'static str {
    match d.transport.as_str() {
        "nvme" => "NVMe",
        "sata" | "ata" => "SATA",
        "usb" => "USB",
        "mmc" => "SD / eMMC",
        "virtio" | "" if d.path.starts_with("/dev/vd") => "Virtual",
        "scsi" => "SCSI",
        _ if d.path.contains("nvme") => "NVMe",
        _ => "Disk",
    }
}

/// What a partition holds, for badges and the bar: `efi`, `linux`, `other`.
pub fn part_kind(p: &PartInfo) -> &'static str {
    if p.is_esp {
        "efi"
    } else if matches!(p.fstype.as_str(), "ext4" | "ext3" | "ext2" | "btrfs" | "xfs" | "f2fs" | "swap") {
        "linux"
    } else {
        "other"
    }
}

const GENERIC_OS_HINTS: &[&str] = &[
    "EFI system",
    "Reserved (other system)",
    "Recovery",
    "BIOS boot",
    "NTFS data / other system",
    "exFAT data",
    "FAT data",
    "Linux file system",
    "Linux swap",
    "Encrypted (LUKS)",
    "LVM volume",
    "Live medium",
];

/// Returns a specific detected OS name on `p` (e.g. from `os-prober`), ignoring generic filesystem descriptions.
pub fn detected_os_hint(p: &PartInfo) -> Option<&str> {
    let h = p.os_hint.as_deref()?.trim();
    if h.is_empty() || h.eq_ignore_ascii_case(&p.fstype) || GENERIC_OS_HINTS.contains(&h) {
        None
    } else {
        Some(h)
    }
}

/// Short badges for what a disk holds: detected OS names first, falling back to `NTFS`, `Linux`, `EFI`, `Live`.
pub fn disk_badges(d: &DiskInfo) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |s: &str| {
        if !out.iter().any(|x| x == s) {
            out.push(s.to_string());
        }
    };
    for p in &d.partitions {
        if let Some(os) = detected_os_hint(p) {
            push(os);
            continue;
        }
        let hint = p.os_hint.as_deref().unwrap_or("");
        if p.fstype == "ntfs" || p.fstype == "ntfs3" {
            push("NTFS");
        } else if hint.to_ascii_lowercase().contains("linux") || matches!(p.fstype.as_str(), "ext4" | "btrfs" | "xfs") {
            push("Linux");
        } else if p.is_esp {
            push("EFI");
        } else if p.fstype == "iso9660" {
            push("Live");
        }
    }
    out
}

impl Wizard {
    pub fn new(probe: SystemProbe, dry_run: bool, monitors: Vec<MonitorMode>, detected_scale: f64) -> Self {
        let recommended = monitors
            .iter()
            .find(|m| m.primary)
            .or(monitors.first())
            .map(|m| crate::ui::display::recommended_scale(m.w, m.h, m.mm_w, m.mm_h))
            .or_else(|| probe.screen_res.map(|(w, h)| crate::ui::display::recommended_scale(w, h, 0, 0)))
            .unwrap_or(1.0);
        let scale = if (detected_scale - 1.0).abs() > 0.01 { nearest_pill(detected_scale) } else { nearest_pill(recommended) };
        let r = system::default_region();
        let zones = load_timezones(std::fs::read_to_string("/usr/share/zoneinfo/zone1970.tab").ok().as_deref());
        let mut w = Wizard {
            probe,
            dry_run,
            step: 0,
            reached: 0,
            locale: r.locale.clone(),
            locale_code: vemakuia_common_rs::i18n::DEFAULT_LOCALE.into(),
            install_lang_extras: false,
            lang_filter: TextField::default(),
            lang_scroll: 0,
            scale,
            recommended_scale: nearest_pill(recommended),
            light: false,
            modern: false,
            apply_live_display: !monitors.is_empty(),
            monitors,
            timezone: r.timezone.clone(),
            tz_filter: TextField::default(),
            tz_scroll: 0,
            kb_main: r.kb_layout.clone(),
            kb_extra: r.kb_extra.clone(),
            kb_switch: r.kb_switch.clone(),
            region_touched: false,
            test_typing: TextField::default(),
            disk: None,
            disk_scroll: 0,
            mode: DiskMode::Erase,
            root_fs: RootFs::Ext4,
            allow_btrfs: crate::runner::profile_allows_btrfs(),
            shrink_part: None,
            shrink_vemakuia_bytes: crate::shrink::MIN_VEMAKUIA_BYTES,
            shrink_efi: None,
            replace_part: None,
            replace_scroll: 0,
            efi_part: None,
            manual_root: None,
            manual_format_root: true,
            manual_efi: None,
            manual_format_efi: false,
            manual_home: None,
            manual_format_home: false,
            encrypt_luks2: false,
            luks_passphrase: TextField::default(),
            luks_confirm: TextField::default(),
            show_luks_passphrase: false,
            probe_enriching: false,
            disk_status: None,
            full_name: TextField::default(),
            username: TextField::default(),
            hostname: TextField::default(),
            password: TextField::default(),
            confirm: TextField::default(),
            username_edited: false,
            hostname_edited: false,
            show_password: false,
            autologin: false,
            confirm_erase: false,
            review_scroll: 0,
            install: InstallView::default(),
            focus: None,
            dropdown: None,
            dd_scroll: 0,
            confirm_cancel: false,
            confirm_restart: false,
            caps_lock: false,
            all_zones: zones,
        };
        let first = w.selectable_disks().first().map(|d| d.path.clone());
        if let Some(d) = first {
            w.select_disk(&d);
        }
        w
    }

    // ------------------------------------------------------------------ page 1

    /// Translate a UI chrome key for the currently selected installer language.
    pub fn tr(&self, key: vemakuia_common_rs::i18n::MsgKey) -> &'static str {
        vemakuia_common_rs::i18n::t_for(&self.locale_code, key)
    }

    /// Translate an English phrase for the currently selected installer language.
    pub fn tr_s(&self, key: &'static str) -> &'static str {
        vemakuia_common_rs::i18n::tr_locale(&self.locale_code, key)
    }

    /// Full 111-language catalog from `vemakuia_common_rs::i18n` (strictly zero Russian).
    pub fn i18n_languages() -> &'static [vemakuia_common_rs::i18n::LocaleMeta] {
        vemakuia_common_rs::i18n::LOCALES
    }

    /// Metadata of the currently selected UI language.
    pub fn active_locale_meta(&self) -> &'static vemakuia_common_rs::i18n::LocaleMeta {
        vemakuia_common_rs::i18n::resolve_locale(&self.locale_code)
    }

    /// Filtered 111-language list matching `self.lang_filter` against native name, English name,
    /// BCP-47 code, POSIX locale, or `"rtl"` (for right-to-left scripts).
    pub fn languages_filtered(&self) -> Vec<&'static vemakuia_common_rs::i18n::LocaleMeta> {
        let q = self.lang_filter.text.trim().to_lowercase();
        Self::i18n_languages()
            .iter()
            .filter(|m| m.code == "en" || vemakuia_common_rs::i18n::has_external_pack(m.code))
            .filter(|m| {
                q.is_empty()
                    || m.native_name.to_lowercase().contains(&q)
                    || m.english_name.to_lowercase().contains(&q)
                    || m.code.to_lowercase().contains(&q)
                    || m.posix_locale.to_lowercase().contains(&q)
                    || (m.rtl && "rtl".contains(&q))
            })
            .collect()
    }

    /// Keep the selected language inside the visible Step 1 list window.
    pub fn scroll_lang_to_selection(&mut self) {
        let list = self.languages_filtered();
        if let Some(i) = list.iter().position(|m| m.code == self.locale_code) {
            if i < self.lang_scroll {
                self.lang_scroll = i;
            } else if i >= self.lang_scroll + LANG_LIST_VISIBLE_ROWS {
                self.lang_scroll = i.saturating_sub(LANG_LIST_VISIBLE_ROWS - 1);
            }
        }
    }

    /// Select an installer language by BCP-47 tag (`"uk"`, `"de"`, `"ja"`, `"zh-Hant"`, ...) or
    /// POSIX locale (`"uk_UA.UTF-8"`). Blocked (`ru*`) and unknown tags are ignored.
    pub fn set_locale(&mut self, code: &str) {
        let Some(meta) = vemakuia_common_rs::i18n::try_resolve_locale(code) else {
            return;
        };
        let raw_posix = if system::is_known_locale(code) { code } else { meta.posix_locale };
        let target_posix = system::glibc_posix_locale(raw_posix);
        if !system::locale_allowed(target_posix) {
            return;
        }
        let prev_code = self.locale_code.clone();
        self.locale_code = meta.code.to_string();
        self.locale = target_posix.to_string();
        if meta.code != prev_code {
            self.install_lang_extras =
                crate::system::language_extra_pack(meta.code).is_some() && self.probe.online;
        }
        if !self.region_touched {
            if let Some(r) = system::region_for_locale(target_posix).or_else(|| system::region_for_locale(meta.code)) {
                self.timezone = r.timezone;
                self.kb_main = r.kb_layout;
                self.kb_extra = r.kb_extra;
                self.scroll_tz_to_selection();
            }
        }
        self.scroll_lang_to_selection();
    }

    /// Commit Enter in `LangFilter`: keep current selection if still in the filtered list;
    /// otherwise pick the first match. Returns `true` if the locale changed.
    pub fn commit_lang_filter(&mut self) -> bool {
        let langs = self.languages_filtered();
        if langs.iter().any(|m| m.code == self.locale_code) {
            self.scroll_lang_to_selection();
            return false;
        }
        if let Some(code) = langs.first().map(|m| m.code) {
            self.set_locale(code);
            return true;
        }
        false
    }

    /// Commit Enter in `TzFilter`: keep current selection if still in the filtered list;
    /// otherwise pick the first match. Returns `true` if the timezone changed.
    pub fn commit_tz_filter(&mut self) -> bool {
        let zones = self.zones_filtered();
        if zones.iter().any(|z| *z == self.timezone) {
            self.scroll_tz_to_selection();
            return false;
        }
        if let Some(z) = zones.first().map(|z| z.to_string()) {
            self.set_timezone(&z);
            self.scroll_tz_to_selection();
            return true;
        }
        false
    }

    /// Toggle downloading optional CJK / complex-script IME & fonts extras on Step 1.
    /// Disabled when offline (`!self.probe.online`).
    pub fn toggle_lang_extras(&mut self) {
        if self.probe.online && crate::system::language_extra_pack(&self.locale_code).is_some() {
            self.install_lang_extras = !self.install_lang_extras;
            self.confirm_erase = false;
        }
    }

    pub fn locale_label(code: &str) -> String {
        if let Some(l) = system::LOCALES.iter().find(|l| l.code == code) {
            return lang_display(l).0;
        }
        if let Some(m) = vemakuia_common_rs::i18n::try_resolve_locale(code) {
            return m.native_name.to_string();
        }
        code.to_string()
    }

    /// The language list: English (US), Ukrainian, then the rest alphabetically by English name.
    pub fn languages() -> Vec<&'static system::LocaleChoice> {
        let mut v: Vec<&system::LocaleChoice> = system::LOCALES.iter().collect();
        v.sort_by_key(|l| (LANG_QUICK.iter().position(|q| *q == l.code).unwrap_or(9), l.english));
        v
    }

    pub fn primary_monitor(&self) -> Option<&MonitorMode> {
        self.monitors.iter().find(|m| m.primary).or(self.monitors.first())
    }

    /// Hardware checks of the welcome page: (label, ok).
    pub fn hardware_chips(&self) -> Vec<(String, bool)> {
        let p = &self.probe;
        let mut v = vec![(if p.uefi { "UEFI".to_string() } else { "BIOS (legacy)".to_string() }, true)];
        if p.ram_gb > 0.0 {
            let ok = p.ram_gb >= REQ_RAM_GIB;
            v.push((if ok { format!("{:.0} GB RAM", p.ram_gb) } else { format!("{:.1} GB RAM — {REQ_RAM_GIB} GB needed", p.ram_gb) }, ok));
        }
        if !p.gpu_vendor.is_empty() && p.gpu_vendor != "unknown" {
            let g = match p.gpu_vendor.as_str() {
                "amd" => "AMD".to_string(),
                "nvidia" => "NVIDIA".to_string(),
                "intel" => "Intel".to_string(),
                "virtio" | "qxl" | "vmware" | "virtualbox" => "Virtual".to_string(),
                other => {
                    let mut c = other.chars();
                    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
                }
            };
            v.push((format!("{g} graphics"), true));
        }
        if let Some(m) = self.primary_monitor() {
            v.push((crate::ui::display::describe(m), true));
        } else if let Some((w, h)) = p.screen_res {
            v.push((format!("{w} × {h}"), true));
        }
        let big = self.probe.target_disks().any(|d| d.size_bytes as f64 >= REQ_DISK_GB * 1e9);
        if !big {
            v.push((format!("No disk of {REQ_DISK_GB:.0} GB or more"), false));
        }
        v
    }

    // ------------------------------------------------------------------ page 2

    pub fn zones_filtered(&self) -> Vec<&str> {
        let f = self.tz_filter.text.trim().to_lowercase().replace(' ', "_");
        self.all_zones.iter().map(String::as_str).filter(|z| f.is_empty() || z.to_lowercase().contains(&f)).collect()
    }

    pub fn set_timezone(&mut self, tz: &str) {
        self.timezone = tz.into();
        self.region_touched = true;
    }

    /// Put the chosen zone into view in the list.
    pub fn scroll_tz_to_selection(&mut self) {
        let list = self.zones_filtered();
        if let Some(i) = list.iter().position(|z| *z == self.timezone) {
            self.tz_scroll = i.saturating_sub(3);
        }
    }

    pub fn set_kb_preset(&mut self, i: usize) {
        if let Some((_, main, extra)) = KB_PRESETS.get(i) {
            self.kb_main = main.to_string();
            self.kb_extra = extra.map(String::from);
            self.region_touched = true;
        }
    }

    pub fn kb_preset_active(&self) -> Option<usize> {
        KB_PRESETS.iter().position(|(_, m, x)| *m == self.kb_main && x.map(String::from) == self.kb_extra)
    }

    pub fn set_kb_main(&mut self, code: &str) {
        self.kb_main = code.into();
        if self.kb_extra.as_deref() == Some(code) {
            self.kb_extra = None;
        }
        self.region_touched = true;
    }

    pub fn set_kb_extra(&mut self, code: Option<&str>) {
        self.kb_extra = code.filter(|c| *c != self.kb_main).map(String::from);
        self.region_touched = true;
    }

    pub fn region(&self) -> RegionConfig {
        RegionConfig {
            locale: self.locale.clone(),
            timezone: self.timezone.clone(),
            kb_layout: self.kb_main.clone(),
            kb_extra: self.kb_extra.clone(),
            kb_switch: self.kb_switch.clone(),
        }
    }

    // ------------------------------------------------------------------ page 3

    /// Disks shown (every disk; locked ones dimmed).
    pub fn disks(&self) -> Vec<&DiskInfo> {
        self.probe.disks.iter().collect()
    }

    pub fn disk_locked(&self, d: &DiskInfo) -> Option<&'static str> {
        if d.is_live_media || self.probe.live_disk.as_deref() == Some(d.path.as_str()) {
            Some("Live USB")
        } else if d.is_active_root || self.probe.active_root_disk.as_deref() == Some(d.path.as_str()) {
            Some("In use")
        } else if d.size_bytes < plan::MIN_DISK_BYTES {
            Some("Too small")
        } else {
            None
        }
    }

    pub fn selectable_disks(&self) -> Vec<&DiskInfo> {
        self.probe.disks.iter().filter(|d| self.disk_locked(d).is_none()).collect()
    }

    pub fn selected_disk(&self) -> Option<&DiskInfo> {
        self.disk.as_deref().and_then(|p| self.probe.disk(p))
    }

    /// True when any non-selected, non-live disk appears to contain another OS
    /// (either a detected `os_hint` or an NTFS / Linux partition).
    pub fn other_disk_has_os(&self) -> bool {
        let sel = self.disk.as_deref();
        self.probe.disks.iter().any(|d| {
            sel != Some(d.path.as_str())
                && !d.is_live_media
                && self.probe.live_disk.as_deref() != Some(d.path.as_str())
                && d.partitions.iter().any(|p| {
                    detected_os_hint(p).is_some()
                        || matches!(p.fstype.as_str(), "ntfs" | "ntfs3" | "ext4" | "btrfs" | "xfs")
                })
        })
    }

    /// Move the Shrink split handle left (`delta_handle_right_gib < 0`, giving VemakuiaOS more space)
    /// or right (`delta_handle_right_gib > 0`, giving the existing OS more space) by whole GiB steps.
    pub fn step_shrink(&mut self, delta_handle_right_gib: i64) -> bool {
        let Some(b) = self.selected_shrink_bounds() else { return false };
        let cur = b.clamp_vemakuia(self.shrink_vemakuia_bytes) as i128;
        let delta_vemakuia = -(delta_handle_right_gib as i128) * (crate::plan::GIB as i128);
        let next = b.clamp_vemakuia((cur + delta_vemakuia).max(0) as u64);
        if next != self.shrink_vemakuia_bytes {
            self.shrink_vemakuia_bytes = next;
            self.confirm_erase = false;
            true
        } else {
            false
        }
    }

    /// Partitions of the selected disk eligible for non-destructive dual-boot shrinking.
    pub fn shrink_candidates(&self) -> Vec<&PartInfo> {
        self.selected_disk()
            .map(|d| d.partitions.iter().filter(|p| crate::shrink::is_shrink_eligible(p)).collect())
            .unwrap_or_default()
    }

    pub fn selected_shrink_bounds(&self) -> Option<crate::shrink::ShrinkBounds> {
        let path = self.shrink_part.as_deref()?;
        let (_, p) = self.probe.partition(path)?;
        crate::shrink::shrink_bounds(p).ok()
    }

    pub fn selected_shrink_plan(&self) -> Option<crate::shrink::ShrinkPlan> {
        let path = self.shrink_part.as_deref()?;
        let (_, p) = self.probe.partition(path)?;
        crate::shrink::shrink_plan(p, self.shrink_vemakuia_bytes).ok()
    }

    pub fn select_shrink(&mut self, path: String) {
        self.shrink_part = Some(path);
        if let Some(b) = self.selected_shrink_bounds() {
            self.shrink_vemakuia_bytes = b.preset_vemakuia(crate::shrink::ShrinkPreset::Balanced);
        }
        self.shrink_efi = self.esp_for(self.shrink_part.as_deref());
        self.confirm_erase = false;
    }

    pub fn set_shrink_vemakuia_bytes(&mut self, bytes: u64) {
        if let Some(b) = self.selected_shrink_bounds() {
            self.shrink_vemakuia_bytes = b.clamp_vemakuia(bytes);
            self.confirm_erase = false;
        }
    }

    /// Position the split handle from a normalized left fraction `0.0..=1.0` (Existing OS share).
    pub fn set_shrink_ratio(&mut self, existing_fraction: f32) {
        let Some(b) = self.selected_shrink_bounds() else { return };
        let frac = f64::from(existing_fraction.clamp(0.0, 1.0));
        let desired_existing = (b.old_aligned_bytes as f64 * frac).round() as u64;
        let desired_vemakuia = b.old_aligned_bytes.saturating_sub(desired_existing);
        self.shrink_vemakuia_bytes = b.clamp_vemakuia(desired_vemakuia);
        self.confirm_erase = false;
    }

    pub fn apply_shrink_preset(&mut self, preset: crate::shrink::ShrinkPreset) {
        if let Some(b) = self.selected_shrink_bounds() {
            self.shrink_vemakuia_bytes = b.preset_vemakuia(preset);
            self.confirm_erase = false;
        }
    }

    pub fn toggle_luks2(&mut self) {
        if self.mode != DiskMode::Erase {
            self.encrypt_luks2 = false;
            if matches!(self.focus, Some(Field::LuksPassphrase | Field::LuksConfirm)) {
                self.focus = None;
            }
            return;
        }
        self.encrypt_luks2 = !self.encrypt_luks2;
        self.confirm_erase = false;
        if !self.encrypt_luks2 && matches!(self.focus, Some(Field::LuksPassphrase | Field::LuksConfirm)) {
            self.focus = None;
        }
    }

    pub fn luks_passphrase_status(&self) -> Result<(), String> {
        if self.luks_passphrase.is_empty() {
            Err(String::new())
        } else {
            plan::validate_luks_passphrase(&self.luks_passphrase.text)
        }
    }

    pub fn luks_confirm_status(&self) -> Result<(), String> {
        if self.luks_confirm.is_empty() {
            Err(String::new())
        } else if self.luks_confirm.text != self.luks_passphrase.text {
            Err("Passphrases do not match".into())
        } else {
            Ok(())
        }
    }

    pub fn luks_strength(&self) -> plan::PassphraseStrength {
        plan::passphrase_strength(&self.luks_passphrase.text)
    }

    /// Partitions of the selected disk that can take the system.
    pub fn replace_candidates(&self) -> Vec<&PartInfo> {
        self.selected_disk()
            .map(|d| d.partitions.iter().filter(|p| !p.is_esp && p.size_bytes >= MIN_ROOT_PART_BYTES && p.mountpoint.is_none() && p.parttype != crate::probe::BIOS_GRUB_PARTTYPE).collect())
            .unwrap_or_default()
    }

    /// Scroll the visible disk strip by `delta` cards when 4 or more disks are present.
    pub fn scroll_disks(&mut self, delta: isize) {
        let max = self.probe.disks.len().saturating_sub(3);
        self.disk_scroll = (self.disk_scroll as isize + delta).clamp(0, max as isize) as usize;
    }

    fn scroll_disk_to_selection(&mut self) {
        let max = self.probe.disks.len().saturating_sub(3);
        self.disk_scroll = self.disk_scroll.min(max);
        if let Some(sel) = self.disk.as_deref() {
            if let Some(i) = self.probe.disks.iter().position(|d| d.path == sel) {
                if i < self.disk_scroll {
                    self.disk_scroll = i;
                } else if i >= self.disk_scroll + 3 {
                    self.disk_scroll = i.saturating_sub(2).min(max);
                }
            }
        }
    }

    fn scroll_replace_to_selection(&mut self) {
        let (max, sel_idx) = {
            let cands = self.replace_candidates();
            let max = cands.len().saturating_sub(4);
            let idx = self
                .replace_part
                .as_deref()
                .and_then(|sel| cands.iter().position(|p| p.path == sel));
            (max, idx)
        };
        self.replace_scroll = self.replace_scroll.min(max);
        if let Some(i) = sel_idx {
            if i < self.replace_scroll {
                self.replace_scroll = i;
            } else if i >= self.replace_scroll + 4 {
                self.replace_scroll = i.saturating_sub(3).min(max);
            }
        }
    }

    /// ESPs that may be reused: unmounted, at least `MIN_ESP_BYTES`, on a usable disk (never the live USB's).
    pub fn esp_choices(&self) -> Vec<&PartInfo> {
        self.manual_parts()
            .into_iter()
            .filter(|p| p.is_esp && p.size_bytes >= plan::MIN_ESP_BYTES)
            .collect()
    }

    /// The ESP to reuse for a system on `root` (a partition path): an ESP on the same disk as
    /// `root` first, then one on the selected disk, then the first ESP on any usable disk.
    pub fn esp_for(&self, root: Option<&str>) -> Option<String> {
        let esps = self.esp_choices();
        let on = |disk: &DiskInfo| {
            esps.iter().find(|p| p.size_bytes >= plan::MIN_ESP_BYTES && disk.partitions.iter().any(|q| q.path == p.path)).map(|p| p.path.clone())
        };
        root.and_then(|r| self.probe.partition(r))
            .and_then(|(d, _)| on(d))
            .or_else(|| self.selected_disk().and_then(on))
            .or_else(|| esps.first().map(|p| p.path.clone()))
    }

    /// The ESP to reuse with the chosen replace partition.
    pub fn auto_esp(&self) -> Option<String> {
        self.esp_for(self.replace_part.as_deref())
    }

    /// Pick the partition to replace; the ESP follows it to its disk.
    pub fn select_replace(&mut self, path: String) {
        self.replace_part = Some(path);
        self.efi_part = self.auto_esp();
        self.confirm_erase = false;
        self.scroll_replace_to_selection();
    }

    /// Set the manual EFI partition. Whenever the path changes (including to `None`), reset
    /// `manual_format_efi` so a prior unformatted ESP's format toggle never sticks onto an existing
    /// shared ESP.
    pub fn set_manual_efi(&mut self, path: Option<String>) {
        if self.manual_efi != path {
            self.manual_efi = path;
            self.manual_format_efi = self
                .manual_efi
                .as_deref()
                .and_then(|e| self.probe.partition(e))
                .is_some_and(|(_, p)| p.fstype.is_empty());
            self.confirm_erase = false;
        }
    }

    /// Set the manual `/home` partition. Whenever the path changes (including to `None`), reset
    /// `manual_format_home = false` so a prior format choice never sticks onto another partition.
    pub fn set_manual_home(&mut self, path: Option<String>) {
        if self.manual_home != path {
            self.manual_home = path;
            self.manual_format_home = false;
            self.confirm_erase = false;
        }
    }

    /// Pick the manual system partition; the EFI pick follows it when its disk has an ESP.
    pub fn set_manual_root(&mut self, path: String) {
        if let Some((d, _)) = self.probe.partition(&path) {
            let same_disk = self.esp_choices().into_iter().find(|e| d.partitions.iter().any(|q| q.path == e.path)).map(|e| e.path.clone());
            if same_disk.is_some() {
                self.set_manual_efi(same_disk);
            }
        }
        if self.manual_home.as_deref() == Some(path.as_str()) {
            self.set_manual_home(None);
        }
        self.manual_root = Some(path);
        self.confirm_erase = false;
    }

    /// Partitions on usable disks, for the manual pickers.
    pub fn manual_parts(&self) -> Vec<&PartInfo> {
        self.probe
            .disks
            .iter()
            .filter(|d| {
                !d.is_live_media
                    && !d.is_active_root
                    && self.probe.live_disk.as_deref() != Some(d.path.as_str())
                    && self.probe.active_root_disk.as_deref() != Some(d.path.as_str())
            })
            .flat_map(|d| &d.partitions)
            .filter(|p| p.mountpoint.is_none() && p.parttype != crate::probe::BIOS_GRUB_PARTTYPE)
            .collect()
    }

    pub fn select_disk(&mut self, path: &str) {
        let Some(d) = self.probe.disk(path) else { return };
        if self.disk_locked(d).is_some() {
            return;
        }
        self.disk = Some(path.into());
        self.confirm_erase = false;
        self.scroll_disk_to_selection();
        // shrink defaults (largest eligible partition on this disk, Balanced split)
        let shrinks = self.shrink_candidates();
        self.shrink_part = shrinks.iter().max_by_key(|p| p.size_bytes).map(|p| p.path.clone());
        self.shrink_efi = self.esp_for(self.shrink_part.as_deref());
        if let Some(b) = self.selected_shrink_bounds() {
            self.shrink_vemakuia_bytes = b.preset_vemakuia(crate::shrink::ShrinkPreset::Balanced);
        }
        // Never silently escalate Shrink / Replace / Manual into DiskMode::Erase:
        // keep the user's chosen mode and let blocker() show a clear message when a disk
        // has no eligible candidates for the current mode.
        let replace_cands = self.replace_candidates();
        self.replace_part = if replace_cands.is_empty() { None } else { safe_default(&replace_cands) };
        self.replace_scroll = 0;
        self.scroll_replace_to_selection();
        self.efi_part = self.auto_esp();
        let parts: Vec<&PartInfo> = self.selected_disk().map(|d| d.partitions.iter().collect()).unwrap_or_default();
        let roots: Vec<&PartInfo> = parts.into_iter().filter(|p| !p.is_esp && p.size_bytes >= MIN_ROOT_PART_BYTES && p.mountpoint.is_none()).collect();
        self.manual_root = safe_default(&roots);
        let manual_efi = self.esp_for(self.manual_root.as_deref());
        self.set_manual_efi(manual_efi);
        self.set_manual_home(None);
    }

    fn selected_target_os_hints(&self) -> Vec<(String, Option<String>)> {
        let mut paths: Vec<&str> = Vec::new();
        for p in [
            self.shrink_part.as_deref(),
            self.replace_part.as_deref(),
            self.manual_root.as_deref(),
            self.manual_home.as_deref(),
            self.efi_part.as_deref(),
            self.shrink_efi.as_deref(),
            self.manual_efi.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if !paths.contains(&p) {
                paths.push(p);
            }
        }
        if self.mode == DiskMode::Erase {
            if let Some(d) = self.selected_disk() {
                for q in &d.partitions {
                    if !paths.contains(&q.path.as_str()) {
                        paths.push(&q.path);
                    }
                }
            }
        }
        paths
            .into_iter()
            .map(|p| (p.to_string(), self.probe.partition(p).and_then(|(_, q)| q.os_hint.clone())))
            .collect()
    }

    /// Apply background slow enrichment (`os-prober` hints + unmounted `used_bytes`) in-place
    /// without resetting the user's disk or mode. Clears `confirm_erase` if any selected target
    /// partition's `os_hint` changed.
    pub fn apply_probe_enrichment(&mut self, enrichment: &crate::probe::ProbeEnrichment) {
        let hints_before = self.selected_target_os_hints();
        crate::probe::apply_enrichment(&mut self.probe, enrichment);
        let hints_after = self.selected_target_os_hints();
        if hints_before != hints_after {
            self.confirm_erase = false;
        }
        if self.shrink_part.is_none() {
            let shrinks: Vec<&PartInfo> = self.shrink_candidates();
            self.shrink_part = shrinks.iter().max_by_key(|p| p.size_bytes).map(|p| p.path.clone());
            if self.shrink_part.is_some() {
                let esps: Vec<String> = self.esp_choices().iter().map(|p| p.path.clone()).collect();
                self.shrink_efi = self
                    .shrink_efi
                    .clone()
                    .filter(|e| esps.contains(e))
                    .or_else(|| self.esp_for(self.shrink_part.as_deref()));
                if let Some(b) = self.selected_shrink_bounds() {
                    self.shrink_vemakuia_bytes = b.preset_vemakuia(crate::shrink::ShrinkPreset::Balanced);
                }
            }
        }
    }

    /// Take a fresh probe (after the partition editor changed the disks). Picks that still exist
    /// and still fit stay; picks whose partition is gone (or changed kind) fall back to the safe
    /// defaults, so new partitions, including new EFI ones, show up at once.
    ///
    /// Carries forward cached `(used_bytes, os_hint)` from the prior probe for unchanged
    /// partitions while slow enrichment runs, and NEVER silently escalates into `DiskMode::Erase`.
    pub fn refresh_probe(&mut self, mut probe: SystemProbe) {
        for d in &mut probe.disks {
            for p in &mut d.partitions {
                if let Some((_, old)) = self.probe.partition(&p.path) {
                    if old.uuid == p.uuid && old.size_bytes == p.size_bytes && old.fstype == p.fstype {
                        if p.used_bytes.is_none() {
                            p.used_bytes = old.used_bytes;
                        }
                        if old.os_hint.is_some() {
                            p.os_hint = old.os_hint.clone();
                        }
                    }
                }
            }
        }
        self.probe = probe;
        self.probe_enriching = true;
        self.confirm_erase = false;
        self.dropdown = None;
        self.dd_scroll = 0;
        let keep_disk = self.disk.clone().filter(|d| self.probe.disk(d).is_some_and(|d| self.disk_locked(d).is_none()));
        let Some(disk) = keep_disk else {
            // the disk is gone or locked now: start over on the first usable one (never auto-escalate mode)
            self.disk = None;
            match self.selectable_disks().first().map(|d| d.path.clone()) {
                Some(d) => self.select_disk(&d),
                None => {
                    self.shrink_part = None;
                    self.shrink_efi = None;
                    self.replace_part = None;
                    self.efi_part = None;
                    self.manual_root = None;
                    self.set_manual_efi(None);
                    self.set_manual_home(None);
                    self.disk_scroll = 0;
                    self.replace_scroll = 0;
                }
            }
            return;
        };
        self.disk = Some(disk);
        self.scroll_disk_to_selection();
        let esps: Vec<String> = self.esp_choices().iter().map(|p| p.path.clone()).collect();
        // shrink
        let shrinks: Vec<&PartInfo> = self.shrink_candidates();
        let shrink = self
            .shrink_part
            .clone()
            .filter(|s| shrinks.iter().any(|c| c.path == *s))
            .or_else(|| shrinks.iter().max_by_key(|p| p.size_bytes).map(|p| p.path.clone()));
        self.shrink_part = shrink;
        self.shrink_efi = self.shrink_efi.clone().filter(|e| esps.contains(e)).or_else(|| self.esp_for(self.shrink_part.as_deref()));
        if let Some(b) = self.selected_shrink_bounds() {
            self.shrink_vemakuia_bytes = b.clamp_vemakuia(self.shrink_vemakuia_bytes);
        }
        // replace
        let cands: Vec<&PartInfo> = self.replace_candidates();
        let replace = self.replace_part.clone().filter(|r| cands.iter().any(|c| c.path == *r)).or_else(|| safe_default(&cands));
        self.replace_part = replace;
        self.scroll_replace_to_selection();
        let efi = self.efi_part.clone().filter(|e| esps.contains(e)).or_else(|| self.auto_esp());
        self.efi_part = efi;
        // manual
        let manual: Vec<&PartInfo> = self.manual_parts();
        let root_ok = |p: &str| manual.iter().any(|q| q.path == p && !q.is_esp);
        let root = match self.manual_root.clone().filter(|r| root_ok(r)) {
            Some(r) => Some(r),
            None => {
                let roots: Vec<&PartInfo> = self
                    .selected_disk()
                    .map(|d| d.partitions.iter().filter(|p| !p.is_esp && p.size_bytes >= MIN_ROOT_PART_BYTES && p.mountpoint.is_none()).collect())
                    .unwrap_or_default();
                safe_default(&roots)
            }
        };
        let home = self.manual_home.clone().filter(|h| root_ok(h) && Some(h) != root.as_ref());
        self.manual_root = root;
        self.set_manual_home(home);
        let efi = self.manual_efi.clone().filter(|e| esps.contains(e)).or_else(|| self.esp_for(self.manual_root.as_deref()));
        self.set_manual_efi(efi);
        // an EFI partition without a file system has to be formatted
        if self.manual_efi.as_deref().and_then(|e| self.probe.partition(e)).is_some_and(|(_, q)| q.fstype.is_empty()) {
            self.manual_format_efi = true;
        }
    }

    pub fn set_mode(&mut self, m: DiskMode) {
        if m == DiskMode::Shrink && self.shrink_candidates().is_empty() {
            return;
        }
        if m == DiskMode::Replace && self.replace_candidates().is_empty() {
            return;
        }
        if m == DiskMode::Manual && self.manual_parts().is_empty() {
            return;
        }
        self.mode = m;
        if m != DiskMode::Erase {
            self.encrypt_luks2 = false;
            if matches!(self.focus, Some(Field::LuksPassphrase | Field::LuksConfirm)) {
                self.focus = None;
            }
        }
        self.confirm_erase = false;
    }

    pub fn toggle_manual_format(&mut self, s: ManualSlot) {
        match s {
            // Root (/) must always be formatted when installing.
            ManualSlot::Root => self.manual_format_root = true,
            ManualSlot::Efi => self.manual_format_efi = !self.manual_format_efi,
            ManualSlot::Home => self.manual_format_home = !self.manual_format_home,
        }
        self.confirm_erase = false;
    }

    pub fn target_mode(&self) -> Option<TargetMode> {
        let disk = self.disk.clone()?;
        Some(match self.mode {
            DiskMode::Erase => TargetMode::EraseDisk { disk },
            DiskMode::Shrink => {
                let sp = self.selected_shrink_plan()?;
                TargetMode::ShrinkAndInstallAlong {
                    source_part: sp.source_part,
                    efi_part: self.shrink_efi.clone().filter(|_| self.probe.uefi),
                    new_existing_bytes: sp.new_existing_bytes,
                    vemakuia_alloc_bytes: sp.vemakuia_alloc_bytes,
                }
            }
            DiskMode::Replace => TargetMode::ReplacePartition { root_part: self.replace_part.clone()?, efi_part: self.efi_part.clone().filter(|_| self.probe.uefi) },
            DiskMode::Manual => TargetMode::Manual {
                root_part: self.manual_root.clone()?,
                format_root: self.manual_format_root,
                efi_part: self.manual_efi.clone().filter(|_| self.probe.uefi),
                format_efi: self.manual_format_efi,
                home_part: self.manual_home.clone(),
                format_home: self.manual_format_home,
            },
        })
    }

    /// Paths that will be erased (highlighted on the bar and in the review).
    pub fn erased_paths(&self) -> Vec<String> {
        match self.target_mode() {
            Some(TargetMode::EraseDisk { disk }) => vec![disk],
            Some(TargetMode::ShrinkAndInstallAlong { .. }) => Vec::new(),
            Some(TargetMode::ReplacePartition { root_part, .. }) => vec![root_part],
            Some(TargetMode::Manual { root_part, format_root, efi_part, format_efi, home_part, format_home }) => {
                let mut v = Vec::new();
                if format_root {
                    v.push(root_part);
                }
                if let (Some(e), true) = (efi_part, format_efi) {
                    v.push(e);
                }
                if let (Some(h), true) = (home_part, format_home) {
                    v.push(h);
                }
                v
            }
            None => Vec::new(),
        }
    }

    // ------------------------------------------------------------------ page 4

    pub fn field(&self, f: Field) -> &TextField {
        match f {
            Field::LangFilter => &self.lang_filter,
            Field::TzFilter => &self.tz_filter,
            Field::TestTyping => &self.test_typing,
            Field::LuksPassphrase => &self.luks_passphrase,
            Field::LuksConfirm => &self.luks_confirm,
            Field::FullName => &self.full_name,
            Field::Username => &self.username,
            Field::Hostname => &self.hostname,
            Field::Password => &self.password,
            Field::Confirm => &self.confirm,
        }
    }

    pub fn field_mut(&mut self, f: Field) -> &mut TextField {
        match f {
            Field::LangFilter => &mut self.lang_filter,
            Field::TzFilter => &mut self.tz_filter,
            Field::TestTyping => &mut self.test_typing,
            Field::LuksPassphrase => &mut self.luks_passphrase,
            Field::LuksConfirm => &mut self.luks_confirm,
            Field::FullName => &mut self.full_name,
            Field::Username => &mut self.username,
            Field::Hostname => &mut self.hostname,
            Field::Password => &mut self.password,
            Field::Confirm => &mut self.confirm,
        }
    }

    /// Copy the active selection from `f`. Returns `None` for secret password/LUKS fields so
    /// plaintext secrets are never copied to the clipboard.
    pub fn copy_field_selection(&self, f: Field) -> Option<String> {
        if f.is_secret() {
            return None;
        }
        self.field(f).selected_text().map(str::to_string)
    }

    /// Cut the active selection from `f`. Returns `None` (without modifying the field) for secret
    /// password/LUKS fields so plaintext secrets are never copied to the clipboard.
    pub fn cut_field_selection(&mut self, f: Field) -> Option<String> {
        if f.is_secret() {
            return None;
        }
        let text = self.field(f).selected_text()?.to_string();
        self.edit(f, |t| {
            t.delete_selection();
        });
        Some(text)
    }

    /// Apply an edit to a field, with the side effects (auto-filled names, list filter).
    pub fn edit(&mut self, f: Field, op: impl FnOnce(&mut TextField)) {
        let before = self.field(f).text.clone();
        op(self.field_mut(f));
        if self.field(f).text == before {
            return;
        }
        match f {
            Field::FullName => self.autofill(),
            Field::Username => {
                self.username_edited = !self.username.is_empty();
                if !self.hostname_edited {
                    let h = system::suggest_hostname(&self.username.text);
                    self.hostname.set(&h);
                }
            }
            Field::Hostname => self.hostname_edited = !self.hostname.is_empty(),
            Field::LangFilter => self.lang_scroll = 0,
            Field::TzFilter => self.tz_scroll = 0,
            _ => {}
        }
    }

    fn autofill(&mut self) {
        if !self.username_edited {
            let u = system::suggest_username(&self.full_name.text);
            self.username.set(&u);
        }
        if !self.hostname_edited {
            let h = system::suggest_hostname(&self.username.text);
            self.hostname.set(&h);
        }
    }

    /// `Ok` = valid; `Err("")` = empty (no message yet); `Err(msg)`.
    pub fn username_status(&self) -> Result<(), String> {
        let u = &self.username.text;
        if u.is_empty() {
            return Err(String::new());
        }
        if !plan::username_valid(u) {
            return Err("Lowercase a–z, 0–9, '-' or '_' (no capitals, max 32)".into());
        }
        if plan::RESERVED_USERNAMES.contains(&u.as_str()) || u.starts_with("systemd-") {
            return Err("This name is reserved by the system".into());
        }
        Ok(())
    }

    pub fn hostname_status(&self) -> Result<(), String> {
        let h = &self.hostname.text;
        if h.is_empty() {
            return Err(String::new());
        }
        if !plan::hostname_valid(h) {
            return Err("Letters, digits and '-' only (not first or last)".into());
        }
        Ok(())
    }

    pub fn full_name_status(&self) -> Result<(), String> {
        if self.full_name.text.contains([':', ',']) {
            return Err("':' and ',' are not allowed".into());
        }
        Ok(())
    }

    pub fn password_status(&self) -> Result<(), String> {
        if self.password.is_empty() {
            Err(String::new())
        } else {
            Ok(())
        }
    }

    pub fn confirm_status(&self) -> Result<(), String> {
        if self.confirm.is_empty() {
            Err(String::new())
        } else if self.confirm.text != self.password.text {
            Err("The passwords do not match".into())
        } else {
            Ok(())
        }
    }

    pub fn account(&self) -> AccountConfig {
        AccountConfig {
            full_name: self.full_name.text.trim().to_string(),
            username: self.username.text.clone(),
            password: self.password.text.clone(),
            hostname: self.hostname.text.clone(),
            autologin: self.autologin,
        }
    }

    // ------------------------------------------------------------------ plan

    pub fn oobe(&self) -> OobeConfig {
        OobeConfig {
            scale: Some(self.scale),
            theme: if self.light { "light" } else { "dark" }.into(),
            ui_style: if self.modern { "modern" } else { "classic" }.into(),
            apply_live_display: self.apply_live_display && !self.monitors.is_empty(),
            monitors: self.monitors.clone(),
        }
    }

    pub fn build_plan(&self) -> Option<InstallPlan> {
        Some(InstallPlan {
            mode: self.target_mode()?,
            account: self.account(),
            region: self.region(),
            locale_code: self.locale_code.clone(),
            install_lang_extras: self.install_lang_extras
                && crate::system::language_extra_pack(&self.locale_code).is_some(),
            uefi: self.probe.uefi,
            squashfs_path: self.probe.squashfs_path.clone().unwrap_or_default(),
            root_fs: self.root_fs,
            continue_on_shared_esp: true,
            oobe: self.oobe(),
            encrypt_luks2: self.encrypt_luks2 && self.mode == DiskMode::Erase,
            luks_passphrase: if self.encrypt_luks2 && self.mode == DiskMode::Erase { self.luks_passphrase.text.clone() } else { String::new() },
            reboot: false,
        })
    }

    /// The validator's verdict on the current plan.
    pub fn review(&self) -> Result<Vec<PlanSummaryStep>, Vec<String>> {
        match self.build_plan() {
            Some(p) => validate_plan(&p, &self.probe),
            None => Err(vec!["No disk or partition is chosen".into()]),
        }
    }

    /// Why "Next" is off on a page (`None`: it is on).
    pub fn blocker(&self, step: usize) -> Option<String> {
        match step {
            STEP_REGION => {
                if !system::timezone_allowed(&self.timezone) && !system::TIMEZONES.contains(&self.timezone.as_str()) {
                    return Some("Choose a time zone".into());
                }
                None
            }
            STEP_DISK => {
                if self.disk.is_none() {
                    return Some("No disk can take VemakuiaOS".into());
                }
                match self.mode {
                    DiskMode::Erase => {}
                    DiskMode::Shrink => {
                        if self.shrink_candidates().is_empty() {
                            return Some("No resizable partition on this disk".into());
                        }
                        if self.selected_shrink_plan().is_none() {
                            return Some("Choose a valid partition split".into());
                        }
                        if self.probe.uefi && self.shrink_efi.is_none() {
                            return Some("No EFI partition to start from".into());
                        }
                    }
                    DiskMode::Replace if self.replace_candidates().is_empty() => {
                        return Some("No eligible partition on this disk".into());
                    }
                    DiskMode::Replace if self.replace_part.is_none() => return Some("Choose a partition".into()),
                    DiskMode::Replace if self.probe.uefi && self.efi_part.is_none() => return Some("No EFI partition to start from".into()),
                    DiskMode::Manual if self.manual_parts().is_empty() => {
                        return Some("No usable partitions on this disk".into());
                    }
                    DiskMode::Manual if self.manual_root.is_none() => return Some("Choose the system partition".into()),
                    DiskMode::Manual if self.probe.uefi && self.manual_efi.is_none() => return Some("Choose an EFI partition".into()),
                    _ => {}
                }
                if self.encrypt_luks2 {
                    if self.mode != DiskMode::Erase {
                        return Some("LUKS2 requires Erase disk mode".into());
                    }
                    if self.luks_passphrase.is_empty() {
                        return Some("Enter an encryption passphrase".into());
                    }
                    if let Err(msg) = plan::validate_luks_passphrase(&self.luks_passphrase.text) {
                        return Some(msg);
                    }
                    if self.luks_confirm.text != self.luks_passphrase.text {
                        return Some("Encryption passphrases do not match".into());
                    }
                }
                None
            }
            STEP_ACCOUNT => {
                if self.full_name_status().is_err() {
                    return Some("Check the full name".into());
                }
                if self.username_status().is_err() {
                    return Some("Choose a user name".into());
                }
                if self.hostname_status().is_err() {
                    return Some("Choose a computer name".into());
                }
                if self.password_status().is_err() {
                    return Some("Choose a password".into());
                }
                if self.confirm_status().is_err() {
                    return Some("Confirm the password".into());
                }
                None
            }
            STEP_REVIEW => match self.review() {
                Err(_) => Some("Fix the problems above first".into()),
                Ok(_) if !self.confirm_erase => Some("Tick the confirmation first".into()),
                Ok(_) => None,
            },
            _ => None,
        }
    }

    pub fn can_go(&self, step: usize) -> bool {
        step <= self.reached && self.install.phase != Phase::Running && !(step < STEP_INSTALL && self.install.phase == Phase::Done)
    }

    pub fn go(&mut self, step: usize) {
        if !self.can_go(step) {
            return;
        }
        if matches!(self.install.phase, Phase::Failed { .. }) && step < STEP_INSTALL {
            self.install = InstallView::default();
            self.confirm_erase = false;
            self.reached = STEP_REVIEW;
        }
        self.step = step;
        self.dropdown = None;
        self.disk_status = None;
        self.confirm_cancel = false;
        self.confirm_restart = false;
        self.focus = match step {
            STEP_ACCOUNT => Some(if self.full_name.is_empty() { Field::FullName } else { Field::Password }),
            _ => None,
        };
        if step == STEP_REVIEW {
            self.review_scroll = 0;
        }
        if step == STEP_REGION {
            self.scroll_tz_to_selection();
        }
    }

    /// "Next": moves on when the page allows it.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> bool {
        if self.step >= STEP_REVIEW || self.blocker(self.step).is_some() {
            return false;
        }
        self.reached = self.reached.max(self.step + 1);
        self.go(self.step + 1);
        true
    }

    pub fn back(&mut self) {
        if self.step > 0 && self.step < STEP_INSTALL {
            self.go(self.step - 1);
        }
    }

    // ------------------------------------------------------------------ install

    pub fn start_install(&mut self) -> Option<InstallPlan> {
        if self.step != STEP_REVIEW || self.blocker(STEP_REVIEW).is_some() {
            return None;
        }
        let plan = self.build_plan()?;
        self.install = InstallView { phase: Phase::Running, ..InstallView::default() };
        self.reached = STEP_INSTALL;
        self.step = STEP_INSTALL;
        self.focus = None;
        self.dropdown = None;
        Some(plan)
    }

    pub fn apply_event(&mut self, ev: &ProgressEvent) {
        let v = &mut self.install;
        v.percent = v.percent.max(ev.percent.clamp(0.0, 100.0));
        v.stage_idx = ev.step_idx.min(STAGES.len() - 1);
        v.stage = ev.stage.clone();
        if !ev.detail.is_empty() {
            v.detail = ev.detail.clone();
            let line = format!("[{}] {}", ev.stage, ev.detail);
            // copy progress repeats: keep one line for it
            if ev.speed_mbs.is_some() && v.log.last().is_some_and(|l| l.starts_with("[Copying system files] Copying system files")) {
                v.log.pop();
            }
            v.log.push(line);
            if v.log.len() > 2000 {
                v.log.drain(..500);
            }
        }
        v.speed_mbs = ev.speed_mbs;
        v.eta_secs = ev.eta_secs;
        if ev.done {
            match &ev.error {
                Some(e) => v.phase = Phase::Failed { stage: ev.stage.clone(), error: e.clone() },
                None => {
                    v.phase = Phase::Done;
                    v.percent = 100.0;
                }
            }
        }
    }

    /// The worker ended without its last event.
    pub fn worker_lost(&mut self) {
        if self.install.phase == Phase::Running {
            self.install.phase = Phase::Failed { stage: self.install.stage.clone(), error: "The installer stopped unexpectedly (no result was reported)".into() };
        }
    }

    pub fn back_to_review(&mut self) {
        if matches!(self.install.phase, Phase::Failed { .. }) {
            self.install = InstallView::default();
            self.confirm_erase = false;
            self.reached = STEP_REVIEW;
            self.step = STEP_REVIEW;
            self.review_scroll = 0;
        }
    }
}

/// How a language is shown: (main, detail). Scripts that need shaping or right-to-left layout
/// (which the shared text engine does not do) are shown by their English name.
pub fn lang_display(l: &system::LocaleChoice) -> (String, String) {
    let complex = matches!(l.code.split('_').next(), Some("ar" | "he" | "hi"));
    if complex {
        (l.english.to_string(), String::new())
    } else if l.native == l.english {
        (l.native.to_string(), String::new())
    } else {
        (l.native.to_string(), l.english.to_string())
    }
}

/// The partition to preselect: ONLY genuinely unformatted partitions (`fstype.is_empty()`).
/// Never auto-select any populated filesystem (ext4/btrfs/xfs/ntfs) for formatting — require a
/// deliberate user click.
pub fn safe_default(parts: &[&PartInfo]) -> Option<String> {
    parts
        .iter()
        .filter(|p| p.fstype.is_empty())
        .max_by_key(|p| p.size_bytes)
        .map(|p| p.path.clone())
}

/// Short name of a switch choice.
pub fn switch_short(v: &str) -> &'static str {
    match v {
        plan::KB_SWITCH_CTRL_SHIFT => "Ctrl+Shift",
        plan::KB_SWITCH_ALT_SHIFT => "Alt+Shift",
        "grp:win_space_toggle" => "Win+Space",
        "grp:caps_toggle" => "Caps Lock",
        "" => "no switch key",
        _ => "custom switch",
    }
}

/// `English (US) + Ukrainian · Ctrl+Shift`.
pub fn keyboard_summary(r: &RegionConfig) -> String {
    match &r.kb_extra {
        Some(x) => format!("{} + {} · {}", kb_name(&r.kb_layout), kb_name(x), switch_short(&r.kb_switch)),
        None => kb_name(&r.kb_layout),
    }
}

/// The scale pill closest to `s`.
pub fn nearest_pill(s: f64) -> f64 {
    SCALE_PILLS.iter().copied().min_by(|a, b| (a - s).abs().total_cmp(&(b - s).abs())).unwrap_or(1.0)
}
