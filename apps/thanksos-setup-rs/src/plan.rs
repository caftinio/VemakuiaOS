//! The immutable install plan and its strict safety validator.
//!
//! A plan is what the wizard (or `--unattended plan.json`) decided; [`validate_plan`] checks it
//! against the [`SystemProbe`] and returns either the human-readable summary steps or every
//! reason it refuses. The runner refuses any plan that does not validate.

use crate::probe::{DiskInfo, PartInfo, SystemProbe, BIOS_GRUB_PARTTYPE};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const GIB: u64 = 1024 * 1024 * 1024;
/// "Erase disk" needs at least this much.
pub const MIN_DISK_BYTES: u64 = 16 * GIB;
/// A root partition needs at least this much.
pub const MIN_ROOT_PART_BYTES: u64 = 15 * GIB;
/// Size of the EFI System Partition "Erase disk" makes.
pub const ESP_SIZE_MIB: u64 = 512;
/// Size of the unencrypted `/boot` partition created when LUKS2 is enabled (required for UEFI Secure Boot).
pub const BOOT_SIZE_MIB: u64 = 1024;
/// Smallest EFI System Partition accepted for reuse (the shipped installer's minimum).
pub const MIN_ESP_BYTES: u64 = 96 * 1024 * 1024;
/// Maximum addressable disk size for a 512-byte-sector MBR partition table (2 TiB).
pub const MBR_MAX_BYTES: u64 = 2 * 1024 * GIB;
/// Minimum passphrase length required for LUKS2 disk encryption.
pub const MIN_LUKS_PASSPHRASE_LEN: usize = 8;

/// True when a BIOS whole-disk install must use GPT + a 1 MiB BIOS boot partition because the
/// target disk exceeds MBR's 2 TiB limit.
pub const fn bios_erase_uses_gpt(uefi: bool, disk_size_bytes: u64) -> bool {
    !uefi && disk_size_bytes > MBR_MAX_BYTES
}

/// Strength rating of a LUKS2 encryption passphrase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassphraseStrength {
    Weak,
    Fair,
    Strong,
    VeryStrong,
}

impl PassphraseStrength {
    pub fn label(self) -> &'static str {
        match self {
            Self::Weak => "Weak",
            Self::Fair => "Fair",
            Self::Strong => "Strong",
            Self::VeryStrong => "Very Strong",
        }
    }

    pub fn level(self) -> u8 {
        match self {
            Self::Weak => 1,
            Self::Fair => 2,
            Self::Strong => 3,
            Self::VeryStrong => 4,
        }
    }
}

/// Score a LUKS2 passphrase into Weak / Fair / Strong / Very Strong.
pub fn passphrase_strength(pass: &str) -> PassphraseStrength {
    let len = pass.chars().count();
    if len < MIN_LUKS_PASSPHRASE_LEN {
        return PassphraseStrength::Weak;
    }
    let has_lower = pass.chars().any(|c| c.is_lowercase());
    let has_upper = pass.chars().any(|c| c.is_uppercase());
    let has_digit = pass.chars().any(|c| c.is_ascii_digit());
    let has_sym = pass.chars().any(|c| !c.is_alphanumeric());
    let classes = usize::from(has_lower) + usize::from(has_upper) + usize::from(has_digit) + usize::from(has_sym);
    if (len >= 16 && classes >= 3) || (len >= 20 && classes >= 2) {
        PassphraseStrength::VeryStrong
    } else if (len >= 12 && classes >= 3) || (len >= 14 && classes >= 2) {
        PassphraseStrength::Strong
    } else if (len >= 8 && classes >= 2) || len >= 10 {
        PassphraseStrength::Fair
    } else {
        PassphraseStrength::Weak
    }
}

/// Validate a LUKS2 encryption passphrase (`>= 8` characters, printable ASCII `0x20..=0x7E` only so
/// non-US keyboard layouts can never lock out the early-boot initramfs prompt).
pub fn validate_luks_passphrase(pass: &str) -> Result<(), String> {
    if pass.chars().count() < MIN_LUKS_PASSPHRASE_LEN {
        return Err(format!("Encryption passphrase must be at least {MIN_LUKS_PASSPHRASE_LEN} characters"));
    }
    if pass.contains(['\n', '\r', '\0']) {
        return Err("Encryption passphrase may not contain line breaks".into());
    }
    if !pass.bytes().all(|b| (b' '..=b'~').contains(&b)) {
        return Err(
            "Encryption passphrase must use printable ASCII characters only (0x20-0x7E) for boot prompt compatibility"
                .into(),
        );
    }
    Ok(())
}

/// Names a new account may not take (system users and pre-existing system groups that would
/// collide with `useradd --user-group`).
pub const RESERVED_USERNAMES: &[&str] = &[
    "root", "live", "thanksos", "empower", "daemon", "bin", "sys", "sync", "games", "man", "lp", "mail", "news",
    "uucp", "proxy", "www-data", "backup", "list", "irc", "gnats", "nobody", "nogroup", "messagebus", "lightdm",
    "thanksos-dm", "_thanksos-dm", "sudo", "admin", "adm", "polkitd", "syslog", "avahi", "colord", "pulse", "rtkit",
    "sshd", "ssh", "dnsmasq", "geoclue", "kernoops", "saned", "cups-pk-helper", "usbmux", "whoopsie",
    "speech-dispatcher", "fwupd-refresh", "tss", "autologin", "cdrom", "dip", "lpadmin", "plugdev",
    "sambashare", "systemd-journal", "audio", "video", "wheel", "netdev", "docker", "disk", "dialout", "fax",
    "voice", "floppy", "tape", "operator", "src", "shadow", "utmp", "sasl", "staff", "users", "tty", "kmem",
    "input", "kvm", "render", "sgx", "bluetooth", "scanner", "crontab", "ssl-cert", "fuse", "libvirt",
    "vboxusers", "pipewire",
];

/// Where the system goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TargetMode {
    /// Whole disk: UEFI = GPT with a 512 MiB FAT32 ESP + the root partition; BIOS = MBR with
    /// one bootable root partition (what the shipped installer makes; also boots old firmware).
    EraseDisk { disk: String },
    /// Shrink an existing NTFS or ext4 partition and install ThanksOS in a new partition created
    /// from the freed space (dual-boot safe). UEFI requires `efi_part` (reused untouched).
    ShrinkAndInstallAlong {
        source_part: String,
        #[serde(default)]
        efi_part: Option<String>,
        new_existing_bytes: u64,
        thanksos_alloc_bytes: u64,
    },
    /// Format only `root_part`; mount the existing `efi_part` without formatting it (dual-boot
    /// safe). UEFI requires `efi_part`.
    ReplacePartition { root_part: String, efi_part: Option<String> },
    /// Full control (expert).
    Manual {
        root_part: String,
        format_root: bool,
        efi_part: Option<String>,
        format_efi: bool,
        home_part: Option<String>,
        format_home: bool,
    },
}

/// Alias for [`TargetMode`].
pub type InstallMode = TargetMode;

/// File system of the system partition. Btrfs (the default, as the shipped installer) gets the
/// subvolumes of `thanksos_btrfs::layout::LAYOUT_V2` (`@`, `@home`, `@var_log`, `@var_cache`, `@snapshots`),
/// shared with the snapshot engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RootFs {
    #[default]
    Btrfs,
    Ext4,
}

impl RootFs {
    pub fn as_str(self) -> &'static str {
        match self {
            RootFs::Btrfs => "btrfs",
            RootFs::Ext4 => "ext4",
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountConfig {
    pub full_name: String,
    pub username: String,
    pub password: String,
    pub hostname: String,
    pub autologin: bool,
}

impl std::fmt::Debug for AccountConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountConfig")
            .field("full_name", &self.full_name)
            .field("username", &self.username)
            .field("password", &"[REDACTED]")
            .field("hostname", &self.hostname)
            .field("autologin", &self.autologin)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionConfig {
    /// `en_US.UTF-8`
    pub locale: String,
    /// `Europe/Kyiv`
    pub timezone: String,
    /// Main xkb layout, optionally with a variant: `us`, `ua(winkeys)`.
    pub kb_layout: String,
    /// Second layout: `ua`.
    #[serde(default)]
    pub kb_extra: Option<String>,
    /// How the session switches layouts (one of [`KB_SWITCHES`]): `ctrl_shift_release` (default)
    /// and `alt_shift_release` are done by `thanksos-sessiond` on key release (no XKB `grp:` option,
    /// so Ctrl+Shift+T / Ctrl+Shift+Esc never flip the layout); `grp:...` is an XKB option; empty
    /// = no switch key.
    #[serde(default = "default_kb_switch")]
    pub kb_switch: String,
}

/// The session's release switch on Ctrl+Shift (the default).
pub const KB_SWITCH_CTRL_SHIFT: &str = "ctrl_shift_release";
/// The session's release switch on Alt+Shift.
pub const KB_SWITCH_ALT_SHIFT: &str = "alt_shift_release";
/// Layout switch choices: (value, label).
pub const KB_SWITCHES: &[(&str, &str)] = &[
    (KB_SWITCH_CTRL_SHIFT, "Ctrl + Shift (on release)"),
    (KB_SWITCH_ALT_SHIFT, "Alt + Shift (on release)"),
    ("grp:win_space_toggle", "Win + Space"),
    ("grp:caps_toggle", "Caps Lock"),
    ("", "None"),
];

pub fn default_kb_switch() -> String {
    KB_SWITCH_CTRL_SHIFT.into()
}

impl RegionConfig {
    /// The switch is done by the session on key release (never an XKB `grp:` option).
    pub fn release_switch(&self) -> bool {
        matches!(self.kb_switch.as_str(), KB_SWITCH_CTRL_SHIFT | KB_SWITCH_ALT_SHIFT)
    }
}

/// A monitor as the live session shows it (RandR), carried into the new user's
/// `~/.config/thanksos/settings/display-mode.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MonitorMode {
    /// RandR output name: `eDP-1`, `HDMI-A-0`.
    pub output: String,
    pub w: u32,
    pub h: u32,
    /// Refresh rate (Hz).
    pub rate: f64,
    #[serde(default)]
    pub x: i32,
    #[serde(default)]
    pub y: i32,
    #[serde(default)]
    pub primary: bool,
    /// Physical size (mm), 0 when unknown.
    #[serde(default)]
    pub mm_w: u32,
    #[serde(default)]
    pub mm_h: u32,
}

/// Look and display choices of the wizard's first page, written into the new user's home.
/// Every field is optional so older plans keep working: empty / `None` leaves the session's own
/// first-sign-in defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct OobeConfig {
    /// Shell scale (`1.0`, `1.25`, `1.5`, `2.0`): `~/.config/thanksos/shell/scale.json`.
    #[serde(default)]
    pub scale: Option<f64>,
    /// `dark` or `light` (empty: session default): `~/.config/thanksos/shell/theme.json`.
    #[serde(default)]
    pub theme: String,
    /// `classic` or `modern` (empty: session default).
    #[serde(default)]
    pub ui_style: String,
    /// Keep the live session's monitor modes (resolution, refresh rate) on the new system.
    #[serde(default)]
    pub apply_live_display: bool,
    /// The live monitors (filled by the wizard from RandR).
    #[serde(default)]
    pub monitors: Vec<MonitorMode>,
}

/// Scales the wizard offers.
pub const OOBE_SCALES: &[f64] = &[1.0, 1.25, 1.5, 1.75, 2.0];

fn yes() -> bool {
    true
}

/// Canonical BCP-47 UI language default (`"en"`).
pub fn default_locale_code() -> String {
    thanksos_common_rs::i18n::DEFAULT_LOCALE.into()
}

/// Derive canonical BCP-47 UI `locale_code` from a POSIX `region.locale` (e.g. `uk_UA.UTF-8` -> `"uk"`),
/// falling back to [`default_locale_code`] only when the region locale cannot be resolved.
pub fn derive_locale_code(region_locale: &str) -> String {
    if thanksos_common_rs::i18n::is_blocked_locale_tag(region_locale) {
        return default_locale_code();
    }
    thanksos_common_rs::i18n::try_resolve_locale(region_locale)
        .map(|m| m.code.to_string())
        .unwrap_or_else(default_locale_code)
}

#[derive(Clone, PartialEq, Serialize)]
pub struct InstallPlan {
    pub mode: TargetMode,
    pub account: AccountConfig,
    pub region: RegionConfig,
    /// Canonical BCP-47 UI language code (`"en"`, `"uk"`, `"de"`, ...), validated via
    /// `thanksos_common_rs::i18n::try_resolve_locale` (never `ru*`).
    pub locale_code: String,
    /// Download and install the optional CJK / complex-script IME & font pack for `locale_code`.
    pub install_lang_extras: bool,
    pub uefi: bool,
    pub squashfs_path: PathBuf,
    /// File system for the system partition (and a newly formatted home partition).
    pub root_fs: RootFs,
    /// When the chosen EFI partition already holds another system's `EFI/ubuntu` boot folder:
    /// continue (default; a copy of the folder is kept on the new system) or stop before
    /// anything is written to it.
    pub continue_on_shared_esp: bool,
    /// Display scale, theme and shell style for the new user (wizard page 1).
    pub oobe: OobeConfig,
    /// Encrypt the root system partition with LUKS2 (AES-256-XTS, Argon2id).
    pub encrypt_luks2: bool,
    /// LUKS2 passphrase (required when `encrypt_luks2` is true; never logged).
    pub luks_passphrase: String,
    /// Reboot after installation completes.
    pub reboot: bool,
}

#[derive(Deserialize)]
struct InstallPlanWire {
    mode: TargetMode,
    account: AccountConfig,
    region: RegionConfig,
    #[serde(default)]
    locale_code: Option<String>,
    #[serde(default)]
    install_lang_extras: bool,
    uefi: bool,
    squashfs_path: PathBuf,
    #[serde(default)]
    root_fs: RootFs,
    #[serde(default = "yes")]
    continue_on_shared_esp: bool,
    #[serde(default)]
    oobe: OobeConfig,
    #[serde(default)]
    encrypt_luks2: bool,
    #[serde(default)]
    luks_passphrase: String,
    #[serde(default)]
    reboot: bool,
}

impl<'de> Deserialize<'de> for InstallPlan {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let w = InstallPlanWire::deserialize(deserializer)?;
        let locale_code = match w.locale_code {
            Some(c) => c,
            None => derive_locale_code(&w.region.locale),
        };
        Ok(InstallPlan {
            mode: w.mode,
            account: w.account,
            region: w.region,
            locale_code,
            install_lang_extras: w.install_lang_extras,
            uefi: w.uefi,
            squashfs_path: w.squashfs_path,
            root_fs: w.root_fs,
            continue_on_shared_esp: w.continue_on_shared_esp,
            oobe: w.oobe,
            encrypt_luks2: w.encrypt_luks2,
            luks_passphrase: w.luks_passphrase,
            reboot: w.reboot,
        })
    }
}

impl std::fmt::Debug for InstallPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InstallPlan")
            .field("mode", &self.mode)
            .field("account", &self.account)
            .field("region", &self.region)
            .field("locale_code", &self.locale_code)
            .field("install_lang_extras", &self.install_lang_extras)
            .field("uefi", &self.uefi)
            .field("squashfs_path", &self.squashfs_path)
            .field("root_fs", &self.root_fs)
            .field("continue_on_shared_esp", &self.continue_on_shared_esp)
            .field("oobe", &self.oobe)
            .field("encrypt_luks2", &self.encrypt_luks2)
            .field("luks_passphrase", &"[REDACTED]")
            .field("reboot", &self.reboot)
            .finish()
    }
}

impl InstallPlan {
    /// A plan in the native schema (with `mode` / `account` / `region`).
    pub fn from_json(s: &str) -> Result<Self, String> {
        serde_json::from_str(s).map_err(|e| format!("plan JSON: {e}"))
    }

    /// A plan in either schema: the native one, or the flat `"version": 1` plan of the ISO's
    /// install test (README 6). A version 1 plan takes the firmware mode and the system image
    /// from this computer (`probe`).
    pub fn from_json_any(s: &str, probe: &SystemProbe) -> Result<Self, String> {
        let v: serde_json::Value = serde_json::from_str(s).map_err(|e| format!("plan JSON: {e}"))?;
        if v.get("version").is_some() && v.get("mode").is_none() {
            let flat: PlanV1 = serde_json::from_value(v).map_err(|e| format!("plan JSON (version 1): {e}"))?;
            flat.into_plan(probe)
        } else {
            Self::from_json(s)
        }
    }
}

/// `{"layout": "us", "variant": ""}` of a version 1 plan; `layout` may list several (`us,ua`).
#[derive(Debug, Clone, Deserialize)]
pub struct KeyboardV1 {
    pub layout: String,
    #[serde(default)]
    pub variant: String,
    /// Optional: the layout switch (absent: `ctrl_shift_release`).
    #[serde(default = "default_kb_switch")]
    pub switch: String,
}

/// `user` of a version 1 plan.
#[derive(Clone, Deserialize)]
pub struct UserV1 {
    #[serde(default)]
    pub full_name: String,
    pub login: String,
    pub password: String,
    #[serde(default)]
    pub autologin: bool,
}

impl std::fmt::Debug for UserV1 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UserV1")
            .field("full_name", &self.full_name)
            .field("login", &self.login)
            .field("password", &"[REDACTED]")
            .field("autologin", &self.autologin)
            .finish()
    }
}

fn swap_none() -> String {
    "none".into()
}

fn btrfs_name() -> String {
    "btrfs".into()
}

/// The flat install plan of the ISO's `tests/install.sh` (README 6, "Plan (`--unattended`,
/// version 1)").
#[derive(Clone, Deserialize)]
pub struct PlanV1 {
    pub version: u32,
    pub disk: String,
    #[serde(default)]
    pub erase_disk: bool,
    #[serde(default = "btrfs_name")]
    pub filesystem: String,
    #[serde(default)]
    pub encryption: Option<serde_json::Value>,
    #[serde(default = "swap_none")]
    pub swap: String,
    pub locale: String,
    pub keyboard: KeyboardV1,
    pub timezone: String,
    pub hostname: String,
    pub user: UserV1,
    #[serde(default)]
    pub reboot: bool,
}

impl std::fmt::Debug for PlanV1 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlanV1")
            .field("version", &self.version)
            .field("disk", &self.disk)
            .field("erase_disk", &self.erase_disk)
            .field("filesystem", &self.filesystem)
            .field("encryption", &self.encryption.as_ref().map(|_| "[REDACTED]"))
            .field("swap", &self.swap)
            .field("locale", &self.locale)
            .field("keyboard", &self.keyboard)
            .field("timezone", &self.timezone)
            .field("hostname", &self.hostname)
            .field("user", &self.user)
            .field("reboot", &self.reboot)
            .finish()
    }
}

impl PlanV1 {
    /// The native plan; refuses what this engine does not do (rather than ignoring it).
    pub fn into_plan(self, probe: &SystemProbe) -> Result<InstallPlan, String> {
        if self.version != 1 {
            return Err(format!("plan version {} is not known (only 1)", self.version));
        }
        if !self.erase_disk {
            return Err("a version 1 plan installs with \"erase_disk\": true only; use a native plan (mode \"replace_partition\" or \"manual\") for anything else".into());
        }
        let (encrypt_luks2, luks_passphrase) = match &self.encryption {
            None | Some(serde_json::Value::Null) | Some(serde_json::Value::Bool(false)) => (false, String::new()),
            Some(serde_json::Value::Object(map)) => {
                let pass = map
                    .get("passphrase")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| "encryption: expected \"passphrase\" string inside \"encryption\" object".to_string())?;
                validate_luks_passphrase(pass).map_err(|e| format!("encryption: {e}"))?;
                (true, pass.to_string())
            }
            Some(_) => {
                return Err("encryption: use null or {\"passphrase\": \"...\"}".into());
            }
        };
        if self.swap != "none" {
            return Err(format!("swap {:?} is not supported: zram is always on, use \"swap\": \"none\"", self.swap));
        }
        let root_fs = match self.filesystem.as_str() {
            "btrfs" => RootFs::Btrfs,
            "ext4" => RootFs::Ext4,
            other => return Err(format!("file system {other:?} is not offered (btrfs or ext4)")),
        };
        let layouts: Vec<&str> = self.keyboard.layout.split(',').map(str::trim).filter(|l| !l.is_empty()).collect();
        let variants: Vec<&str> = self.keyboard.variant.split(',').map(str::trim).collect();
        let code = |i: usize| -> Option<String> {
            let l = layouts.get(i)?;
            Some(match variants.get(i).filter(|v| !v.is_empty()) {
                Some(v) => format!("{l}({v})"),
                None => l.to_string(),
            })
        };
        let kb_layout = code(0).unwrap_or_else(|| "us".into());
        let locale_code = if thanksos_common_rs::i18n::is_blocked_locale_tag(&self.locale) {
            self.locale.clone()
        } else {
            thanksos_common_rs::i18n::try_resolve_locale(&self.locale)
                .map(|m| m.code.to_string())
                .unwrap_or_else(default_locale_code)
        };
        Ok(InstallPlan {
            mode: TargetMode::EraseDisk { disk: self.disk },
            account: AccountConfig {
                full_name: self.user.full_name,
                username: self.user.login,
                password: self.user.password,
                hostname: self.hostname,
                autologin: self.user.autologin,
            },
            region: RegionConfig {
                locale: self.locale,
                timezone: self.timezone,
                kb_layout,
                kb_extra: code(1),
                kb_switch: self.keyboard.switch,
            },
            locale_code,
            install_lang_extras: false,
            uefi: probe.uefi,
            squashfs_path: probe.squashfs_path.clone().unwrap_or_default(),
            root_fs,
            continue_on_shared_esp: true,
            oobe: OobeConfig::default(),
            encrypt_luks2,
            luks_passphrase,
            reboot: self.reboot,
        })
    }
}

/// One line of the summary page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanSummaryStep {
    pub title: String,
    pub detail: String,
    /// Erases data (shown in red by the wizard).
    pub destructive: bool,
}

fn step(title: &str, detail: String, destructive: bool) -> PlanSummaryStep {
    PlanSummaryStep { title: title.into(), detail, destructive }
}

/// `^[a-z_][a-z0-9_-]{0,31}$`
pub fn username_valid(u: &str) -> bool {
    let mut c = u.chars();
    matches!(c.next(), Some(f) if f.is_ascii_lowercase() || f == '_')
        && u.len() <= 32
        && c.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// `^[a-zA-Z0-9-]{1,63}$`, not starting or ending with `-`.
pub fn hostname_valid(h: &str) -> bool {
    (1..=63).contains(&h.len())
        && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && !h.starts_with('-')
        && !h.ends_with('-')
}

pub fn gib(b: u64) -> String {
    format!("{:.1} GiB", b as f64 / GIB as f64)
}

fn disk_label(d: &DiskInfo) -> String {
    let model = if d.model.is_empty() { "disk".to_string() } else { d.model.clone() };
    format!("{} ({model}, {})", d.path, gib(d.size_bytes))
}

/// Checks shared by every partition the plan writes to or mounts.
fn check_usable_part<'a>(
    probe: &'a SystemProbe,
    path: &str,
    what: &str,
    errs: &mut Vec<String>,
) -> Option<(&'a DiskInfo, &'a PartInfo)> {
    let Some((d, p)) = probe.partition(path) else {
        errs.push(format!("{what} {path} was not found on this computer"));
        return None;
    };
    if d.is_live_media || probe.live_disk.as_deref() == Some(d.path.as_str()) {
        errs.push(format!("{what} {path} is on the live medium {}: refused", d.path));
    }
    if d.is_active_root || probe.active_root_disk.as_deref() == Some(d.path.as_str()) {
        errs.push(format!("{what} {path} is on the disk of the running system {}: refused", d.path));
    }
    if let Some(m) = &p.mountpoint {
        errs.push(format!("{what} {path} is in use (mounted at {m}): unmount it first"));
    }
    if !p.active_holders.is_empty() {
        errs.push(format!(
            "{what} {path} is in use by active device mapping(s) ({}): close or deactivate them first",
            p.active_holders.join(", ")
        ));
    }
    Some((d, p))
}

fn check_root_part(probe: &SystemProbe, plan: &InstallPlan, path: &str, errs: &mut Vec<String>) -> Option<(DiskInfo, PartInfo)> {
    let (d, p) = check_usable_part(probe, path, "System partition", errs)?;
    if p.is_esp {
        errs.push(format!("System partition {path} is an EFI System Partition: it is never formatted as the system"));
    }
    if p.size_bytes < MIN_ROOT_PART_BYTES {
        errs.push(format!("System partition {path} is {}; at least {} is needed", gib(p.size_bytes), gib(MIN_ROOT_PART_BYTES)));
    }
    if probe.squashfs_unpacked_bytes > 0 && p.size_bytes < probe.squashfs_unpacked_bytes + 4 * GIB {
        errs.push(format!(
            "System partition {path} ({}) is too small for the system ({} + 4 GiB free)",
            gib(p.size_bytes),
            gib(probe.squashfs_unpacked_bytes)
        ));
    }
    if !plan.uefi && d.pttype == "gpt" && !d.partitions.iter().any(|q| q.parttype == BIOS_GRUB_PARTTYPE) {
        errs.push(format!(
            "{} has a GPT partition table but no BIOS boot partition: the boot loader cannot be installed in BIOS mode",
            d.path
        ));
    }
    Some((d.clone(), p.clone()))
}

fn check_esp(probe: &SystemProbe, path: &str, root: &str, errs: &mut Vec<String>) -> Option<PartInfo> {
    if path == root {
        errs.push(format!("EFI partition {path} is the same as the system partition"));
        return None;
    }
    let (_, p) = check_usable_part(probe, path, "EFI partition", errs)?;
    if !p.is_esp {
        errs.push(format!("{path} is not an EFI System Partition"));
    }
    if p.size_bytes < MIN_ESP_BYTES {
        errs.push(format!("EFI partition {path} is {}; at least 96 MiB is needed", gib(p.size_bytes)));
    }
    Some(p.clone())
}

fn check_account(a: &AccountConfig, errs: &mut Vec<String>) {
    if !username_valid(&a.username) {
        errs.push(format!(
            "User name {:?} is not valid: lower-case letters, digits, '_' and '-', starting with a letter or '_', at most 32",
            a.username
        ));
    } else if RESERVED_USERNAMES.contains(&a.username.as_str()) || a.username.starts_with("systemd-") {
        errs.push(format!("User name {:?} is reserved by the system", a.username));
    }
    if !hostname_valid(&a.hostname) {
        errs.push(format!("Computer name {:?} is not valid: letters, digits and '-', 1 to 63", a.hostname));
    }
    if a.password.is_empty() {
        errs.push("The password is empty".into());
    }
    if a.password.contains(['\n', '\r', '\0']) {
        errs.push("The password contains a line break".into());
    }
    if a.full_name.contains([':', '\n', '\r', '\0', ',']) {
        errs.push("The full name may not contain ':', ',' or line breaks".into());
    }
}

fn check_region(r: &RegionConfig, errs: &mut Vec<String>) {
    if !crate::system::locale_allowed(&r.locale) {
        errs.push(format!("Language {:?} is not available", r.locale));
    }
    if !crate::system::timezone_allowed(&r.timezone) {
        errs.push(format!("Time zone {:?} is not available", r.timezone));
    }
    if !crate::system::keyboard_allowed(&r.kb_layout) {
        errs.push(format!("Keyboard layout {:?} is not available", r.kb_layout));
    }
    if let Some(x) = &r.kb_extra {
        if !crate::system::keyboard_allowed(x) {
            errs.push(format!("Keyboard layout {x:?} is not available"));
        }
    }
    let grp_ok = r.kb_switch.strip_prefix("grp:").is_some_and(|n| {
        !n.is_empty() && n.len() <= 40 && n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    });
    if !(r.kb_switch.is_empty() || r.release_switch() || grp_ok) {
        errs.push(format!("Layout switch {:?} is not known", r.kb_switch));
    }
}

fn check_oobe(o: &OobeConfig, errs: &mut Vec<String>) {
    if let Some(s) = o.scale {
        if !(s.is_finite() && (1.0..=3.0).contains(&s)) {
            errs.push(format!("Display scale {s} is out of range (100 % to 300 %)"));
        }
    }
    if !matches!(o.theme.as_str(), "" | "dark" | "light") {
        errs.push(format!("Theme {:?} is not known (dark or light)", o.theme));
    }
    if !matches!(o.ui_style.as_str(), "" | "classic" | "modern") {
        errs.push(format!("Shell style {:?} is not known (classic or modern)", o.ui_style));
    }
    for m in &o.monitors {
        let name_ok = !m.output.is_empty() && m.output.len() <= 64 && m.output.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
        if !name_ok || m.w == 0 || m.h == 0 || m.w > 16384 || m.h > 16384 || !(m.rate.is_finite() && m.rate > 0.0 && m.rate < 1000.0) {
            errs.push(format!("Monitor {:?} ({}x{} @ {} Hz) is not valid", m.output, m.w, m.h, m.rate));
        }
    }
}

/// Check the plan against this machine. `Ok` = the summary steps; `Err` = every refusal.
pub fn validate_plan(plan: &InstallPlan, probe: &SystemProbe) -> Result<Vec<PlanSummaryStep>, Vec<String>> {
    let mut errs = Vec::new();
    let mut steps = Vec::new();
    check_account(&plan.account, &mut errs);
    check_region(&plan.region, &mut errs);
    if thanksos_common_rs::i18n::is_blocked_locale_tag(&plan.locale_code)
        || thanksos_common_rs::i18n::try_resolve_locale(&plan.locale_code).is_none()
    {
        errs.push(format!("Language code {:?} is not supported", plan.locale_code));
    }
    check_oobe(&plan.oobe, &mut errs);
    if crate::runner::network_install_active() && !probe.online {
        errs.push(
            "The network installer needs an internet connection. Connect to Wi-Fi or Ethernet, then try again."
                .into(),
        );
    }
    if plan.squashfs_path.as_os_str().is_empty() {
        errs.push("No system image (squashfs) was found on the live medium".into());
    } else if let Err(e) = crate::squashfs::check_plan_image(&plan.squashfs_path, probe.squashfs_path.as_deref()) {
        errs.push(e);
    }
    if plan.uefi != probe.uefi {
        errs.push(format!(
            "The plan is for {} but this computer started in {} mode",
            if plan.uefi { "UEFI" } else { "BIOS" },
            if probe.uefi { "UEFI" } else { "BIOS" }
        ));
    }
    let fs = plan.root_fs.as_str();
    match &plan.mode {
        TargetMode::EraseDisk { disk } => match probe.disk(disk) {
            None => errs.push(format!("Disk {disk} was not found on this computer")),
            Some(d) => {
                if d.is_live_media || probe.live_disk.as_deref() == Some(disk.as_str()) {
                    errs.push(format!("{disk} is the live medium this system runs from: refused"));
                }
                if d.is_active_root || probe.active_root_disk.as_deref() == Some(disk.as_str()) {
                    errs.push(format!("{disk} holds the running system: refused"));
                }
                let min_disk = if plan.encrypt_luks2 {
                    MIN_DISK_BYTES + BOOT_SIZE_MIB * 1024 * 1024
                } else {
                    MIN_DISK_BYTES
                };
                if d.size_bytes < min_disk {
                    errs.push(format!("{disk} is {}; at least {} is needed", gib(d.size_bytes), gib(min_disk)));
                }
                let unpacked_headroom = if plan.encrypt_luks2 { 6 * GIB } else { 5 * GIB };
                if probe.squashfs_unpacked_bytes > 0 && d.size_bytes < probe.squashfs_unpacked_bytes + unpacked_headroom {
                    errs.push(format!("{disk} is too small for the system ({})", gib(probe.squashfs_unpacked_bytes)));
                }
                if let Some(m) = &d.mountpoint {
                    errs.push(format!("{disk} is in use (mounted at {m}): unmount it first"));
                }
                if !d.active_holders.is_empty() {
                    errs.push(format!(
                        "{disk} is in use by active device mapping(s) ({}): close or deactivate them first",
                        d.active_holders.join(", ")
                    ));
                }
                for p in &d.partitions {
                    if let Some(m) = &p.mountpoint {
                        errs.push(format!("{} on {disk} is in use (mounted at {m}): unmount it first", p.path));
                    }
                    if !p.active_holders.is_empty() {
                        errs.push(format!(
                            "{} on {disk} is in use by active device mapping(s) ({}): close or deactivate them first",
                            p.path,
                            p.active_holders.join(", ")
                        ));
                    }
                }
                let lost: Vec<String> = d
                    .partitions
                    .iter()
                    .map(|p| match &p.os_hint {
                        Some(h) => format!("{} ({h})", p.path),
                        None => p.path.clone(),
                    })
                    .collect();
                steps.push(step(
                    "Erase disk",
                    if lost.is_empty() {
                        format!("Erase {}", disk_label(d))
                    } else {
                        format!("Erase {} and everything on it: {}", disk_label(d), lost.join(", "))
                    },
                    true,
                ));
                let bios_gpt = bios_erase_uses_gpt(plan.uefi, d.size_bytes);
                steps.push(step(
                    "Partition",
                    match (plan.uefi, bios_gpt, plan.encrypt_luks2) {
                        (true, _, true) => format!(
                            "New GPT: {ESP_SIZE_MIB} MiB EFI System Partition (FAT32) + {BOOT_SIZE_MIB} MiB ext4 /boot + encrypted {fs} system partition"
                        ),
                        (true, _, false) => format!(
                            "New GPT: {ESP_SIZE_MIB} MiB EFI System Partition (FAT32) + {fs} system partition"
                        ),
                        (false, true, true) => format!(
                            "New GPT (> 2 TiB disk): 1 MiB BIOS boot partition + {BOOT_SIZE_MIB} MiB ext4 /boot + encrypted {fs} system partition"
                        ),
                        (false, true, false) => format!(
                            "New GPT (> 2 TiB disk): 1 MiB BIOS boot partition + {fs} system partition"
                        ),
                        (false, false, true) => format!(
                            "New MBR: {BOOT_SIZE_MIB} MiB bootable ext4 /boot + encrypted {fs} system partition"
                        ),
                        (false, false, false) => format!("New MBR: one bootable {fs} system partition"),
                    },
                    true,
                ));
            }
        },
        TargetMode::ShrinkAndInstallAlong { source_part, efi_part, new_existing_bytes, thanksos_alloc_bytes } => {
            if let Some((d, p)) = check_usable_part(probe, source_part, "Partition to shrink", &mut errs) {
                if !plan.uefi && d.pttype == "gpt" && !d.partitions.iter().any(|q| q.parttype == BIOS_GRUB_PARTTYPE) {
                    errs.push(format!(
                        "{} has a GPT partition table but no BIOS boot partition: the boot loader cannot be installed in BIOS mode",
                        d.path
                    ));
                }
                if let Err(e) = crate::shrink::check_mbr_shrink_eligibility(d, p, *thanksos_alloc_bytes) {
                    errs.push(e);
                }
                match crate::shrink::shrink_plan_exact(p, *new_existing_bytes, *thanksos_alloc_bytes) {
                    Ok(sp) => {
                        if probe.squashfs_unpacked_bytes > 0 && sp.thanksos_alloc_bytes < probe.squashfs_unpacked_bytes + 4 * GIB {
                            errs.push(format!(
                                "New ThanksOS partition ({}) is too small for the system ({} + 4 GiB free)",
                                gib(sp.thanksos_alloc_bytes),
                                gib(probe.squashfs_unpacked_bytes)
                            ));
                        }
                        steps.push(step(
                            "Shrink partition",
                            format!(
                                "Shrink {source_part} ({}) from {} to {} (files kept)",
                                sp.fs_type.display_label(),
                                gib(sp.old_size_bytes),
                                gib(sp.new_existing_bytes)
                            ),
                            false,
                        ));
                        steps.push(step(
                            "Create partition",
                            format!("Create {} {fs} partition for ThanksOS on {}", gib(sp.thanksos_alloc_bytes), d.path),
                            false,
                        ));
                    }
                    Err(e) => errs.push(e),
                }
            }
            match (plan.uefi, efi_part) {
                (true, None) => errs.push("UEFI needs an EFI System Partition: choose one".into()),
                (true, Some(e)) => {
                    if check_esp(probe, e, source_part, &mut errs).is_some() {
                        steps.push(step("EFI partition", format!("Use {e} as /boot/efi (kept, not formatted)"), false));
                    }
                }
                (false, _) => {}
            }
        }
        TargetMode::ReplacePartition { root_part, efi_part } => {
            if let Some((_, p)) = check_root_part(probe, plan, root_part, &mut errs) {
                steps.push(step(
                    "Format",
                    format!("Format {root_part} ({}, {}) as {fs}", gib(p.size_bytes), p.os_hint.as_deref().unwrap_or("empty")),
                    true,
                ));
            }
            match (plan.uefi, efi_part) {
                (true, None) => errs.push("UEFI needs an EFI System Partition: choose one".into()),
                (true, Some(e)) => {
                    if check_esp(probe, e, root_part, &mut errs).is_some() {
                        steps.push(step("EFI partition", format!("Use {e} as /boot/efi (kept, not formatted)"), false));
                    }
                }
                (false, _) => {}
            }
        }
        TargetMode::Manual { root_part, format_root, efi_part, format_efi, home_part, format_home } => {
            if let Some((_, _)) = check_root_part(probe, plan, root_part, &mut errs) {
                if *format_root {
                    steps.push(step("Format", format!("Format {root_part} as {fs} (/)"), true));
                } else {
                    errs.push(format!(
                        "System partition {root_part} must be formatted: installing over an unformatted / is not allowed"
                    ));
                }
            }
            match (plan.uefi, efi_part) {
                (true, None) => errs.push("UEFI needs an EFI System Partition: choose one".into()),
                (true, Some(e)) => {
                    if check_esp(probe, e, root_part, &mut errs).is_some() {
                        steps.push(if *format_efi {
                            step("EFI partition", format!("Format {e} as FAT32 (/boot/efi): other systems' boot files on it are erased"), true)
                        } else {
                            step("EFI partition", format!("Use {e} as /boot/efi (kept, not formatted)"), false)
                        });
                    }
                }
                (false, _) => {}
            }
            if let Some(h) = home_part {
                if h == root_part || efi_part.as_deref() == Some(h.as_str()) {
                    errs.push(format!("Home partition {h} is also used for another purpose"));
                } else if let Some((_, p)) = check_usable_part(probe, h, "Home partition", &mut errs) {
                    if p.is_esp {
                        errs.push(format!("Home partition {h} is an EFI System Partition"));
                    }
                    if *format_home {
                        steps.push(step("Home partition", format!("Format {h} as {fs} (/home)"), true));
                    } else if !matches!(p.fstype.as_str(), "ext4" | "btrfs" | "xfs") {
                        errs.push(format!("{h} has no Linux file system ({:?}): it has to be formatted", p.fstype));
                    } else {
                        steps.push(step("Home partition", format!("Use {h} ({}) as /home, files kept", p.fstype), false));
                    }
                }
            }
        }
    }
    if plan.encrypt_luks2 {
        if let Err(e) = validate_luks_passphrase(&plan.luks_passphrase) {
            errs.push(e);
        }
        if !matches!(plan.mode, TargetMode::EraseDisk { .. }) {
            errs.push(
                "LUKS2 encryption requires Erase disk mode so a separate unencrypted 1024 MiB /boot partition can be created"
                    .into(),
            );
        }
        steps.push(step(
            "Encryption",
            format!(
                "Encrypt ThanksOS system partition with LUKS2 (AES-256-XTS, Argon2id) + unencrypted {BOOT_SIZE_MIB} MiB ext4 /boot"
            ),
            false,
        ));
    }
    let r = &plan.region;
    steps.push(step("Copy system", format!("Copy ThanksOS from {}", plan.squashfs_path.display()), false));
    steps.push(step(
        "Region",
        format!(
            "Language {}, time zone {}, keyboard {}{}{}",
            r.locale,
            r.timezone,
            r.kb_layout,
            r.kb_extra.as_deref().map(|x| format!(" + {x}")).unwrap_or_default(),
            if r.kb_extra.is_some() {
                format!(", switch {}", KB_SWITCHES.iter().find(|s| s.0 == r.kb_switch).map_or(r.kb_switch.as_str(), |s| s.1))
            } else {
                String::new()
            }
        ),
        false,
    ));
    if plan.install_lang_extras {
        if let Some(pack) = crate::system::language_extra_pack(&plan.locale_code) {
            let ime_note = if pack.needs_fcitx5 {
                format!(" + /etc/environment.d/{}", crate::system::IME_DROPIN_FILENAME)
            } else {
                String::new()
            };
            steps.push(step(
                "Language extras",
                format!("{} ({}){}", pack.title, pack.apt_packages.join(", "), ime_note),
                false,
            ));
        }
    }
    let a = &plan.account;
    steps.push(step(
        "Account",
        format!(
            "User {} ({}), computer name {}{}",
            a.username,
            if a.full_name.is_empty() { "no full name" } else { &a.full_name },
            a.hostname,
            if a.autologin { ", signs in automatically" } else { "" }
        ),
        false,
    ));
    steps.push(step("Boot loader", boot_loader_line(plan, probe, BootSetup::detect()), false));
    if errs.is_empty() {
        Ok(steps)
    } else {
        Err(errs)
    }
}

/// How the installer on this system sets up start-up, which decides what the summary may promise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootSetup {
    /// `thanksos-bootctl` runs: the fast start ([`boot_mode`]: systemd-boot or lean GRUB).
    Fast,
    /// The live system's `install-step` does the boot steps (or `thanksos-bootctl` is missing): GRUB
    /// with the full start-up image, whatever [`boot_mode`] would pick.
    Grub,
}

impl BootSetup {
    /// The same choice the installer makes when it runs here.
    pub fn detect() -> Self {
        if crate::runner::detect_step_command().is_some() || !std::path::Path::new(crate::runner::BOOTCTL).exists() {
            BootSetup::Grub
        } else {
            BootSetup::Fast
        }
    }
}

/// The "Boot loader" line of the summary: what the installer really puts on the disk.
pub fn boot_loader_line(plan: &InstallPlan, probe: &SystemProbe, setup: BootSetup) -> String {
    let others = if other_os_present(plan, probe) { " with the other systems in its menu" } else { "" };
    match (setup, boot_mode(plan, probe)) {
        (_, BootMode::Bios) => format!("GRUB (BIOS) on {}{others}", boot_disk(plan).unwrap_or_default()),
        (BootSetup::Fast, BootMode::SdBoot) => "systemd-boot + unified kernel image (UEFI); Secure Boot via the signed GRUB router to the Canonical kernel; firmware entry \"ThanksOS\"".into(),
        (BootSetup::Fast, BootMode::GrubLean) => "GRUB (UEFI, Secure Boot) with other systems in its menu; firmware entry \"ThanksOS\"".into(),
        (BootSetup::Grub, _) => format!("GRUB (UEFI, Secure Boot through the signed shim){others}; firmware entry \"ThanksOS\""),
    }
}

/// Another operating system stays on this computer (dual boot): the shrink mode always, or a
/// recognised system on a partition the plan keeps.
pub fn other_os_present(plan: &InstallPlan, probe: &SystemProbe) -> bool {
    if matches!(plan.mode, TargetMode::ShrinkAndInstallAlong { .. }) {
        return true;
    }
    for d in probe.target_disks() {
        if let TargetMode::EraseDisk { disk } = &plan.mode {
            if d.path == *disk {
                continue;
            }
        }
        for p in &d.partitions {
            let skip = match &plan.mode {
                TargetMode::ReplacePartition { root_part, .. } => p.path == *root_part,
                TargetMode::Manual { root_part, home_part, .. } => {
                    p.path == *root_part || home_part.as_deref() == Some(p.path.as_str())
                }
                _ => false,
            };
            if skip || p.is_esp {
                continue;
            }
            if let Some(hint) = &p.os_hint {
                if !matches!(
                    hint.as_str(),
                    "" | "EFI system" | "Reserved (other system)" | "BIOS boot" | "Linux swap" | "exFAT data" | "FAT data"
                ) {
                    return true;
                }
            }
        }
    }
    false
}

/// How the installed system starts (see `thanksos-bootctl`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum BootMode {
    /// UEFI, own EFI partition with room: shim → signed GRUB router → systemd-boot + THANKSOS
    /// unified kernel image (Secure Boot off) or the Canonical kernel (Secure Boot on).
    SdBoot,
    /// UEFI with a small or shared EFI partition, or another system on the computer: the GRUB
    /// menu (hidden when alone) with the same Secure Boot kernel switch and lean start-up image.
    GrubLean,
    /// Legacy BIOS GRUB with the lean start-up image.
    Bios,
}

impl BootMode {
    pub fn as_str(self) -> &'static str {
        match self {
            BootMode::SdBoot => "sdboot",
            BootMode::GrubLean => "grub-lean",
            BootMode::Bios => "bios",
        }
    }
}

/// EFI partition size that leaves room for the start-up image files of systemd-boot mode
/// (two THANKSOS kernels, the all-drivers image and two Canonical kernels need about 200 MiB).
pub const SDBOOT_MIN_ESP_BYTES: u64 = 300 * 1024 * 1024;

/// The boot mode for a plan: systemd-boot only on UEFI with an EFI partition this install
/// formats itself (fresh, at least 300 MiB) and no other system on the computer.
pub fn boot_mode(plan: &InstallPlan, probe: &SystemProbe) -> BootMode {
    if !plan.uefi {
        return BootMode::Bios;
    }
    if other_os_present(plan, probe) {
        return BootMode::GrubLean;
    }
    let fresh_esp_bytes = match &plan.mode {
        TargetMode::EraseDisk { .. } => Some(ESP_SIZE_MIB * 1024 * 1024),
        TargetMode::Manual { efi_part: Some(e), format_efi: true, .. } => probe.partition(e).map(|(_, p)| p.size_bytes),
        _ => None,
    };
    match fresh_esp_bytes {
        Some(b) if b >= SDBOOT_MIN_ESP_BYTES => BootMode::SdBoot,
        _ => BootMode::GrubLean,
    }
}

/// The disk the BIOS boot loader goes to (the system partition's disk).
pub fn boot_disk(plan: &InstallPlan) -> Option<String> {
    match &plan.mode {
        TargetMode::EraseDisk { disk } => Some(disk.clone()),
        TargetMode::ShrinkAndInstallAlong { source_part: root_part, .. }
        | TargetMode::ReplacePartition { root_part, .. }
        | TargetMode::Manual { root_part, .. } => crate::probe::disk_of_partition(root_part),
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/plan__tests.rs"]
pub(crate) mod tests;
