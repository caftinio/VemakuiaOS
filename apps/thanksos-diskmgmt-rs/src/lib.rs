//! `thanksos-diskmgmt-rs`: 1:1 native Rust Disk Management (`diskmgmt.msc`) for ThanksOS.
//!
//! Features:
//! - Exact 1:1 split view (`Volume List` / `Disk List` / `Graphical View` / `Hidden`)
//! - Exact 200% HiDPI Dark & Light rendering with hand-hinted FreeType Arial (`TextEngine`)
//! - Zero-flicker MIT-SHM rendering, drift-free `WindowGeomStore`, `CursorManager`,
//!   `WheelCoalescer`, `ClipboardManager`, `show_menubar_menu_with_expose`,
//!   `show_context_menu_with_expose`, and `F1` About via `dialogs::show_about_dialog`
//! - Fast native block-device inspection (`/sys/block` + `/run/udev/data` + `/proc/self/mountinfo`
//!   + `statvfs` with `lsblk -J` fallback and stand-in env overrides)
//! - Exact 3-tier safety rules (Tier A refused, Tier B red warning + typed confirmation,
//!   Tier C normal warning) + strict agent-session read-only gate (see `agent_gate`)
//! - Exact CLI & Unix socket IPC contract + `--embed-into XID` Computer Management embedding.

mod actions;
mod icons;
mod modals;
mod model;
mod ntfs_fstab;
mod palette;
mod ui;
mod usbwriter;

use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use thanksos_common_rs::cli::{self, KeySpec, KeyTable};
use thanksos_common_rs::clipboard::ClipboardManager;
use thanksos_common_rs::config;
use thanksos_common_rs::context_menu::{
    show_context_menu_with_expose, show_menubar_menu_with_expose, MenuItem, MenuMark, MenuOutcome,
};
use thanksos_common_rs::i18n;
use thanksos_common_rs::icon_loader::IconLoader;
use thanksos_common_rs::ipc::{self, LineServer};
use thanksos_common_rs::monitor_scale::WindowScale;
use thanksos_common_rs::paths;
use thanksos_common_rs::shm_surface::{
    self, detect_scale_strict, PhysicalKeys, ShmSurface, XK_DOWN, XK_END, XK_HOME, XK_LEFT,
    XK_RETURN, XK_RIGHT, XK_UP,
};
use thanksos_common_rs::text::{TextEngine, TextMode};
use thanksos_common_rs::theme::{self, FontSmoothing, ThemeTarget};
use thanksos_common_rs::window_geom::{self, SavedGeom, WindowGeomStore};
use thanksos_common_rs::xcursor::{CursorKind, CursorManager};
use serde_json::{json, Map, Value};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ConfigureWindowAux, ConnectionExt, EventMask, KeyButMask, PropMode, Window,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as WrapperConnectionExt;

use crate::actions::{
    action_title, available, execute_plan, is_known_action, letter_gate, log_change, make_plan,
    mutation_gate, read_explorer_letters, tier_of, NOT_ON_THIS_PC,
};
use crate::modals::{
    show_about_diskmgmt, show_confirm_tier_b, show_confirm_tier_c, show_disk_properties,
    show_format_dialog, show_initialize_dialog, show_message_modal, show_new_volume_dialog,
    show_ntfs_driver_dialog, show_ntfs_mount_warning_dialog, show_paths_dialog, show_resize_dialog,
    show_volume_properties, ResizeInitialMode, ResizeOutcome,
};
use crate::model::{format_gb, ItemRef, Layout, SafetyTier, Source};
use crate::palette::{load_palette, Palette};
use crate::ui::{
    px, render_main_window, sorted_disks, sorted_volumes, FocusPane, FrameHits, HitTarget,
    PaneView, ScrollPane, ToolId, UiState,
};

const APP: &str = "thanksos-diskmgmt";

/// Embed features we implement: plain window + `@MENUS` (no own tree / pane / toolbar wire).
const EMBED_CAPS: cli::EmbedCaps = cli::EmbedCaps { pane: false, tree: false, toolbar: false };
const TITLE: &str = "Disk Management";
const XK_F1: u32 = 0xffbe;
const XK_F5: u32 = 0xffc2;
const XK_F10: u32 = 0xffc7;
const XK_MENU: u32 = 0xff67;
const XK_KP_ENTER: u32 = 0xff8d;

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_stop(_: libc::c_int) {
    STOP.store(true, Ordering::SeqCst);
}

/// Main-loop idle poll timeout. Background threads (udev hotplug, embed stdin) wake the loop
/// through a [`WakePipe`], so nothing needs faster polling; this only paces the theme and
/// mount-table checks.
const IDLE_POLL_MS: i32 = 800;

/// Self-pipe that lets background threads wake the main `poll()` immediately.
pub(crate) struct WakePipe {
    rd: std::os::fd::OwnedFd,
    wr: std::sync::Arc<std::os::fd::OwnedFd>,
}

/// Cloneable write end of a [`WakePipe`]; keeps the fd alive for as long as any thread holds it.
#[derive(Clone)]
pub(crate) struct Waker(std::sync::Arc<std::os::fd::OwnedFd>);

impl Waker {
    pub(crate) fn wake(&self) {
        let b = [1u8];
        // SAFETY: valid open fd owned by the Arc; non-blocking, a full pipe (EAGAIN) is fine.
        unsafe {
            libc::write(self.0.as_raw_fd(), b.as_ptr().cast(), 1);
        }
    }
}

impl WakePipe {
    pub(crate) fn new() -> Option<Self> {
        use std::os::fd::FromRawFd;
        let mut fds = [0 as libc::c_int; 2];
        // SAFETY: pipe2 fills two fresh fds that we take ownership of right away.
        if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC) } != 0 {
            return None;
        }
        let (rd, wr) = unsafe {
            (
                std::os::fd::OwnedFd::from_raw_fd(fds[0]),
                std::os::fd::OwnedFd::from_raw_fd(fds[1]),
            )
        };
        Some(Self {
            rd,
            wr: std::sync::Arc::new(wr),
        })
    }

    pub(crate) fn waker(&self) -> Waker {
        Waker(std::sync::Arc::clone(&self.wr))
    }

    pub(crate) fn read_fd(&self) -> std::os::fd::RawFd {
        self.rd.as_raw_fd()
    }

    /// Empty the pipe after a wake-up.
    pub(crate) fn drain(&self) {
        let mut buf = [0u8; 64];
        // SAFETY: non-blocking read into a local buffer until EAGAIN / EOF.
        while unsafe { libc::read(self.rd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) } > 0 {}
    }
}

/// Poll timeout for the main loop: `base_ms`, shortened so a pending deadline (status-bar
/// clear, debounced hotplug rescan) fires on time. Never negative, never longer than `base_ms`.
fn main_poll_timeout_ms(now: Instant, base_ms: i32, deadlines: [Option<Instant>; 2]) -> i32 {
    let mut t = base_ms.max(0);
    for d in deadlines.into_iter().flatten() {
        let left = d.saturating_duration_since(now).as_millis();
        let left = i32::try_from(left).unwrap_or(i32::MAX).saturating_add(1);
        t = t.min(left);
    }
    t
}

fn socket_path() -> PathBuf {
    if let Ok(p) = env::var("THANKSOS_DISKMGMT_SERVER") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    ipc::socket_path(APP, false)
}

fn state_file() -> PathBuf {
    paths::config_dir("diskmgmt")
        .map(|d| d.join("state.json"))
        .unwrap_or_else(|_| paths::safe_tmp_dir("diskmgmt").join("state.json"))
}

fn build_keys() -> KeyTable {
    let mut keys = KeyTable::new();
    keys.insert(
        "refresh",
        KeySpec::Action {
            help: "read the disks again (Action > Refresh)".into(),
        },
    );
    keys
}

fn text_mode_for(s: FontSmoothing) -> TextMode {
    if s.is_smooth() {
        TextMode::Smooth
    } else {
        TextMode::HardPixel
    }
}

fn stopped_state() -> Map<String, Value> {
    let mut st = Map::new();
    st.insert("visible".into(), json!(false));
    for (k, v) in theme::status_fields(ThemeTarget::Apps) {
        st.insert(k, v);
    }
    let src = Source::from_env();
    match Layout::scan(&src, false) {
        Ok(lay) => {
            for (k, v) in lay.counts_json() {
                st.insert(k, v);
            }
        }
        Err(e) => {
            st.insert("error".into(), json!(e));
        }
    }
    st
}

fn help_text() -> &'static str {
    "Disk Management (thanksos-diskmgmt-rs)\n\n\
    Usage:\n\
      thanksos-diskmgmt                               open Disk Management, or raise open window\n\
      thanksos-diskmgmt --properties X                open Properties for disk or volume X\n\
      thanksos-diskmgmt --format VOLUME               open Format dialog for VOLUME\n\
      thanksos-diskmgmt --wipe DISK                   open Clean and Format for removable DISK\n\
      thanksos-diskmgmt --write-image [IMG] [--to D]  open USB Image Writer (alias: --write-iso, thanksos-usbwriter)\n\
      thanksos-diskmgmt --image-info IMG [--sha256] [--json]\n\
      thanksos-diskmgmt --targets [--json]            list removable USB targets & refusal reasons\n\
      thanksos-diskmgmt --write IMG --to D --dry-run [--json]\n\
      thanksos-diskmgmt --list [--json]               print disks and volumes (no window; read-only)\n\
      thanksos-diskmgmt --status                      JSON status (works running or stopped)\n\
      thanksos-diskmgmt --plan ACT X [k=v]            dry-run safety & UDisks2 plan [--json]\n\
      thanksos-diskmgmt --ntfs-state X [--json]       inspect NTFS Fast Startup / hibernation state\n\
      thanksos-diskmgmt --ntfs-driver [--json]        show active udisks NTFS driver (ntfs3 / ntfs-3g)\n\
      thanksos-diskmgmt --get/--set/--keys            standard THANKSOS CLI config hooks\n\
      thanksos-diskmgmt --do refresh                  rescan disks in running window\n\
      thanksos-diskmgmt --embed-into XID              embed inside Computer Management\n\
      thanksos-diskmgmt --standalone                  skip single-instance handover\n\
      thanksos-diskmgmt --quit                        close open window"
}

fn usbwriter_help_text() -> &'static str {
    "USB Image Writer (thanksos-usbwriter)\n\n\
    Usage:\n\
      thanksos-usbwriter [IMAGE] [--to DISK]   open USB Image Writer window\n\
      thanksos-usbwriter --status              JSON status (running or stopped)\n\
      thanksos-usbwriter --theme dark|light    override theme mode\n\
      thanksos-usbwriter --standalone          skip single-instance handover\n\
      thanksos-usbwriter --quit                close open window"
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ParsedEntry {
    DiskMgmt(LaunchOpts),
    UsbWriter(WriterCliCmd),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum WriterCliCmd {
    Help,
    Status,
    Quit,
    Gui {
        image: Option<String>,
        to_disk: Option<String>,
        standalone: bool,
        theme_override: Option<bool>,
        shot_path: Option<PathBuf>,
        shot_modal: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LaunchOpts {
    properties_target: Option<String>,
    format_target: Option<String>,
    wipe_target: Option<String>,
    embed_into: Option<u32>,
    embed_top: Option<u32>,
    standalone: bool,
    theme_override: Option<bool>,
    select_id: Option<String>,
    shot_path: Option<PathBuf>,
    shot_modal: Option<String>,
}

fn is_usbwriter_argv0(argv0: &str) -> bool {
    let base = std::path::Path::new(argv0)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(argv0);
    matches!(base, "thanksos-usbwriter" | "thanksos-usbwriter-rs")
}

fn parse_writer_args(args: &[String]) -> Result<WriterCliCmd, String> {
    if args.first().map(|s| s.as_str()) == Some("--help")
        || args.first().map(|s| s.as_str()) == Some("-h")
    {
        return Ok(WriterCliCmd::Help);
    }
    if args.first().map(|s| s.as_str()) == Some("--status") && args.len() == 1 {
        return Ok(WriterCliCmd::Status);
    }
    if args.first().map(|s| s.as_str()) == Some("--quit") && args.len() == 1 {
        return Ok(WriterCliCmd::Quit);
    }

    let mut image: Option<String> = None;
    let mut to_disk: Option<String> = None;
    let mut standalone = false;
    let mut theme_override: Option<bool> = None;
    let mut shot_path: Option<PathBuf> = None;
    let mut shot_modal: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--to" => {
                if i + 1 >= args.len() || args[i + 1].is_empty() {
                    return Err("--write-image [IMAGE] [--to DISK]".into());
                }
                to_disk = Some(args[i + 1].clone());
                i += 2;
            }
            "--standalone" => {
                standalone = true;
                i += 1;
            }
            "--theme" => {
                if i + 1 >= args.len() {
                    return Err("--theme dark|light".into());
                }
                theme_override = Some(args[i + 1].eq_ignore_ascii_case("light"));
                i += 2;
            }
            "--shot" => {
                if i + 1 >= args.len() {
                    return Err("--shot PATH".into());
                }
                shot_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--shot-modal" => {
                if i + 1 >= args.len() {
                    return Err("--shot-modal NAME".into());
                }
                shot_modal = Some(args[i + 1].clone());
                i += 2;
            }
            flag if flag.starts_with('-') => {
                return Err(format!("unknown argument {flag} (see --help)"));
            }
            positional => {
                if image.is_some() {
                    return Err("--write-image [IMAGE] [--to DISK]".into());
                }
                image = Some(positional.to_string());
                i += 1;
            }
        }
    }

    Ok(WriterCliCmd::Gui {
        image,
        to_disk,
        standalone,
        theme_override,
        shot_path,
        shot_modal,
    })
}

fn parse_gui_entry(argv0: &str, args: &[String]) -> Result<ParsedEntry, String> {
    if is_usbwriter_argv0(argv0) {
        return Ok(ParsedEntry::UsbWriter(parse_writer_args(args)?));
    }
    if matches!(
        args.first().map(|s| s.as_str()),
        Some("--write-image") | Some("--write-iso")
    ) {
        return Ok(ParsedEntry::UsbWriter(parse_writer_args(&args[1..])?));
    }

    let mut opts = LaunchOpts {
        properties_target: None,
        format_target: None,
        wipe_target: None,
        embed_into: None,
        embed_top: None,
        standalone: false,
        theme_override: None,
        select_id: None,
        shot_path: None,
        shot_modal: None,
    };

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--standalone" => {
                opts.standalone = true;
                i += 1;
            }
            "--properties" => {
                if i + 1 >= args.len() {
                    return Err("--properties needs a disk or a volume".into());
                }
                opts.properties_target = Some(args[i + 1].clone());
                i += 2;
            }
            "--format" => {
                if i + 1 >= args.len() {
                    return Err("--format VOLUME".into());
                }
                opts.format_target = Some(args[i + 1].clone());
                i += 2;
            }
            "--wipe" => {
                if i + 1 >= args.len() {
                    return Err("--wipe DISK".into());
                }
                opts.wipe_target = Some(args[i + 1].clone());
                i += 2;
            }
            "--embed-into" => {
                if i + 1 >= args.len() {
                    return Err("--embed-into needs a window id".into());
                }
                opts.embed_into = Some(parse_xid(&args[i + 1])?);
                i += 2;
            }
            "--embed-top" => {
                if i + 1 >= args.len() {
                    return Err("--embed-top needs a window id".into());
                }
                opts.embed_top = Some(parse_xid(&args[i + 1])?);
                i += 2;
            }
            "--theme" => {
                if i + 1 >= args.len() {
                    return Err("--theme dark|light".into());
                }
                opts.theme_override = Some(args[i + 1].eq_ignore_ascii_case("light"));
                i += 2;
            }
            "--select" => {
                if i + 1 >= args.len() {
                    return Err("--select ID".into());
                }
                opts.select_id = Some(args[i + 1].clone());
                i += 2;
            }
            "--shot" => {
                if i + 1 >= args.len() {
                    return Err("--shot PATH".into());
                }
                opts.shot_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--shot-modal" => {
                if i + 1 >= args.len() {
                    return Err("--shot-modal NAME".into());
                }
                opts.shot_modal = Some(args[i + 1].clone());
                i += 2;
            }
            other => {
                return Err(format!("unknown argument {other} (see --help)"));
            }
        }
    }

    Ok(ParsedEntry::DiskMgmt(opts))
}

fn run_image_info_cli(rest: &[String]) -> i32 {
    let js = rest.iter().any(|a| a == "--json");
    let want_sha = rest.iter().any(|a| a == "--sha256");
    let clean: Vec<&String> = rest
        .iter()
        .filter(|a| a.as_str() != "--json" && a.as_str() != "--sha256")
        .collect();
    if clean.len() != 1 {
        eprintln!("thanksos-diskmgmt: --image-info IMAGE [--sha256] [--json]");
        return cli::USAGE;
    }
    let path = clean[0];
    match usbwriter::inspect_image(path) {
        Ok(info) => {
            let sha = if want_sha {
                match usbwriter::sha256_file(std::path::Path::new(&info.path), None) {
                    Ok(Some(h)) => Some(h),
                    Ok(None) => None,
                    Err(e) => {
                        if js {
                            println!(
                                "{}",
                                serde_json::to_string_pretty(&json!({"image": path, "error": e}))
                                    .unwrap_or_else(|_| "{}".into())
                            );
                        } else {
                            eprintln!("thanksos-diskmgmt: {e}");
                        }
                        return cli::REFUSED;
                    }
                }
            } else {
                None
            };
            if js {
                let mut v = info.as_json();
                if let (Some(obj), Some(h)) = (v.as_object_mut(), sha) {
                    obj.insert("sha256".into(), json!(h));
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&v).unwrap_or_else(|_| "{}".into())
                );
            } else {
                let sz = info
                    .size
                    .map(format_gb)
                    .unwrap_or_else(|| "size unknown".into());
                let lbl = if info.label.is_empty() {
                    String::new()
                } else {
                    format!(", label {}", info.label)
                };
                let efi = if info.efi { ", EFI boot" } else { "" };
                println!("{}: {}, {sz}{lbl}{efi}", info.name, info.kind.text());
                if let Some(h) = sha {
                    println!("SHA-256 {h}");
                }
            }
            cli::OK
        }
        Err(e) => {
            if js {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({"image": path, "error": e}))
                        .unwrap_or_else(|_| "{}".into())
                );
            } else {
                eprintln!("thanksos-diskmgmt: {e}");
            }
            cli::REFUSED
        }
    }
}

fn run_targets_cli(rest: &[String]) -> i32 {
    if !(rest.is_empty() || (rest.len() == 1 && rest[0] == "--json")) {
        eprintln!("thanksos-diskmgmt: --targets takes only --json");
        return cli::USAGE;
    }
    let src = Source::from_env();
    let lay = match Layout::scan(&src, false) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("thanksos-diskmgmt: could not read the disks: {e}");
            return cli::REFUSED;
        }
    };
    let rows: Vec<Value> = usbwriter::targets(&lay)
        .into_iter()
        .map(|(d, why)| {
            json!({
                "device": d.path,
                "name": d.name(),
                "model": d.display_model(),
                "size": d.size,
                "bus": d.device_type(),
                "ok": why.is_none(),
                "why": why,
                "volumes": usbwriter::volume_lines(&lay, d),
            })
        })
        .collect();
    if !rest.is_empty() {
        println!(
            "{}",
            serde_json::to_string_pretty(&rows).unwrap_or_else(|_| "[]".into())
        );
    } else {
        for r in &rows {
            let ok = r["ok"].as_bool().unwrap_or(false);
            let dev = r["device"].as_str().unwrap_or("");
            let model = r["model"].as_str().unwrap_or("");
            let size = r["size"].as_u64().unwrap_or(0);
            let why = r["why"].as_str().unwrap_or("");
            println!(
                "{:<4} {dev} - {model} ({}){}",
                if ok { "yes" } else { "no" },
                format_gb(size),
                if ok { String::new() } else { format!(": {why}") }
            );
        }
    }
    cli::OK
}

fn run_write_dry_run_cli(rest: &[String]) -> i32 {
    let js = rest.iter().any(|a| a == "--json");
    let dry = rest.iter().any(|a| a == "--dry-run");
    let mut to: Option<String> = None;
    let mut pos: Vec<String> = Vec::new();
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--json" | "--dry-run" => i += 1,
            "--to" => {
                if i + 1 < rest.len() {
                    to = Some(rest[i + 1].clone());
                    i += 2;
                } else {
                    eprintln!("thanksos-diskmgmt: --write IMAGE --to DISK --dry-run [--json]");
                    return cli::USAGE;
                }
            }
            other => {
                pos.push(other.to_string());
                i += 1;
            }
        }
    }
    let (Some(img), Some(to_dev)) = (pos.first(), to.as_deref()) else {
        eprintln!("thanksos-diskmgmt: --write IMAGE --to DISK --dry-run [--json]");
        return cli::USAGE;
    };
    if pos.len() != 1 || to_dev.is_empty() {
        eprintln!("thanksos-diskmgmt: --write IMAGE --to DISK --dry-run [--json]");
        return cli::USAGE;
    }
    if !dry {
        eprintln!(
            "thanksos-diskmgmt: the command line only plans (add --dry-run); write from the window: thanksos-diskmgmt --write-image IMAGE"
        );
        return cli::USAGE;
    }
    let src = Source::from_env();
    let lay = match Layout::scan(&src, false) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("thanksos-diskmgmt: could not read the disks: {e}");
            return cli::REFUSED;
        }
    };
    let info = match usbwriter::inspect_image(img) {
        Ok(info) => info,
        Err(e) => {
            if js {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({"image": img, "target": to_dev, "refused": e}))
                        .unwrap_or_else(|_| "{}".into())
                );
            } else {
                println!("Refused: {e}");
            }
            return cli::REFUSED;
        }
    };
    match usbwriter::make_write_plan(&lay, &info, to_dev, true) {
        Ok(p) => {
            if js {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&p.as_json()).unwrap_or_else(|_| "{}".into())
                );
            } else {
                println!("{}", p.plan_text());
            }
            cli::OK
        }
        Err(e) => {
            if js {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({"image": img, "target": to_dev, "refused": e}))
                        .unwrap_or_else(|_| "{}".into())
                );
            } else {
                println!("Refused: {e}");
            }
            cli::REFUSED
        }
    }
}

fn dispatch_usbwriter_cli(cmd: WriterCliCmd) -> i32 {
    match cmd {
        WriterCliCmd::Help => {
            println!("{}", usbwriter_help_text());
            cli::OK
        }
        WriterCliCmd::Quit => {
            let sock = usbwriter::writer_socket_path();
            let _ = ipc::ask(&sock, "QUIT", Duration::from_secs(3));
            cli::OK
        }
        WriterCliCmd::Status => {
            let sock = usbwriter::writer_socket_path();
            if let ipc::AskResult::Reply(rep) = ipc::ask(&sock, "STATUS", Duration::from_secs(2)) {
                println!("{rep}");
                return cli::OK;
            }
            let mut st = Map::new();
            st.insert("running".into(), json!(false));
            st.insert("visible".into(), json!(false));
            for (k, v) in theme::status_fields(ThemeTarget::Apps) {
                st.insert(k, v);
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&Value::Object(st)).unwrap_or_else(|_| "{}".into())
            );
            cli::OK
        }
        WriterCliCmd::Gui {
            image,
            to_disk,
            standalone,
            theme_override,
            shot_path,
            shot_modal,
        } => usbwriter::run_usbwriter_gui(usbwriter::WriterLaunchOpts {
            image,
            to_disk,
            standalone,
            theme_override,
            shot_path,
            shot_modal,
        }),
    }
}

fn run_plan_cli(rest: &[String]) -> i32 {
    let js = rest.iter().any(|a| a == "--json");
    let clean: Vec<&String> = rest.iter().filter(|a| a.as_str() != "--json").collect();
    if clean.len() < 2 {
        eprintln!("thanksos-diskmgmt: --plan ACTION DISK-OR-VOLUME [key=value ...] [--json]");
        return cli::USAGE;
    }
    let action = clean[0].as_str();
    let target = clean[1].as_str();
    if !is_known_action(action) {
        eprintln!("thanksos-diskmgmt: unknown action {action:?}");
        return cli::USAGE;
    }
    let mut params = HashMap::new();
    for kv in &clean[2..] {
        let Some((k, v)) = kv.split_once('=') else {
            eprintln!("thanksos-diskmgmt: --plan options are key=value, not {kv:?}");
            return cli::USAGE;
        };
        params.insert(k.to_string(), v.to_string());
    }
    let src = Source::from_env();
    let lay = match Layout::scan(&src, false) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("thanksos-diskmgmt: could not read disks: {e}");
            return cli::REFUSED;
        }
    };
    match make_plan(&lay, action, target, &params) {
        Ok(p) => {
            if js {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&p.as_json()).unwrap_or_else(|_| "{}".into())
                );
            } else {
                println!("{}", p.plan_text());
            }
            cli::OK
        }
        Err(reason) => {
            if js {
                let tier = lay
                    .find(target)
                    .or_else(|| lay.item(target))
                    .map(|it| tier_of(&lay, &it, action).as_str().to_string());
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "action": action,
                        "target": target,
                        "allowed": false,
                        "tier": tier,
                        "reason": reason,
                        "refused": reason,
                    }))
                    .unwrap_or_else(|_| "{}".into())
                );
            } else {
                println!("Refused: {reason}");
            }
            cli::REFUSED
        }
    }
}

fn run_ntfs_state_cli(rest: &[String]) -> i32 {
    let js = rest.iter().any(|a| a == "--json");
    let clean: Vec<&str> = rest
        .iter()
        .filter(|a| a.as_str() != "--json")
        .map(|s| s.as_str())
        .collect();
    if clean.is_empty() {
        eprintln!("thanksos-diskmgmt: --ntfs-state DRIVE [--json]");
        return cli::USAGE;
    }
    let target = clean.join(" ");
    let src = Source::from_env();
    let lay = match Layout::scan(&src, false) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("thanksos-diskmgmt: could not read the disks: {e}");
            return cli::REFUSED;
        }
    };
    let Some(out) = ntfs_fstab::explorer_hook(&lay, &target) else {
        if js {
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({"target": target, "error": "no such volume"}))
                    .unwrap_or_else(|_| "{}".into())
            );
        } else {
            eprintln!("thanksos-diskmgmt: {target} is not a volume");
        }
        return cli::REFUSED;
    };
    if js {
        println!(
            "{}",
            serde_json::to_string_pretty(&out).unwrap_or_else(|_| "{}".into())
        );
    } else {
        let name = out["name"].as_str().unwrap_or("");
        let dev = out["device"].as_str().unwrap_or("");
        let state = out["state"].as_str().unwrap_or("unknown");
        let ro = if out["read_only"].as_bool().unwrap_or(false) {
            " - read-only"
        } else {
            ""
        };
        println!("{name} ({dev}): {state}{ro}");
        for k in ["message", "how_to", "error"] {
            if let Some(s) = out[k].as_str() {
                if !s.is_empty() {
                    println!("{s}");
                }
            }
        }
    }
    cli::OK
}

fn run_ntfs_driver_cli(rest: &[String]) -> i32 {
    if !(rest.is_empty() || (rest.len() == 1 && rest[0] == "--json")) {
        eprintln!("thanksos-diskmgmt: --ntfs-driver takes only --json");
        return cli::USAGE;
    }
    let info = ntfs_fstab::driver_info();
    if !rest.is_empty() {
        println!(
            "{}",
            serde_json::to_string_pretty(&info.as_json()).unwrap_or_else(|_| "{}".into())
        );
    } else {
        println!(
            "NTFS volumes mount with {}{} ({}).",
            info.driver,
            if info.ntfs3g {
                ""
            } else {
                "; ntfs-3g is not installed"
            },
            info.file
        );
    }
    cli::OK
}

fn parse_xid(raw: &str) -> Result<u32, String> {
    let s = raw.trim();
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).map_err(|_| format!("invalid window id {raw:?}"))
    } else {
        s.parse::<u32>()
            .map_err(|_| format!("invalid window id {raw:?}"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragMode {
    None,
    Splitter,
    VolCol { col: usize, start_x: i32, start_w: i32 },
    DiskCol { col: usize, start_x: i32, start_w: i32 },
    VolScroll { grab_offset: i32 },
    DiskScroll { grab_offset: i32 },
    MapScroll { grab_offset: i32 },
}

pub fn __thanksos_applet_main() -> std::process::ExitCode {
    __thanksos_orig_main();
    std::process::ExitCode::SUCCESS
}

fn __thanksos_orig_main() {
    shm_surface::configure_glibc_allocator();
    i18n::reload_active_locale();
    let argv0 = env::args().next().unwrap_or_default();
    let args: Vec<String> = env::args().skip(1).collect();

    // Direct `argv[0] == thanksos-usbwriter` invocation
    if is_usbwriter_argv0(&argv0) {
        match parse_writer_args(&args) {
            Ok(cmd) => std::process::exit(dispatch_usbwriter_cli(cmd)),
            Err(e) => {
                eprintln!("{}: {e}", usbwriter::WRITER_APP);
                std::process::exit(cli::USAGE);
            }
        }
    }

    if args.first().map(|s| s.as_str()) == Some("--help")
        || args.first().map(|s| s.as_str()) == Some("-h")
    {
        println!("{}", help_text());
        std::process::exit(cli::OK);
    }

    let keys = build_keys();
    let sock = socket_path();
    let cfg = state_file();

    if let Some(first) = args.first() {
        if cli::HOOKS.contains(&first.as_str()) || first == "--version" || first == "-V" {
            let mut out = io::stdout();
            let mut err = io::stderr();
            if let Some(rc) = cli::run_hooks(
                &args,
                APP,
                &keys,
                Some(&sock),
                &cfg,
                true,
                stopped_state,
                || ipc::lock_pid(APP),
                &mut out,
                &mut err,
            ) {
                std::process::exit(rc);
            }
        }
        if first == "--list" {
            let rest = &args[1..];
            if !(rest.is_empty() || (rest.len() == 1 && rest[0] == "--json")) {
                eprintln!("thanksos-diskmgmt: --list takes only --json");
                std::process::exit(cli::USAGE);
            }
            let src = Source::from_env();
            match Layout::scan(&src, true) {
                Ok(lay) => {
                    if rest.len() == 1 {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&lay.as_json())
                                .unwrap_or_else(|_| "{}".into())
                        );
                    } else {
                        println!("{}", lay.text_list());
                    }
                    std::process::exit(cli::OK);
                }
                Err(e) => {
                    eprintln!("thanksos-diskmgmt: could not read the disks: {e}");
                    std::process::exit(cli::REFUSED);
                }
            }
        }
        if first == "--plan" {
            std::process::exit(run_plan_cli(&args[1..]));
        }
        if first == "--ntfs-state" {
            std::process::exit(run_ntfs_state_cli(&args[1..]));
        }
        if first == "--ntfs-driver" {
            std::process::exit(run_ntfs_driver_cli(&args[1..]));
        }
        if first == "--image-info" {
            std::process::exit(run_image_info_cli(&args[1..]));
        }
        if first == "--targets" {
            std::process::exit(run_targets_cli(&args[1..]));
        }
        if first == "--write" {
            std::process::exit(run_write_dry_run_cli(&args[1..]));
        }
        if first == "--quit" {
            let _ = ipc::ask(&sock, "QUIT", Duration::from_secs(3));
            std::process::exit(cli::OK);
        }
    }

    let opts = match parse_gui_entry(&argv0, &args) {
        Ok(ParsedEntry::UsbWriter(cmd)) => {
            std::process::exit(dispatch_usbwriter_cli(cmd));
        }
        Ok(ParsedEntry::DiskMgmt(opts)) => opts,
        Err(e) => {
            eprintln!("thanksos-diskmgmt: {e}");
            std::process::exit(cli::USAGE);
        }
    };

    // Single-instance handover unless standalone / embedded / shot / format-only / wipe-only
    let use_single_instance = !opts.standalone
        && opts.embed_into.is_none()
        && opts.shot_path.is_none()
        && opts.format_target.is_none()
        && opts.wipe_target.is_none();

    if use_single_instance {
        let msg = if let Some(ref t) = opts.properties_target {
            format!("PROPERTIES\t{t}")
        } else {
            "SHOW".to_string()
        };
        if let ipc::AskResult::Reply(rep) = ipc::ask(&sock, &msg, Duration::from_secs(3)) {
            if let Some(err_msg) = rep.strip_prefix("ERR ") {
                eprintln!("thanksos-diskmgmt: {err_msg}");
                std::process::exit(cli::REFUSED);
            }
            std::process::exit(cli::OK);
        }
    }

    let _lock = if use_single_instance {
        match ipc::InstanceLock::acquire_app(APP) {
            Ok(Some(l)) => Some(l),
            Ok(None) => {
                let msg = if let Some(ref t) = opts.properties_target {
                    format!("PROPERTIES\t{t}")
                } else {
                    "SHOW".to_string()
                };
                if ipc::hand_over(&sock, &msg, Duration::from_secs(5), Duration::from_secs(3)).is_some() {
                    std::process::exit(cli::OK);
                }
                std::process::exit(cli::REFUSED);
            }
            Err(_) => None,
        }
    } else {
        None
    };

    unsafe {
        libc::signal(libc::SIGINT, on_stop as *const () as usize);
        libc::signal(libc::SIGTERM, on_stop as *const () as usize);
    }

    std::process::exit(run_gui(opts, &sock, &keys));
}

fn run_gui(opts: LaunchOpts, sock: &Path, keys: &KeyTable) -> i32 {
    i18n::reload_active_locale();
    let (conn, screen_num) = match x11rb::connect(None) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("thanksos-diskmgmt: cannot open X11 display: {e}");
            return cli::REFUSED;
        }
    };
    let screen = &conn.setup().roots[screen_num];
    let depth = screen.root_depth;
    let geom_store = WindowGeomStore::for_app(APP).ok();
    let fallback_scale = detect_scale_strict(Some(&conn), screen_num);
    let place_hint = if opts.embed_into.is_none() {
        geom_store
            .as_ref()
            .and_then(|s| s.load("main", fallback_scale))
            .map(|g| (g.x + g.w as i32 / 2, g.y + g.h as i32 / 2))
    } else {
        None
    };
    let mut scale = WindowScale::guess(&conn, screen_num, place_hint);

    let (mut theme_snap, mut pal) = load_palette(opts.theme_override);
    let mut text = match TextEngine::new(None) {
        Some(mut t) => {
            t.set_mode(text_mode_for(theme_snap.font_smoothing));
            t
        }
        None => {
            eprintln!("thanksos-diskmgmt: failed to initialize FreeType text engine");
            return cli::REFUSED;
        }
    };
    let mut icon_loader = IconLoader::new();
    let pkeys = PhysicalKeys::from_connection(&conn);
    let mut cursors = CursorManager::new(&conn, screen_num, scale);
    let mut clip = ClipboardManager::new(&conn).ok();

    // Load initial disk layout
    let src = Source::from_env();
    let mut lay = match Layout::scan(&src, true) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("thanksos-diskmgmt: reading disks failed: {e}");
            return cli::REFUSED;
        }
    };
    let mut scans: u64 = 1;

    // Load saved view state & window geometry
    let saved_state = config::read(&state_file());
    let mut ui = UiState {
        embedded: opts.embed_into.is_some(),
        ..Default::default()
    };
    if let Some(t) = saved_state
        .get("top")
        .and_then(Value::as_str)
        .and_then(PaneView::from_str_opt)
    {
        if t != PaneView::Hidden {
            ui.top_view = t;
        }
    }
    if let Some(b) = saved_state
        .get("bottom")
        .and_then(Value::as_str)
        .and_then(PaneView::from_str_opt)
    {
        if b != ui.top_view {
            ui.bottom_view = b;
        }
    }
    if let Some(arr) = saved_state.get("split").and_then(Value::as_array) {
        if arr.len() == 2 {
            let a = arr[0].as_f64().unwrap_or(0.0);
            let b = arr[1].as_f64().unwrap_or(0.0);
            if a > 0.0 && b > 0.0 {
                ui.split_ratio = (a / (a + b)) as f32;
            }
        }
    }

    // Default initial selection: explicit `--select` or first row of sorted Volume List
    if let Some(ref want) = opts.select_id {
        if let Some(it) = lay.item(want).or_else(|| lay.find(want)) {
            ui.selected = Some(it.id().to_string());
        }
    }
    if ui.selected.is_none() {
        let sorted = sorted_volumes(&lay, ui.vol_sort_col, ui.vol_sort_asc);
        if let Some(first) = sorted.first() {
            ui.selected = Some(first.id.clone());
        }
    }

    // Window geometry (fits cleanly on 1366x768@100%, 1920x1080@150%, 3840x2160@200%)
    let default_w = px(940, scale) as u32;
    let default_h = px(640, scale) as u32;
    let min_w = px(560, scale) as u32;
    let min_h = px(360, scale) as u32;

    let (init_x, init_y, init_w, init_h) = if let Some(slot_xid) = opts.embed_into {
        let (sw, sh) = conn
            .get_geometry(slot_xid)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|g| (g.width as u32, g.height as u32))
            .unwrap_or((default_w, default_h));
        (0, 0, sw.max(100), sh.max(100))
    } else {
        let g = geom_store
            .as_ref()
            .and_then(|s| s.load("main", scale))
            .unwrap_or_else(|| SavedGeom::new(100, 80, default_w, default_h, false, scale));
        window_geom::clamp_client_to_workarea(&conn, screen_num, g.x, g.y, g.w, g.h, min_w, min_h)
    };

    let zwin = match window_geom::create_zero_flicker_window(
        &conn,
        screen_num,
        init_x,
        init_y,
        init_w,
        init_h,
        min_w,
        min_h,
        None,
        EventMask::EXPOSURE
            | EventMask::STRUCTURE_NOTIFY
            | EventMask::KEY_PRESS
            | EventMask::BUTTON_PRESS
            | EventMask::BUTTON_RELEASE
            | EventMask::POINTER_MOTION
            | EventMask::FOCUS_CHANGE
            | EventMask::LEAVE_WINDOW,
    ) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("thanksos-diskmgmt: failed to create X11 window: {e}");
            return cli::REFUSED;
        }
    };

    window_geom::set_window_title(&conn, zwin.window, i18n::tr(TITLE));
    window_geom::set_wm_class(&conn, zwin.window, APP, APP);
    let mut win_scale = WindowScale::attach(&conn, zwin.root, zwin.window, scale);

    if let Some(slot_xid) = opts.embed_into {
        let _ = conn.reparent_window(zwin.window, slot_xid, 0, 0);
        let _ = conn.configure_window(
            zwin.window,
            &ConfigureWindowAux::new().x(0).y(0).width(init_w).height(init_h),
        );
    }

    let mut cur_w = init_w;
    let mut cur_h = init_h;
    let mut surf = ShmSurface::new(&conn);
    surf.ensure_size(&conn, cur_w, cur_h);

    // Pre-map first paint (zero flash on uncomposited 160 Hz X11!)
    let mut hits = render_main_window(&mut surf, &mut text, &lay, &mut ui, scale, &pal);

    // Optional offline/headless `--shot PATH` fast path
    if let Some(ref shot_path) = opts.shot_path {
        if let Some(parent) = shot_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = surf.save_png(shot_path);
        cursors.release(&conn);
        surf.release(&conn);
        let _ = conn.destroy_window(zwin.window);
        let _ = conn.free_gc(zwin.gc);
        let _ = conn.flush();
        return cli::OK;
    }

    let _ = conn.map_window(zwin.window);
    let _ = surf.present(&conn, zwin.window, zwin.gc, depth);
    let _ = conn.sync();
    let mut painted = true;

    // Bind IPC socket (unless embedded)
    let mut server = if opts.embed_into.is_none() {
        LineServer::bind(sock).ok().flatten()
    } else {
        None
    };

    // Computer Management `--embed-into` stdin/stdout protocol
    let wake = WakePipe::new();
    let embed_rx: Option<mpsc::Receiver<String>> = if opts.embed_into.is_some() {
        // Standard `proto: 1` handshake (wid + pid) so Computer Management adopts our window.
        let _ = cli::write_embed_hello(&mut io::stdout(), zwin.window, APP, EMBED_CAPS);
        let (tx, rx) = mpsc::channel();
        let embed_waker = wake.as_ref().map(WakePipe::waker);
        thread::spawn(move || {
            let stdin = io::stdin();
            for line in BufReader::new(stdin.lock()).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
                if let Some(w) = &embed_waker {
                    w.wake();
                }
            }
        });
        Some(rx)
    } else {
        None
    };

    // Handle immediate `--properties` or `--format` CLI targets
    if let Some(ref target) = opts.properties_target {
        if let Some(it) = lay.find(target).or_else(|| lay.item(target)) {
            let id = it.id().to_string();
            ui.selected = Some(id.clone());
            hits = render_main_window(&mut surf, &mut text, &lay, &mut ui, scale, &pal);
            let _ = surf.present(&conn, zwin.window, zwin.gc, depth);
            let _ = conn.flush();
            open_properties_for(
                &conn,
                screen_num,
                zwin.window,
                depth,
                &mut surf,
                &mut text,
                &mut lay,
                &mut ui,
                &id,
                scale,
                &pal,
                &mut hits,
            );
        }
    }
    if let Some(ref target) = opts.format_target {
        if let Some(it) = lay.find(target).or_else(|| lay.item(target)) {
            let id = it.id().to_string();
            run_user_action(
                &conn,
                screen_num,
                zwin.window,
                depth,
                &mut surf,
                &mut text,
                &mut lay,
                &mut ui,
                "format",
                &id,
                scale,
                &pal,
                &mut hits,
            );
        }
        cursors.release(&conn);
        surf.release(&conn);
        let _ = conn.destroy_window(zwin.window);
        let _ = conn.free_gc(zwin.gc);
        return cli::OK;
    }
    if let Some(ref target) = opts.wipe_target {
        if let Some(it) = lay.find(target).or_else(|| lay.item(target)) {
            let id = it.id().to_string();
            run_user_action(
                &conn,
                screen_num,
                zwin.window,
                depth,
                &mut surf,
                &mut text,
                &mut lay,
                &mut ui,
                "wipe",
                &id,
                scale,
                &pal,
                &mut hits,
            );
        }
        cursors.release(&conn);
        surf.release(&conn);
        let _ = conn.destroy_window(zwin.window);
        let _ = conn.free_gc(zwin.gc);
        return cli::OK;
    }

    let mut drag = DragMode::None;
    let mut last_click_time = Instant::now() - Duration::from_secs(10);
    let mut last_click_id: Option<String> = None;
    let mut status_clear_at: Option<Instant> = None;
    let mut last_theme_check = Instant::now();
    let mut last_mount_sig = fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    let mut last_mount_check = Instant::now();
    let hotplug_mon = if src.lsblk_cmd.is_none() {
        ntfs_fstab::UdevHotplugMonitor::start(wake.as_ref().map(WakePipe::waker))
    } else {
        None
    };
    let mut hotplug_rescan_at: Option<Instant> = None;
    let mut last_action_json: Value = Value::Null;
    let mut quit_requested = false;

    while !STOP.load(Ordering::SeqCst) && !quit_requested {
        // Build poll fds: X11 + IPC listener + IPC clients
        let x11_fd = conn.stream().as_raw_fd();
        let mut pfds = vec![libc::pollfd {
            fd: x11_fd,
            events: libc::POLLIN,
            revents: 0,
        }];
        if let Some(ref wp) = wake {
            pfds.push(libc::pollfd {
                fd: wp.read_fd(),
                events: libc::POLLIN,
                revents: 0,
            });
        }
        let ipc_first = pfds.len();
        if let Some(ref srv) = server {
            pfds.push(libc::pollfd {
                fd: srv.listener_fd(),
                events: libc::POLLIN,
                revents: 0,
            });
            for cfd in srv.client_fds() {
                pfds.push(libc::pollfd {
                    fd: cfd,
                    events: libc::POLLIN,
                    revents: 0,
                });
            }
        }
        // Without a wake pipe the background channels can only be noticed by polling.
        let base_ms = if wake.is_none() && (embed_rx.is_some() || hotplug_mon.is_some()) {
            250
        } else {
            IDLE_POLL_MS
        };
        let timeout_ms = main_poll_timeout_ms(
            Instant::now(),
            base_ms,
            [status_clear_at, hotplug_rescan_at],
        );
        unsafe {
            libc::poll(pfds.as_mut_ptr(), pfds.len() as libc::nfds_t, timeout_ms);
        }
        if let Some(ref wp) = wake {
            wp.drain();
        }
        // Service IPC only when the listener / a client is readable, or while clients are
        // connected (so the server can still time out a silent client).
        let ipc_ready =
            pfds.len() > ipc_first + 1 || pfds[ipc_first..].iter().any(|p| p.revents != 0);

        let mut need_repaint = false;

        // Clear transient status bar messages
        if let Some(deadline) = status_clear_at {
            if Instant::now() >= deadline {
                status_clear_at = None;
                ui.status_msg.clear();
                need_repaint = true;
            }
        }

        // Watch theme.json / fonts.json live (~1 Hz)
        if last_theme_check.elapsed() >= Duration::from_millis(800) {
            last_theme_check = Instant::now();
            let (new_snap, new_pal) = load_palette(opts.theme_override);
            if new_snap != theme_snap {
                theme_snap = new_snap;
                pal = new_pal;
                text.set_mode(text_mode_for(theme_snap.font_smoothing));
                need_repaint = true;
            }
        }

        // Live hotplug events from `udevadm monitor --udev --subsystem-match=block` (debounced 400ms)
        if let Some(ref mon) = hotplug_mon {
            if mon.drain_triggered() {
                hotplug_rescan_at = Some(Instant::now() + Duration::from_millis(400));
            }
        }
        if let Some(due) = hotplug_rescan_at {
            if Instant::now() >= due {
                hotplug_rescan_at = None;
                if let Ok(new_lay) = Layout::scan(&src, true) {
                    if new_lay.snapshot_key() != lay.snapshot_key() {
                        lay = new_lay;
                        scans += 1;
                        need_repaint = true;
                    }
                }
            }
        }

        // Watch mount table changes (~1.5 Hz, skip if stand-in lsblk fixture)
        if src.lsblk_cmd.is_none() && last_mount_check.elapsed() >= Duration::from_millis(1500) {
            last_mount_check = Instant::now();
            let cur_mi = fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
            if cur_mi != last_mount_sig {
                last_mount_sig = cur_mi;
                if let Ok(new_lay) = Layout::scan(&src, true) {
                    if new_lay.snapshot_key() != lay.snapshot_key() {
                        lay = new_lay;
                        scans += 1;
                        need_repaint = true;
                    }
                }
            }
        }

        // Handle Computer Management embed stdin wire
        if let Some(ref rx) = embed_rx {
            while let Ok(line) = rx.try_recv() {
                let cmd = line.trim();
                if cmd == "PING" {
                    println!("R OK");
                } else if cmd == "STATUS" {
                    let st = build_running_status(&lay, &ui, scans, painted, &theme_snap, &last_action_json);
                    println!("R {}", serde_json::to_string(&Value::Object(st)).unwrap_or_else(|_| "{}".into()));
                } else if cmd.starts_with("@MENUS") {
                    let menus = json!([
                        {"title": i18n::tr("&File")},
                        {"title": i18n::tr("&Action")},
                        {"title": i18n::tr("&View")},
                        {"title": i18n::tr("&Help")}
                    ]);
                    println!("MENUS {menus}");
                } else if cmd == "QUIT" {
                    println!("R OK");
                    quit_requested = true;
                } else {
                    println!("R ERR unknown");
                }
                let _ = io::stdout().flush();
            }
        }

        // Handle IPC Unix socket commands
        let mut pending_props: Option<String> = None;
        let mut pending_refresh = false;
        let mut pending_raise = false;
        if let Some(srv) = server.as_mut().filter(|_| ipc_ready) {
            srv.poll_once(|line, _pid| {
                if let Some(rep) = cli::serve_hook(
                    line,
                    keys,
                    Map::new,
                    |_key, _val| Ok(()),
                    || build_running_status(&lay, &ui, scans, painted, &theme_snap, &last_action_json),
                ) {
                    return Some(rep);
                }
                if line == "DO refresh" || line.starts_with("DO refresh ") {
                    pending_refresh = true;
                    return Some("OK".into());
                }
                if line == "SHOW" {
                    pending_raise = true;
                    return Some("OK".into());
                }
                if let Some(arg) = line.strip_prefix("PROPERTIES\t") {
                    pending_raise = true;
                    pending_props = Some(arg.to_string());
                    return Some("OK".into());
                }
                if line == "PING" {
                    return Some("PONG".into());
                }
                if line == "QUIT" {
                    quit_requested = true;
                    return Some("OK".into());
                }
                None
            });
        }
        if pending_raise {
            window_geom::raise_and_activate(&conn, screen.root, zwin.window);
        }
        if pending_refresh {
            if let Ok(new_lay) = Layout::scan(&src, true) {
                lay = new_lay;
                scans += 1;
                ui.status_msg = i18n::tr("Refreshed").into();
                status_clear_at = Some(Instant::now() + Duration::from_millis(600));
                need_repaint = true;
            }
        }
        if let Some(ref arg) = pending_props {
            if let Some(it) = lay.find(arg).or_else(|| lay.item(arg)) {
                let id = it.id().to_string();
                ui.selected = Some(id.clone());
                hits = render_main_window(&mut surf, &mut text, &lay, &mut ui, scale, &pal);
                let _ = surf.present(&conn, zwin.window, zwin.gc, depth);
                let _ = conn.flush();
                open_properties_for(
                    &conn,
                    screen_num,
                    zwin.window,
                    depth,
                    &mut surf,
                    &mut text,
                    &mut lay,
                    &mut ui,
                    &id,
                    scale,
                    &pal,
                    &mut hits,
                );
                need_repaint = true;
            }
        }

        // Drain X11 events (coalescing MotionNotify for zero flicker)
        let mut last_motion: Option<(i32, i32)> = None;
        while let Ok(Some(ev)) = conn.poll_for_event() {
            if let Some(ch) = win_scale.on_event(&conn, &ev) {
                let ratio = if ch.old > 0.0 { ch.new / ch.old } else { 1.0 };
                scale = ch.new;
                icon_loader.clear();
                cursors.release(&conn);
                cursors = CursorManager::new(&conn, screen_num, scale);
                if opts.embed_into.is_none() {
                    let min_w = px(560, scale) as u32;
                    let min_h = px(360, scale) as u32;
                    let mut hints = [0u32; 18];
                    hints[0] = 1 << 4; // PMinSize
                    hints[5] = min_w;
                    hints[6] = min_h;
                    let _ = conn.change_property32(
                        PropMode::REPLACE,
                        zwin.window,
                        AtomEnum::WM_NORMAL_HINTS,
                        AtomEnum::WM_SIZE_HINTS,
                        &hints,
                    );
                }
                ui.vol_scroll_y = ((ui.vol_scroll_y as f32) * ratio).round().max(0.0) as i32;
                ui.disk_scroll_y = ((ui.disk_scroll_y as f32) * ratio).round().max(0.0) as i32;
                ui.map_scroll_y = ((ui.map_scroll_y as f32) * ratio).round().max(0.0) as i32;
                ui.dragging_scroll = None;
                ui.hover_menu = None;
                ui.hover_tool = None;
                ui.hover_splitter = false;
                ui.hover_vol_col_sep = None;
                ui.hover_disk_col_sep = None;
                ui.hover_vol_row = None;
                ui.hover_disk_row = None;
                ui.hover_map_item = None;
                ui.hover_scroll = None;
                drag = DragMode::None;
                need_repaint = true;
            }
            match ev {
                Event::Expose(e) if e.window == zwin.window && e.count == 0 => {
                    need_repaint = true;
                }
                Event::ConfigureNotify(c) if c.window == zwin.window => {
                    let nw = (c.width as u32).max(1);
                    let nh = (c.height as u32).max(1);
                    if nw != cur_w || nh != cur_h {
                        cur_w = nw;
                        cur_h = nh;
                        surf.ensure_size(&conn, cur_w, cur_h);
                        need_repaint = true;
                    }
                }
                Event::FocusIn(f) if f.event == zwin.window => {
                    ui.window_focused = true;
                    need_repaint = true;
                }
                Event::FocusOut(f) if f.event == zwin.window => {
                    ui.window_focused = false;
                    need_repaint = true;
                }
                Event::LeaveNotify(l) if l.event == zwin.window => {
                    if ui.hover_menu.is_some()
                        || ui.hover_tool.is_some()
                        || ui.hover_splitter
                        || ui.hover_vol_col_sep.is_some()
                        || ui.hover_disk_col_sep.is_some()
                        || ui.hover_vol_row.is_some()
                        || ui.hover_disk_row.is_some()
                        || ui.hover_map_item.is_some()
                        || ui.hover_scroll.is_some()
                    {
                        ui.hover_menu = None;
                        ui.hover_tool = None;
                        ui.hover_splitter = false;
                        ui.hover_vol_col_sep = None;
                        ui.hover_disk_col_sep = None;
                        ui.hover_vol_row = None;
                        ui.hover_disk_row = None;
                        ui.hover_map_item = None;
                        ui.hover_scroll = None;
                        need_repaint = true;
                    }
                }
                Event::ClientMessage(cm) if cm.window == zwin.window => {
                    if cm.data.as_data32()[0] == zwin.wm_delete_window {
                        quit_requested = true;
                    }
                }
                Event::SelectionRequest(req) => {
                    if let Some(ref mut cl) = clip {
                        cl.handle_selection_request(&conn, &req);
                    }
                }
                Event::SelectionClear(ev) => {
                    if let Some(ref mut cl) = clip {
                        cl.handle_selection_clear(&ev);
                    }
                }
                Event::MotionNotify(m) if m.event == zwin.window => {
                    last_motion = Some((m.event_x as i32, m.event_y as i32));
                }
                Event::ButtonPress(b) if b.event == zwin.window => {
                    let x = b.event_x as i32;
                    let y = b.event_y as i32;

                    // Smooth unthrottled 3x wheel scrolling (buttons 4/5)
                    if b.detail == 4 || b.detail == 5 {
                        let step = if b.detail == 4 {
                            -px(54, scale)
                        } else {
                            px(54, scale)
                        };
                        if hits.top_pane_rect.contains(x, y) {
                            let v = ui.top_view;
                            apply_pane_scroll(&mut ui, v, step, &hits);
                            need_repaint = true;
                        } else if hits.bottom_pane_rect.contains(x, y) {
                            let v = ui.bottom_view;
                            apply_pane_scroll(&mut ui, v, step, &hits);
                            need_repaint = true;
                        }
                        continue;
                    }

                    let target = hits.hit_test(x, y);
                    if b.detail == 1 {
                        match target {
                            HitTarget::MenuBarItem(idx) => {
                                open_menubar_cascade(
                                    &conn,
                                    screen_num,
                                    zwin.window,
                                    depth,
                                    &mut surf,
                                    &mut text,
                                    &mut icon_loader,
                                    &mut lay,
                                    &mut ui,
                                    idx,
                                    scale,
                                    &pal,
                                    &mut hits,
                                    &mut scans,
                                    &src,
                                    &mut status_clear_at,
                                    &mut last_action_json,
                                    &mut quit_requested,
                                );
                                need_repaint = true;
                            }
                            HitTarget::ToolButton(tid) => {
                                let tb_info = hits
                                    .tool_hit(tid)
                                    .map(|t| (t.enabled, t.tooltip.clone()));
                                if let Some((false, tip)) = tb_info {
                                    if let Some(msg) = tip {
                                        ui.status_msg = msg;
                                        status_clear_at =
                                            Some(Instant::now() + Duration::from_secs(3));
                                        need_repaint = true;
                                    }
                                } else {
                                    // Arm on press; dispatch toolbar command only on matching ButtonRelease.
                                    ui.pressed_tool = Some(tid);
                                    need_repaint = true;
                                }
                            }
                            HitTarget::Splitter => {
                                drag = DragMode::Splitter;
                                ui.dragging_splitter = true;
                                need_repaint = true;
                            }
                            HitTarget::VolColResize(col) => {
                                let sw = ui.vol_col_widths.get(col).copied().unwrap_or(80);
                                drag = DragMode::VolCol {
                                    col,
                                    start_x: x,
                                    start_w: sw,
                                };
                            }
                            HitTarget::DiskColResize(col) => {
                                let sw = ui.disk_col_widths.get(col).copied().unwrap_or(85);
                                drag = DragMode::DiskCol {
                                    col,
                                    start_x: x,
                                    start_w: sw,
                                };
                            }
                            HitTarget::VolHeaderCol(col) => {
                                if ui.vol_sort_col == col {
                                    ui.vol_sort_asc = !ui.vol_sort_asc;
                                } else {
                                    ui.vol_sort_col = col;
                                    ui.vol_sort_asc = true;
                                }
                                need_repaint = true;
                            }
                            HitTarget::DiskHeaderCol(col) => {
                                if ui.disk_sort_col == col {
                                    ui.disk_sort_asc = !ui.disk_sort_asc;
                                } else {
                                    ui.disk_sort_col = col;
                                    ui.disk_sort_asc = true;
                                }
                                need_repaint = true;
                            }
                            HitTarget::VolRow(id) => {
                                ui.focus_pane = if ui.top_view == PaneView::Volumes {
                                    FocusPane::Top
                                } else {
                                    FocusPane::Bottom
                                };
                                ui.reveal_skip_pane = Some(ui.focus_pane);
                                ui.show_focus_rect = false;
                                let is_dbl = last_click_id.as_deref() == Some(id.as_str())
                                    && last_click_time.elapsed() <= Duration::from_millis(400);
                                ui.selected = Some(id.clone());
                                last_click_id = Some(id.clone());
                                last_click_time = Instant::now();
                                need_repaint = true;
                                if is_dbl {
                                    hits = render_main_window(&mut surf, &mut text, &lay, &mut ui, scale, &pal);
                                    let _ = surf.present(&conn, zwin.window, zwin.gc, depth);
                                    let _ = conn.flush();
                                    open_properties_for(
                                        &conn,
                                        screen_num,
                                        zwin.window,
                                        depth,
                                        &mut surf,
                                        &mut text,
                                        &mut lay,
                                        &mut ui,
                                        &id,
                                        scale,
                                        &pal,
                                        &mut hits,
                                    );
                                }
                            }
                            HitTarget::DiskRow(id) => {
                                ui.focus_pane = if ui.top_view == PaneView::Disks {
                                    FocusPane::Top
                                } else {
                                    FocusPane::Bottom
                                };
                                ui.reveal_skip_pane = Some(ui.focus_pane);
                                ui.show_focus_rect = false;
                                let is_dbl = last_click_id.as_deref() == Some(id.as_str())
                                    && last_click_time.elapsed() <= Duration::from_millis(400);
                                ui.selected = Some(id.clone());
                                last_click_id = Some(id.clone());
                                last_click_time = Instant::now();
                                need_repaint = true;
                                if is_dbl {
                                    hits = render_main_window(&mut surf, &mut text, &lay, &mut ui, scale, &pal);
                                    let _ = surf.present(&conn, zwin.window, zwin.gc, depth);
                                    let _ = conn.flush();
                                    open_properties_for(
                                        &conn,
                                        screen_num,
                                        zwin.window,
                                        depth,
                                        &mut surf,
                                        &mut text,
                                        &mut lay,
                                        &mut ui,
                                        &id,
                                        scale,
                                        &pal,
                                        &mut hits,
                                    );
                                }
                            }
                            HitTarget::MapItem(id) => {
                                ui.focus_pane = if ui.top_view == PaneView::Graph {
                                    FocusPane::Top
                                } else {
                                    FocusPane::Bottom
                                };
                                ui.reveal_skip_pane = Some(ui.focus_pane);
                                ui.show_focus_rect = true;
                                let is_dbl = last_click_id.as_deref() == Some(id.as_str())
                                    && last_click_time.elapsed() <= Duration::from_millis(400);
                                ui.selected = Some(id.clone());
                                last_click_id = Some(id.clone());
                                last_click_time = Instant::now();
                                need_repaint = true;
                                if is_dbl {
                                    hits = render_main_window(&mut surf, &mut text, &lay, &mut ui, scale, &pal);
                                    let _ = surf.present(&conn, zwin.window, zwin.gc, depth);
                                    let _ = conn.flush();
                                    open_properties_for(
                                        &conn,
                                        screen_num,
                                        zwin.window,
                                        depth,
                                        &mut surf,
                                        &mut text,
                                        &mut lay,
                                        &mut ui,
                                        &id,
                                        scale,
                                        &pal,
                                        &mut hits,
                                    );
                                }
                            }
                            HitTarget::VolVScrollThumb | HitTarget::VolVScrollTrack => {
                                if let Some(sb) = hits.vol_vscroll {
                                    if let Some((grab_offset, jumped)) = sb.on_press(x, y) {
                                        if let Some(ns) = jumped {
                                            ui.vol_scroll_y = ns;
                                        }
                                        drag = DragMode::VolScroll { grab_offset };
                                        ui.dragging_scroll = Some(ScrollPane::Vol);
                                        need_repaint = true;
                                    }
                                }
                            }
                            HitTarget::DiskVScrollThumb | HitTarget::DiskVScrollTrack => {
                                if let Some(sb) = hits.disk_vscroll {
                                    if let Some((grab_offset, jumped)) = sb.on_press(x, y) {
                                        if let Some(ns) = jumped {
                                            ui.disk_scroll_y = ns;
                                        }
                                        drag = DragMode::DiskScroll { grab_offset };
                                        ui.dragging_scroll = Some(ScrollPane::Disk);
                                        need_repaint = true;
                                    }
                                }
                            }
                            HitTarget::MapVScrollThumb | HitTarget::MapVScrollTrack => {
                                if let Some(sb) = hits.map_vscroll {
                                    if let Some((grab_offset, jumped)) = sb.on_press(x, y) {
                                        if let Some(ns) = jumped {
                                            ui.map_scroll_y = ns;
                                        }
                                        drag = DragMode::MapScroll { grab_offset };
                                        ui.dragging_scroll = Some(ScrollPane::Map);
                                        need_repaint = true;
                                    }
                                }
                            }
                            HitTarget::None => {}
                        }
                    } else if b.detail == 3 {
                        // Right-click context menu!
                        let rc_pane = click_pane(&ui, &target);
                        match target {
                            HitTarget::VolRow(id) | HitTarget::DiskRow(id) | HitTarget::MapItem(id) => {
                                ui.reveal_skip_pane = rc_pane;
                                ui.selected = Some(id);
                                hits = render_main_window(&mut surf, &mut text, &lay, &mut ui, scale, &pal);
                                let _ = surf.present(&conn, zwin.window, zwin.gc, depth);
                                let _ = conn.flush();
                                open_item_context_menu(
                                    &conn,
                                    screen_num,
                                    zwin.window,
                                    depth,
                                    &mut surf,
                                    &mut text,
                                    &mut icon_loader,
                                    &mut lay,
                                    &mut ui,
                                    b.root_x as i32,
                                    b.root_y as i32,
                                    scale,
                                    &pal,
                                    &mut hits,
                                    &mut scans,
                                    &src,
                                    &mut status_clear_at,
                                    &mut last_action_json,
                                );
                                need_repaint = true;
                            }
                            _ => {}
                        }
                    }
                }
                Event::ButtonRelease(b) if b.event == zwin.window && b.detail == 1 => {
                    if let Some(armed) = ui.pressed_tool.take() {
                        let rx = b.event_x as i32;
                        let ry = b.event_y as i32;
                        if hits.hit_test(rx, ry) == HitTarget::ToolButton(armed)
                            && hits.tool_hit(armed).is_some_and(|t| t.enabled)
                        {
                            let cmd = match armed {
                                ToolId::Open => "open",
                                ToolId::Resize => "act:resize",
                                ToolId::ChangeLetter => "act:paths",
                                ToolId::MountToggle => {
                                    let is_mounted = ui
                                        .selected
                                        .as_deref()
                                        .and_then(|id| lay.volume(id))
                                        .map(|v| v.mounted())
                                        .unwrap_or(false);
                                    if is_mounted {
                                        "act:unmount"
                                    } else {
                                        "act:mount"
                                    }
                                }
                                ToolId::AutoMount => "act:automount",
                                ToolId::Format => "act:format",
                                ToolId::NewVolume => "act:new",
                                ToolId::Properties => "properties",
                                ToolId::WriteIso => "write_image_menu",
                                ToolId::Refresh => "refresh",
                            };
                            dispatch_menu_command(
                                &conn,
                                screen_num,
                                zwin.window,
                                depth,
                                &mut surf,
                                &mut text,
                                &mut lay,
                                &mut ui,
                                cmd,
                                scale,
                                &pal,
                                &mut hits,
                                &mut scans,
                                &src,
                                &mut status_clear_at,
                                &mut last_action_json,
                                &mut quit_requested,
                            );
                        }
                        need_repaint = true;
                    }
                    if drag != DragMode::None {
                        drag = DragMode::None;
                        if ui.dragging_splitter {
                            ui.dragging_splitter = false;
                            need_repaint = true;
                        }
                        if ui.dragging_scroll.take().is_some() {
                            need_repaint = true;
                        }
                        save_view_state(&ui, cur_h, scale);
                    }
                }
                Event::KeyPress(k) if k.event == zwin.window => {
                    let ks = pkeys.group0_keysym(k.detail);
                    let ctrl = k.state.contains(KeyButMask::CONTROL);
                    let shift = k.state.contains(KeyButMask::SHIFT);

                    if ks == XK_F5 {
                        if let Ok(new_lay) = Layout::scan(&src, true) {
                            lay = new_lay;
                            scans += 1;
                            ui.status_msg = i18n::tr("Refreshed").into();
                            status_clear_at = Some(Instant::now() + Duration::from_millis(450));
                            need_repaint = true;
                        }
                    } else if ks == XK_F1 {
                        let mut repaint_cb = || {
                            let _ = surf.present(&conn, zwin.window, zwin.gc, depth);
                            let _ = conn.flush();
                        };
                        show_about_diskmgmt(
                            &conn,
                            screen_num,
                            zwin.window,
                            &mut text,
                            &lay,
                            scale,
                            pal.light,
                            &mut repaint_cb,
                        );
                        need_repaint = true;
                    } else if ks == XK_RETURN || ks == XK_KP_ENTER {
                        if let Some(sel) = ui.selected.clone() {
                            open_properties_for(
                                &conn,
                                screen_num,
                                zwin.window,
                                depth,
                                &mut surf,
                                &mut text,
                                &mut lay,
                                &mut ui,
                                &sel,
                                scale,
                                &pal,
                                &mut hits,
                            );
                            need_repaint = true;
                        }
                    } else if ks == XK_MENU || (ks == XK_F10 && shift) {
                        if let Ok(tr) = conn.translate_coordinates(zwin.window, screen.root, (cur_w / 2) as i16, (cur_h / 2) as i16) {
                            if let Ok(rep) = tr.reply() {
                                open_item_context_menu(
                                    &conn,
                                    screen_num,
                                    zwin.window,
                                    depth,
                                    &mut surf,
                                    &mut text,
                                    &mut icon_loader,
                                    &mut lay,
                                    &mut ui,
                                    rep.dst_x as i32,
                                    rep.dst_y as i32,
                                    scale,
                                    &pal,
                                    &mut hits,
                                    &mut scans,
                                    &src,
                                    &mut status_clear_at,
                                    &mut last_action_json,
                                );
                                need_repaint = true;
                            }
                        }
                    } else if ctrl && (ks == b'c' as u32 || ks == b'C' as u32) {
                        if let Some(ref sel) = ui.selected {
                            if let Some(summary) = item_clipboard_summary(&lay, sel) {
                                if let Some(ref mut cl) = clip {
                                    cl.set_text(&conn, zwin.window, summary);
                                    ui.status_msg = i18n::tr("Copied selection summary to clipboard.").into();
                                    status_clear_at = Some(Instant::now() + Duration::from_secs(2));
                                    need_repaint = true;
                                }
                            }
                        }
                    } else if ctrl && (ks == b'q' as u32 || ks == b'Q' as u32) {
                        quit_requested = true;
                    } else if matches!(ks, XK_UP | XK_DOWN | XK_LEFT | XK_RIGHT | XK_HOME | XK_END)
                        && handle_arrow_nav(&lay, &mut ui, &hits, ks)
                    {
                        ui.last_revealed = None;
                        need_repaint = true;
                    }
                }
                _ => {}
            }
        }

        // Process coalesced mouse motion (zero drag/hover flicker!)
        if let Some((mx, my)) = last_motion {
            match drag {
                DragMode::Splitter => {
                    let top_edge = hits.top_pane_rect.y;
                    let bot_edge = hits.bottom_pane_rect.bottom();
                    let span = (bot_edge - top_edge).max(1);
                    let ratio = ((my - top_edge) as f32 / span as f32).clamp(0.15, 0.85);
                    if (ratio - ui.split_ratio).abs() > 0.002 {
                        ui.split_ratio = ratio;
                        need_repaint = true;
                    }
                }
                DragMode::VolCol { col, start_x, start_w } => {
                    let delta = ((mx - start_x) as f32 / scale).round() as i32;
                    if let Some(slot) = ui.vol_col_widths.get_mut(col) {
                        let nw = (start_w + delta).clamp(32, 600);
                        if nw != *slot {
                            *slot = nw;
                            need_repaint = true;
                        }
                    }
                }
                DragMode::DiskCol { col, start_x, start_w } => {
                    let delta = ((mx - start_x) as f32 / scale).round() as i32;
                    if let Some(slot) = ui.disk_col_widths.get_mut(col) {
                        let nw = (start_w + delta).clamp(32, 600);
                        if nw != *slot {
                            *slot = nw;
                            need_repaint = true;
                        }
                    }
                }
                DragMode::VolScroll { grab_offset } => {
                    if let Some(sb) = hits.vol_vscroll {
                        let ns = sb.drag_scroll(my, grab_offset);
                        if ns != ui.vol_scroll_y {
                            ui.vol_scroll_y = ns;
                            need_repaint = true;
                        }
                    }
                }
                DragMode::DiskScroll { grab_offset } => {
                    if let Some(sb) = hits.disk_vscroll {
                        let ns = sb.drag_scroll(my, grab_offset);
                        if ns != ui.disk_scroll_y {
                            ui.disk_scroll_y = ns;
                            need_repaint = true;
                        }
                    }
                }
                DragMode::MapScroll { grab_offset } => {
                    if let Some(sb) = hits.map_vscroll {
                        let ns = sb.drag_scroll(my, grab_offset);
                        if ns != ui.map_scroll_y {
                            ui.map_scroll_y = ns;
                            need_repaint = true;
                        }
                    }
                }
                DragMode::None => {
                    let target = hits.hit_test(mx, my);
                    let want_cursor = match target {
                        HitTarget::Splitter => CursorKind::ResizeNS,
                        HitTarget::VolColResize(_) | HitTarget::DiskColResize(_) => {
                            CursorKind::ResizeEW
                        }
                        HitTarget::ToolButton(tid) => {
                            if hits.tool_hit(tid).map(|t| t.enabled).unwrap_or(false) {
                                CursorKind::Pointer
                            } else {
                                CursorKind::Arrow
                            }
                        }
                        HitTarget::MenuBarItem(_)
                        | HitTarget::VolHeaderCol(_)
                        | HitTarget::DiskHeaderCol(_) => CursorKind::Pointer,
                        _ => CursorKind::Arrow,
                    };
                    cursors.set(&conn, zwin.window, want_cursor);

                    let new_hm = match target {
                        HitTarget::MenuBarItem(i) => Some(i),
                        _ => None,
                    };
                    let new_ht = match target {
                        HitTarget::ToolButton(t) => Some(t),
                        _ => None,
                    };
                    let new_hs = target == HitTarget::Splitter;
                    let new_hvsep = match target {
                        HitTarget::VolColResize(c) => Some(c),
                        _ => None,
                    };
                    let new_hdsep = match target {
                        HitTarget::DiskColResize(c) => Some(c),
                        _ => None,
                    };
                    let new_hv = match target {
                        HitTarget::VolRow(ref id) => Some(id.clone()),
                        _ => None,
                    };
                    let new_hd = match target {
                        HitTarget::DiskRow(ref id) => Some(id.clone()),
                        _ => None,
                    };
                    let new_hmap = match target {
                        HitTarget::MapItem(ref id) => Some(id.clone()),
                        _ => None,
                    };
                    let new_hscroll = match target {
                        HitTarget::VolVScrollThumb | HitTarget::VolVScrollTrack => {
                            Some(ScrollPane::Vol)
                        }
                        HitTarget::DiskVScrollThumb | HitTarget::DiskVScrollTrack => {
                            Some(ScrollPane::Disk)
                        }
                        HitTarget::MapVScrollThumb | HitTarget::MapVScrollTrack => {
                            Some(ScrollPane::Map)
                        }
                        _ => None,
                    };
                    if new_hm != ui.hover_menu
                        || new_ht != ui.hover_tool
                        || new_hs != ui.hover_splitter
                        || new_hvsep != ui.hover_vol_col_sep
                        || new_hdsep != ui.hover_disk_col_sep
                        || new_hv != ui.hover_vol_row
                        || new_hd != ui.hover_disk_row
                        || new_hmap != ui.hover_map_item
                        || new_hscroll != ui.hover_scroll
                    {
                        ui.hover_menu = new_hm;
                        ui.hover_tool = new_ht;
                        ui.hover_splitter = new_hs;
                        ui.hover_vol_col_sep = new_hvsep;
                        ui.hover_disk_col_sep = new_hdsep;
                        ui.hover_vol_row = new_hv;
                        ui.hover_disk_row = new_hd;
                        ui.hover_map_item = new_hmap;
                        ui.hover_scroll = new_hscroll;
                        need_repaint = true;
                    }
                }
            }
        }

        if need_repaint {
            hits = render_main_window(&mut surf, &mut text, &lay, &mut ui, scale, &pal);
            let _ = surf.present(&conn, zwin.window, zwin.gc, depth);
            let _ = conn.flush();
            painted = true;
        }
    }

    // Save window geometry & view state cleanly on exit
    if opts.embed_into.is_none() {
        save_view_state(&ui, cur_h, scale);
        if let Some(ref store) = geom_store {
            if let Some((ox, oy, ow, oh)) =
                window_geom::query_outer_geometry(&conn, screen.root, zwin.window)
            {
                let max = window_geom::is_maximized(&conn, zwin.window);
                let _ = store.save("main", SavedGeom::new(ox, oy, ow, oh, max, scale));
            }
        }
    }

    cursors.release(&conn);
    surf.release(&conn);
    let _ = conn.unmap_window(zwin.window);
    let _ = conn.destroy_window(zwin.window);
    let _ = conn.free_gc(zwin.gc);
    let _ = conn.flush();
    cli::OK
}

fn save_view_state(ui: &UiState, cur_h: u32, scale: f32) {
    let top_h = ((cur_h as f32) * ui.split_ratio).round().max(80.0) as i32;
    let bot_h = ((cur_h as i32) - top_h).max(80);
    let mut m = Map::new();
    m.insert("top".into(), json!(ui.top_view.as_str()));
    m.insert("bottom".into(), json!(ui.bottom_view.as_str()));
    m.insert("split".into(), json!([top_h, bot_h]));
    m.insert("scale".into(), json!(scale));
    let _ = config::merge_write(&state_file(), &m, &[], true);
}

fn build_running_status(
    lay: &Layout,
    ui: &UiState,
    scans: u64,
    painted: bool,
    _snap: &theme::ThemeSnapshot,
    last_action: &Value,
) -> Map<String, Value> {
    let mut st = Map::new();
    st.insert("visible".into(), json!(true));
    st.insert("painted".into(), json!(painted));
    st.insert("top".into(), json!(ui.top_view.as_str()));
    st.insert("bottom".into(), json!(ui.bottom_view.as_str()));
    st.insert("scans".into(), json!(scans));
    st.insert("selected".into(), json!(ui.selected));
    st.insert("last_action".into(), last_action.clone());
    for (k, v) in theme::status_fields(ThemeTarget::Apps) {
        st.insert(k, v);
    }
    for (k, v) in lay.counts_json() {
        st.insert(k, v);
    }
    st
}

fn apply_pane_scroll(ui: &mut UiState, view: PaneView, delta: i32, hits: &FrameHits) {
    match view {
        PaneView::Volumes => {
            ui.vol_scroll_y = (ui.vol_scroll_y + delta).clamp(0, hits.vol_max_scroll);
        }
        PaneView::Disks => {
            ui.disk_scroll_y = (ui.disk_scroll_y + delta).clamp(0, hits.disk_max_scroll);
        }
        PaneView::Graph => {
            ui.map_scroll_y = (ui.map_scroll_y + delta).clamp(0, hits.map_max_scroll);
        }
        PaneView::Hidden => {}
    }
}

/// New (top, bottom) views after the user picks `v` for the top (`for_top`) or bottom pane.
/// Picking the view the other pane shows swaps the two; the top pane is never Hidden, so
/// when the bottom takes the top's view while the bottom was Hidden, the top falls back to
/// the first other view.
fn choose_pane_view(top: PaneView, bottom: PaneView, for_top: bool, v: PaneView) -> (PaneView, PaneView) {
    if for_top {
        if v == PaneView::Hidden {
            return (top, bottom);
        }
        let b = if bottom == v { top } else { bottom };
        (v, b)
    } else {
        let t = if top != v {
            top
        } else if bottom != PaneView::Hidden {
            bottom
        } else {
            [PaneView::Volumes, PaneView::Graph, PaneView::Disks]
                .into_iter()
                .find(|&x| x != v)
                .unwrap_or(PaneView::Volumes)
        };
        (t, v)
    }
}

/// Pane slot a click on `target` happened in (None for non-row targets).
fn click_pane(ui: &UiState, target: &HitTarget) -> Option<FocusPane> {
    let view = match target {
        HitTarget::VolRow(_) => PaneView::Volumes,
        HitTarget::DiskRow(_) => PaneView::Disks,
        HitTarget::MapItem(_) => PaneView::Graph,
        _ => return None,
    };
    Some(if ui.top_view == view { FocusPane::Top } else { FocusPane::Bottom })
}

fn handle_arrow_nav(lay: &Layout, ui: &mut UiState, hits: &FrameHits, ks: u32) -> bool {
    let active_view = match ui.focus_pane {
        FocusPane::Top => ui.top_view,
        FocusPane::Bottom => ui.bottom_view,
    };
    match active_view {
        PaneView::Volumes => {
            let vols = sorted_volumes(lay, ui.vol_sort_col, ui.vol_sort_asc);
            if vols.is_empty() {
                return false;
            }
            let cur = ui
                .selected
                .as_deref()
                .and_then(|id| vols.iter().position(|v| v.id == id))
                .unwrap_or(0);
            let next = match ks {
                XK_UP => cur.saturating_sub(1),
                XK_DOWN => (cur + 1).min(vols.len() - 1),
                XK_HOME => 0,
                XK_END => vols.len() - 1,
                _ => return false,
            };
            ui.selected = Some(vols[next].id.clone());
            true
        }
        PaneView::Disks => {
            let ds = sorted_disks(lay, ui.disk_sort_col, ui.disk_sort_asc);
            if ds.is_empty() {
                return false;
            }
            let cur = ui
                .selected
                .as_deref()
                .and_then(|id| ds.iter().position(|d| d.id == id))
                .unwrap_or(0);
            let next = match ks {
                XK_UP => cur.saturating_sub(1),
                XK_DOWN => (cur + 1).min(ds.len() - 1),
                XK_HOME => 0,
                XK_END => ds.len() - 1,
                _ => return false,
            };
            ui.selected = Some(ds[next].id.clone());
            true
        }
        PaneView::Graph => {
            if hits.map_rows.is_empty() {
                return false;
            }
            let pos = ui.selected.as_deref().and_then(|id| {
                hits.map_rows.iter().enumerate().find_map(|(ri, row)| {
                    row.iter().position(|x| x == id).map(|ci| (ri, ci))
                })
            });
            let (ri, ci) = match pos {
                Some(p) => p,
                None => {
                    ui.selected = hits.map_rows[0].first().cloned();
                    ui.show_focus_rect = true;
                    return true;
                }
            };
            let row = &hits.map_rows[ri];
            let next_id = match ks {
                XK_RIGHT if ci + 1 < row.len() => Some(row[ci + 1].clone()),
                XK_LEFT if ci > 0 => Some(row[ci - 1].clone()),
                XK_DOWN if ri + 1 < hits.map_rows.len() => {
                    let nr = &hits.map_rows[ri + 1];
                    Some(nr[ci.min(nr.len() - 1)].clone())
                }
                XK_UP if ri > 0 => {
                    let nr = &hits.map_rows[ri - 1];
                    Some(nr[ci.min(nr.len() - 1)].clone())
                }
                XK_HOME => row.first().cloned(),
                XK_END => row.last().cloned(),
                _ => None,
            };
            if let Some(id) = next_id {
                ui.selected = Some(id);
                ui.show_focus_rect = true;
                true
            } else {
                false
            }
        }
        PaneView::Hidden => false,
    }
}

fn item_clipboard_summary(lay: &Layout, id: &str) -> Option<String> {
    match lay.item(id)? {
        ItemRef::Volume(v) => Some(format!(
            "{} | {} | {} | {} | {} | Tier {}",
            v.name(),
            v.path,
            v.fs_name(),
            format_gb(v.capacity()),
            v.status(),
            v.tier().as_str()
        )),
        ItemRef::Disk(d) => Some(format!(
            "{} | {} | {} | {} | {} | Tier {}",
            d.name(),
            d.display_model(),
            d.path,
            format_gb(d.size),
            d.style(),
            d.tier().as_str()
        )),
        ItemRef::Gap(g, d) => Some(format!(
            "Unallocated | {} | {} | Tier {}",
            d.name(),
            format_gb(g.size),
            g.tier().as_str()
        )),
    }
}

fn build_context_menu_items(lay: &Layout, sel: Option<&str>) -> Vec<MenuItem> {
    let Some(item) = sel.and_then(|id| lay.item(id)) else {
        return vec![
            MenuItem::action("refresh", i18n::tr("Refresh")),
            MenuItem::action("rescan", i18n::tr("Rescan Disks")),
        ];
    };

    let act_item = |id: &str, label: &str, action: &str| -> MenuItem {
        let why = available(lay, &item, action);
        let is_tier_b = why.is_none() && tier_of(lay, &item, action) == SafetyTier::B;
        let m = MenuItem::action(id, label).with_enabled(why.is_none());
        if is_tier_b && matches!(action, "delete" | "format" | "convert" | "wipe") {
            m.with_danger()
        } else {
            m
        }
    };

    match item {
        ItemRef::Volume(v) => {
            let mut items = vec![
                MenuItem::action("open", i18n::tr("Open")).with_enabled(v.mounted()),
                MenuItem::action("explore", i18n::tr("Explore")).with_enabled(v.mounted()),
                MenuItem::Separator,
                act_item("act:mount", i18n::tr("Mount"), "mount"),
                act_item("act:unmount", i18n::tr("Unmount"), "unmount"),
            ];
            let auto_st = ntfs_fstab::automount_status(v, false);
            let fstab_entries = ntfs_fstab::read_fstab_mounts();
            let auto_checked = auto_st.enabled
                || ntfs_fstab::find_volume_fstab_entry(v, &fstab_entries).is_some();
            items.push(
                MenuItem::action("act:automount", i18n::tr("Auto-mount at boot (for games & apps)"))
                    .with_mark(if auto_checked {
                        MenuMark::Check
                    } else {
                        MenuMark::None
                    })
                    .with_enabled(auto_st.eligible),
            );
            if matches!(v.fstype.as_str(), "ntfs" | "ntfs3") {
                items.push(act_item("act:repair", i18n::tr("Check and Repair..."), "repair"));
            }
            let can_resize = available(lay, &item, "shrink").is_none()
                || available(lay, &item, "extend").is_none();
            items.extend([
                MenuItem::Separator,
                act_item("act:active", i18n::tr("Mark Partition as Active"), "active"),
                act_item("act:paths", i18n::tr("Change Drive Letter and Paths..."), "paths"),
                act_item("act:format", i18n::tr("Format..."), "format"),
                MenuItem::Separator,
                MenuItem::action("act:resize", i18n::tr("Resize Volume...")).with_enabled(can_resize),
                act_item("act:extend", i18n::tr("Extend Volume..."), "extend"),
                act_item("act:shrink", i18n::tr("Shrink Volume..."), "shrink"),
                MenuItem::action("na:mirror", i18n::tr("Add Mirror...")).with_enabled(false),
                act_item("act:delete", i18n::tr("Delete Volume..."), "delete"),
                MenuItem::Separator,
                MenuItem::action("properties", i18n::tr("Properties")),
                MenuItem::Separator,
                MenuItem::action("help", i18n::tr("Help")),
            ]);
            items
        }
        ItemRef::Gap(_, _) => vec![
            act_item("act:new", i18n::tr("New Simple Volume..."), "new"),
            MenuItem::action("na:spanned", i18n::tr("New Spanned Volume...")).with_enabled(false),
            MenuItem::action("na:striped", i18n::tr("New Striped Volume...")).with_enabled(false),
            MenuItem::action("na:mirrored", i18n::tr("New Mirrored Volume...")).with_enabled(false),
            MenuItem::action("na:raid5", i18n::tr("New RAID-5 Volume...")).with_enabled(false),
            MenuItem::Separator,
            MenuItem::action("properties", i18n::tr("Properties")).with_enabled(false),
            MenuItem::Separator,
            MenuItem::action("help", i18n::tr("Help")),
        ],
        ItemRef::Disk(d) => {
            let mut items = Vec::new();
            if !d.is_rom {
                if d.pttype.is_empty() && d.volume_ids.is_empty() {
                    items.push(act_item("act:initialize", i18n::tr("Initialize Disk"), "initialize"));
                }
                items.extend([
                    MenuItem::action("na:spanned", i18n::tr("New Spanned Volume...")).with_enabled(false),
                    MenuItem::action("na:striped", i18n::tr("New Striped Volume...")).with_enabled(false),
                    MenuItem::action("na:mirrored", i18n::tr("New Mirrored Volume...")).with_enabled(false),
                    MenuItem::action("na:raid5", i18n::tr("New RAID-5 Volume...")).with_enabled(false),
                    MenuItem::Separator,
                    MenuItem::action("na:dynamic", i18n::tr("Convert to Dynamic Disk...")).with_enabled(false),
                    act_item(
                        "act:convert",
                        if d.style() == "GPT" {
                            i18n::tr("Convert to MBR Disk")
                        } else {
                            i18n::tr("Convert to GPT Disk")
                        },
                        "convert",
                    ),
                    MenuItem::Separator,
                    act_item("act:wipe", i18n::tr("Clean and Format..."), "wipe"),
                    act_item("act:offline", i18n::tr("Offline"), "offline"),
                    MenuItem::Separator,
                    MenuItem::action("write_image", i18n::tr("Write Image to Drive..."))
                        .with_enabled(usbwriter::target_why(lay, d).is_none()),
                ]);
            } else {
                items.push(MenuItem::action("na:eject", i18n::tr("Eject")).with_enabled(false));
            }
            items.extend([
                MenuItem::Separator,
                MenuItem::action("properties", i18n::tr("Properties")),
                MenuItem::Separator,
                MenuItem::action("help", i18n::tr("Help")),
            ]);
            items
        }
    }
}

fn build_menubar_items(lay: &Layout, ui: &UiState, menu_idx: usize) -> Vec<MenuItem> {
    match menu_idx {
        0 => vec![
            MenuItem::action("na:options", i18n::tr("Options...")).with_enabled(false),
            MenuItem::Separator,
            MenuItem::action("quit", i18n::tr("Exit")).with_shortcut("Alt+F4"),
        ],
        1 => vec![
            MenuItem::action("refresh", i18n::tr("Refresh")).with_shortcut("F5"),
            MenuItem::action("rescan", i18n::tr("Rescan Disks")),
            MenuItem::Separator,
            MenuItem::action("ntfs_driver", i18n::tr("NTFS Driver...")),
            MenuItem::action("write_image_menu", i18n::tr("Write Image to USB...")),
            MenuItem::Separator,
            MenuItem::action("na:vhd_create", i18n::tr("Create VHD")).with_enabled(false),
            MenuItem::action("na:vhd_attach", i18n::tr("Attach VHD")).with_enabled(false),
            MenuItem::Separator,
            MenuItem::submenu(i18n::tr("All Tasks"), build_context_menu_items(lay, ui.selected.as_deref())),
            MenuItem::Separator,
            MenuItem::action("help", i18n::tr("Help")).with_shortcut("F1"),
        ],
        2 => {
            let radio = |cur: PaneView, target: PaneView| {
                if cur == target {
                    MenuMark::Radio
                } else {
                    MenuMark::None
                }
            };
            vec![
                MenuItem::submenu(
                    i18n::tr("Top"),
                    vec![
                        MenuItem::action("view:top:disks", i18n::tr("Disk List"))
                            .with_mark(radio(ui.top_view, PaneView::Disks)),
                        MenuItem::action("view:top:volumes", i18n::tr("Volume List"))
                            .with_mark(radio(ui.top_view, PaneView::Volumes)),
                        MenuItem::action("view:top:graph", i18n::tr("Graphical View"))
                            .with_mark(radio(ui.top_view, PaneView::Graph)),
                    ],
                ),
                MenuItem::submenu(
                    i18n::tr("Bottom"),
                    vec![
                        MenuItem::action("view:bottom:disks", i18n::tr("Disk List"))
                            .with_mark(radio(ui.bottom_view, PaneView::Disks)),
                        MenuItem::action("view:bottom:volumes", i18n::tr("Volume List"))
                            .with_mark(radio(ui.bottom_view, PaneView::Volumes)),
                        MenuItem::action("view:bottom:graph", i18n::tr("Graphical View"))
                            .with_mark(radio(ui.bottom_view, PaneView::Graph)),
                        MenuItem::action("view:bottom:hidden", i18n::tr("Hidden"))
                            .with_mark(radio(ui.bottom_view, PaneView::Hidden)),
                    ],
                ),
                MenuItem::Separator,
                MenuItem::action("na:settings", i18n::tr("Settings...")).with_enabled(false),
                MenuItem::Separator,
                MenuItem::action("na:customize", i18n::tr("Customize...")).with_enabled(false),
            ]
        }
        _ => vec![
            MenuItem::action("na:topics", i18n::tr("Help Topics")).with_enabled(false),
            MenuItem::Separator,
            MenuItem::action("help", i18n::tr("About Disk Management")).with_shortcut("F1"),
        ],
    }
}

#[allow(clippy::too_many_arguments)]
fn open_menubar_cascade(
    conn: &RustConnection,
    screen_num: usize,
    win: Window,
    depth: u8,
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    icons: &mut IconLoader,
    lay: &mut Layout,
    ui: &mut UiState,
    start_idx: usize,
    scale: f32,
    pal: &Palette,
    hits: &mut FrameHits,
    scans: &mut u64,
    src: &Source,
    status_clear_at: &mut Option<Instant>,
    last_action: &mut Value,
    quit_requested: &mut bool,
) {
    let screen = &conn.setup().roots[screen_num];
    let origin = conn
        .translate_coordinates(win, screen.root, 0, 0)
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| (r.dst_x as i32, r.dst_y as i32))
        .unwrap_or((0, 0));

    let root_rects: Vec<(i32, i32, i32, i32)> = hits
        .menubar_rects
        .iter()
        .map(|r| (origin.0 + r.x, origin.1 + r.y, r.w, r.h))
        .collect();

    let mut cur_idx = start_idx;
    loop {
        ui.active_menu = Some(cur_idx);
        *hits = render_main_window(surf, text, lay, ui, scale, pal);
        let items = build_menubar_items(lay, ui, cur_idx);
        let &(rx, ry, _rw, rh) = root_rects.get(cur_idx).unwrap_or(&(origin.0, origin.1, 40, 22));
        let mut repaint_cb = || {
            if let Ok(gc) = conn.generate_id() {
                let _ = conn.create_gc(gc, win, &Default::default());
                let _ = surf.present(conn, win, gc, depth);
                let _ = conn.free_gc(gc);
                let _ = conn.flush();
            }
        };
        repaint_cb();
        match show_menubar_menu_with_expose(
            conn,
            screen_num,
            text,
            icons,
            &items,
            rx,
            ry + rh,
            scale,
            None,
            Some(pal.light),
            Some(&mut repaint_cb),
            &root_rects,
            cur_idx,
        ) {
            MenuOutcome::SwitchMenu(next) => {
                cur_idx = next;
                continue;
            }
            MenuOutcome::Picked(cmd) => {
                ui.active_menu = None;
                dispatch_menu_command(
                    conn,
                    screen_num,
                    win,
                    depth,
                    surf,
                    text,
                    lay,
                    ui,
                    &cmd,
                    scale,
                    pal,
                    hits,
                    scans,
                    src,
                    status_clear_at,
                    last_action,
                    quit_requested,
                );
                break;
            }
            MenuOutcome::Closed => {
                ui.active_menu = None;
                break;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn open_item_context_menu(
    conn: &RustConnection,
    screen_num: usize,
    win: Window,
    depth: u8,
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    icons: &mut IconLoader,
    lay: &mut Layout,
    ui: &mut UiState,
    root_x: i32,
    root_y: i32,
    scale: f32,
    pal: &Palette,
    hits: &mut FrameHits,
    scans: &mut u64,
    src: &Source,
    status_clear_at: &mut Option<Instant>,
    last_action: &mut Value,
) {
    let items = build_context_menu_items(lay, ui.selected.as_deref());
    let mut repaint_cb = || {
        if let Ok(gc) = conn.generate_id() {
            let _ = conn.create_gc(gc, win, &Default::default());
            let _ = surf.present(conn, win, gc, depth);
            let _ = conn.free_gc(gc);
            let _ = conn.flush();
        }
    };
    if let Some(cmd) = show_context_menu_with_expose(
        conn,
        screen_num,
        text,
        icons,
        &items,
        root_x,
        root_y,
        scale,
        None,
        Some(pal.light),
        Some(&mut repaint_cb),
    ) {
        let mut dummy_quit = false;
        dispatch_menu_command(
            conn,
            screen_num,
            win,
            depth,
            surf,
            text,
            lay,
            ui,
            &cmd,
            scale,
            pal,
            hits,
            scans,
            src,
            status_clear_at,
            last_action,
            &mut dummy_quit,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn dispatch_menu_command(
    conn: &RustConnection,
    screen_num: usize,
    win: Window,
    depth: u8,
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    lay: &mut Layout,
    ui: &mut UiState,
    cmd: &str,
    scale: f32,
    pal: &Palette,
    hits: &mut FrameHits,
    scans: &mut u64,
    src: &Source,
    status_clear_at: &mut Option<Instant>,
    last_action: &mut Value,
    quit_requested: &mut bool,
) {
    match cmd {
        "quit" => *quit_requested = true,
        "refresh" | "rescan" => {
            if let Ok(new_lay) = Layout::scan(src, true) {
                *lay = new_lay;
                *scans += 1;
                ui.status_msg = if cmd == "rescan" {
                    i18n::tr("Rescanned disks.").into()
                } else {
                    i18n::tr("Refreshed").into()
                };
                *status_clear_at = Some(Instant::now() + Duration::from_millis(600));
            }
        }
        "help" => {
            let mut repaint_cb = || {
                if let Ok(gc) = conn.generate_id() {
                    let _ = conn.create_gc(gc, win, &Default::default());
                    let _ = surf.present(conn, win, gc, depth);
                    let _ = conn.free_gc(gc);
                    let _ = conn.flush();
                }
            };
            show_about_diskmgmt(conn, screen_num, win, text, lay, scale, pal.light, &mut repaint_cb);
        }
        "properties" => {
            if let Some(sel) = ui.selected.clone() {
                open_properties_for(conn, screen_num, win, depth, surf, text, lay, ui, &sel, scale, pal, hits);
            }
        }
        "ntfs_driver" => {
            let mut repaint_cb = || {
                if let Ok(gc) = conn.generate_id() {
                    let _ = conn.create_gc(gc, win, &Default::default());
                    let _ = surf.present(conn, win, gc, depth);
                    let _ = conn.free_gc(gc);
                    let _ = conn.flush();
                }
            };
            let info = ntfs_fstab::driver_info();
            if let Some(chosen) = show_ntfs_driver_dialog(
                conn,
                screen_num,
                win,
                text,
                &info,
                scale,
                pal,
                &mut repaint_cb,
            ) {
                match ntfs_fstab::set_ntfs_driver(&chosen, &info.base) {
                    Ok(msg) => {
                        log_change("done", "ntfs-driver", &chosen, "C", &msg);
                        *last_action = json!({
                            "action": "ntfs-driver",
                            "driver": chosen,
                            "ok": true,
                            "message": msg,
                        });
                        ui.status_msg = i18n::tr_dyn(&msg).into_owned();
                        *status_clear_at = Some(Instant::now() + Duration::from_secs(5));
                        show_message_modal(
                            conn,
                            screen_num,
                            win,
                            text,
                            "NTFS Driver",
                            &msg,
                            None,
                            false,
                            scale,
                            pal,
                            &mut repaint_cb,
                        );
                    }
                    Err(err) => {
                        log_change("failed", "ntfs-driver", &chosen, "C", &err);
                        *last_action = json!({
                            "action": "ntfs-driver",
                            "driver": chosen,
                            "ok": false,
                            "message": err,
                        });
                        show_message_modal(
                            conn,
                            screen_num,
                            win,
                            text,
                            "NTFS Driver",
                            &err,
                            None,
                            true,
                            scale,
                            pal,
                            &mut repaint_cb,
                        );
                    }
                }
            }
        }
        "act:automount" => {
            if let Some(sel) = ui.selected.clone() {
                if let Some(vol) = lay.volume(&sel).cloned() {
                    let mut repaint_cb = || {
                        if let Ok(gc) = conn.generate_id() {
                            let _ = conn.create_gc(gc, win, &Default::default());
                            let _ = surf.present(conn, win, gc, depth);
                            let _ = conn.free_gc(gc);
                            let _ = conn.flush();
                        }
                    };
                    let st = ntfs_fstab::automount_status(&vol, true);
                    let target_enabled = !st.enabled;
                    match ntfs_fstab::set_fstab_automount(&vol, target_enabled) {
                        Ok(msg) => {
                            log_change("done", "automount", &vol.path, vol.tier().as_str(), &msg);
                            *last_action = json!({
                                "action": "automount",
                                "volume": sel,
                                "enabled": target_enabled,
                                "ok": true,
                                "message": msg,
                            });
                            ui.status_msg = i18n::tr_dyn(&msg).into_owned();
                            *status_clear_at = Some(Instant::now() + Duration::from_secs(5));
                            if let Ok(new_lay) = Layout::scan(src, true) {
                                *lay = new_lay;
                                *scans += 1;
                            }
                        }
                        Err(err) => {
                            let preview = ntfs_fstab::automount_dry_run_preview(&vol, target_enabled);
                            let err_disp = i18n::tr_dyn(&err);
                            let detail = if ntfs_fstab::helper_mutation_gate().is_some() {
                                format!("{err_disp}\n\n{preview}")
                            } else {
                                err_disp.into_owned()
                            };
                            log_change("refused", "automount", &vol.path, vol.tier().as_str(), &err);
                            *last_action = json!({
                                "action": "automount",
                                "volume": sel,
                                "enabled": target_enabled,
                                "ok": false,
                                "message": err,
                                "preview": preview,
                            });
                            show_message_modal(
                                conn,
                                screen_num,
                                win,
                                text,
                                "Auto-mount at boot (for games & apps)",
                                &detail,
                                None,
                                true,
                                scale,
                                pal,
                                &mut repaint_cb,
                            );
                        }
                    }
                }
            }
        }
        "write_image" | "write_image_menu" => {
            let target_dev = ui.selected.as_deref().and_then(|sel| match lay.item(sel) {
                Some(ItemRef::Disk(d)) if usbwriter::target_why(lay, d).is_none() => {
                    Some(d.path.clone())
                }
                Some(ItemRef::Volume(v)) => lay
                    .disk(&v.disk_id)
                    .filter(|d| usbwriter::target_why(lay, d).is_none())
                    .map(|d| d.path.clone()),
                _ => None,
            });
            launch_usbwriter_process(target_dev.as_deref());
        }
        "open" | "explore" => {
            if let Some(sel) = ui.selected.as_deref() {
                if let Some(v) = lay.volume(sel) {
                    if v.mounted() {
                        let open_cmd = env::var("THANKSOS_DISKMGMT_OPEN").unwrap_or_default();
                        let mut argv = if !open_cmd.is_empty() {
                            model::split_shell_words(&open_cmd)
                        } else {
                            vec!["xdg-open".into()]
                        };
                        argv.push(v.mount_point().to_string());
                        if let Some((prog, rest)) = argv.split_first() {
                            let mut cmd = Command::new(prog);
                            cmd.args(rest)
                                .stdin(Stdio::null())
                                .stdout(Stdio::null())
                                .stderr(Stdio::null());
                            // Reaped in the background: no zombie per "Open".
                            let _ = paths::spawn_reaped(&mut cmd);
                        }
                    }
                }
            }
        }
        c if c.starts_with("view:") => {
            let parts: Vec<&str> = c.split(':').collect();
            if parts.len() == 3 {
                if let Some(v) = PaneView::from_str_opt(parts[2]) {
                    let (t, b) = choose_pane_view(ui.top_view, ui.bottom_view, parts[1] == "top", v);
                    ui.top_view = t;
                    ui.bottom_view = b;
                    ui.last_revealed = None;
                    save_view_state(ui, surf.height(), scale);
                }
            }
        }
        c if c.starts_with("act:") => {
            let action = &c[4..];
            if let Some(sel) = ui.selected.clone() {
                let res = run_user_action(
                    conn, screen_num, win, depth, surf, text, lay, ui, action, &sel, scale, pal,
                    hits,
                );
                if let Some((ok, msg)) = res {
                    *last_action = json!({ "action": action, "volume": sel, "ok": ok, "message": msg });
                    if ok {
                        ui.status_msg = i18n::tr_dyn(&msg).into_owned();
                        *status_clear_at = Some(Instant::now() + Duration::from_secs(4));
                        if let Ok(new_lay) = Layout::scan(src, true) {
                            *lay = new_lay;
                            *scans += 1;
                        }
                    }
                }
            }
        }
        c if c.starts_with("na:") => {
            let mut repaint_cb = || {
                if let Ok(gc) = conn.generate_id() {
                    let _ = conn.create_gc(gc, win, &Default::default());
                    let _ = surf.present(conn, win, gc, depth);
                    let _ = conn.free_gc(gc);
                    let _ = conn.flush();
                }
            };
            show_message_modal(
                conn,
                screen_num,
                win,
                text,
                TITLE,
                NOT_ON_THIS_PC,
                None,
                false,
                scale,
                pal,
                &mut repaint_cb,
            );
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn open_properties_for(
    conn: &RustConnection,
    screen_num: usize,
    win: Window,
    depth: u8,
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    lay: &mut Layout,
    ui: &mut UiState,
    id: &str,
    scale: f32,
    pal: &Palette,
    hits: &mut FrameHits,
) {
    let mut repaint_cb = || {
        if let Ok(gc) = conn.generate_id() {
            let _ = conn.create_gc(gc, win, &Default::default());
            let _ = surf.present(conn, win, gc, depth);
            let _ = conn.free_gc(gc);
            let _ = conn.flush();
        }
    };
    let Some(item) = lay.item(id) else {
        return;
    };
    match item {
        ItemRef::Volume(v) => {
            let vol = v.clone();
            if let Some(new_label) = show_volume_properties(
                conn,
                screen_num,
                win,
                text,
                lay,
                &vol,
                scale,
                pal,
                &mut repaint_cb,
            ) {
                let mut params = HashMap::new();
                params.insert("label".into(), new_label);
                let _ = execute_planned_action_ui(
                    conn,
                    screen_num,
                    win,
                    depth,
                    surf,
                    text,
                    lay,
                    ui,
                    "label",
                    &vol.id,
                    &params,
                    scale,
                    pal,
                    hits,
                );
            }
        }
        ItemRef::Disk(d) => {
            let disk = d.clone();
            show_disk_properties(
                conn,
                screen_num,
                win,
                text,
                lay,
                &disk,
                scale,
                pal,
                &mut repaint_cb,
            );
        }
        ItemRef::Gap(_, _) => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn run_user_action(
    conn: &RustConnection,
    screen_num: usize,
    win: Window,
    depth: u8,
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    lay: &mut Layout,
    ui: &mut UiState,
    action: &str,
    id: &str,
    scale: f32,
    pal: &Palette,
    hits: &mut FrameHits,
) -> Option<(bool, String)> {
    let mut repaint_cb = || {
        if let Ok(gc) = conn.generate_id() {
            let _ = conn.create_gc(gc, win, &Default::default());
            let _ = surf.present(conn, win, gc, depth);
            let _ = conn.free_gc(gc);
            let _ = conn.flush();
        }
    };

    let item = lay.item(id)?;
    let avail_why = if action == "resize" {
        let sw = available(lay, &item, "shrink");
        let ew = available(lay, &item, "extend");
        if sw.is_none() || ew.is_none() {
            None
        } else {
            sw.or(ew)
        }
    } else {
        available(lay, &item, action)
    };
    if let Some(why) = avail_why {
        let t = tier_of(lay, &item, if action == "resize" { "shrink" } else { action });
        log_change("refused", action, id, t.as_str(), &why);
        show_message_modal(
            conn,
            screen_num,
            win,
            text,
            if action == "resize" {
                "Resize Volume"
            } else {
                action_title(action)
            },
            &why,
            None,
            true,
            scale,
            pal,
            &mut repaint_cb,
        );
        return Some((false, why));
    }

    let mut params = HashMap::new();
    let mut effective_action = action.to_string();

    match (action, &item) {
        ("mount", ItemRef::Volume(v)) => {
            if ntfs_fstab::is_ntfs(v) {
                if let Some(st) = ntfs_fstab::ntfs_state_for_volume(v) {
                    if st.read_only {
                        let ok = show_ntfs_mount_warning_dialog(
                            conn,
                            screen_num,
                            win,
                            text,
                            ntfs_fstab::TITLE_FAST,
                            &st.message,
                            &st.how_to,
                            "Mount Read-Only",
                            scale,
                            pal,
                            &mut repaint_cb,
                        );
                        if !ok {
                            return None;
                        }
                        params.insert("ro".into(), "1".into());
                    } else if st.state == "dirty" {
                        let ok = show_ntfs_mount_warning_dialog(
                            conn,
                            screen_num,
                            win,
                            text,
                            "NTFS Volume Needs Check",
                            &st.message,
                            &st.how_to,
                            "Mount Anyway",
                            scale,
                            pal,
                            &mut repaint_cb,
                        );
                        if !ok {
                            return None;
                        }
                    }
                }
            }
        }
        ("resize" | "shrink" | "extend", ItemRef::Volume(v)) => {
            let vol = (*v).clone();
            let mode = match action {
                "shrink" => ResizeInitialMode::Shrink,
                "extend" => ResizeInitialMode::Extend,
                _ => ResizeInitialMode::Unified,
            };
            let outcome = show_resize_dialog(
                conn,
                screen_num,
                win,
                text,
                lay,
                &vol,
                mode,
                scale,
                pal,
                &mut repaint_cb,
            )?;
            match outcome {
                ResizeOutcome::Shrink { amount_bytes } => {
                    effective_action = "shrink".into();
                    params.insert("amount".into(), amount_bytes.to_string());
                }
                ResizeOutcome::Extend { amount_bytes } => {
                    effective_action = "extend".into();
                    params.insert("amount".into(), amount_bytes.to_string());
                }
            }
        }
        ("new", ItemRef::Gap(g, d)) => {
            let gap = (*g).clone();
            let disk = (*d).clone();
            let chosen = show_new_volume_dialog(
                conn,
                screen_num,
                win,
                text,
                &disk,
                &gap,
                scale,
                pal,
                &mut repaint_cb,
            )?;
            params.insert("size".into(), chosen.size_bytes.to_string());
            params.insert("fs".into(), chosen.fs);
            params.insert("label".into(), chosen.label);
            params.insert("quick".into(), if chosen.quick { "1" } else { "0" }.into());
        }
        ("format", ItemRef::Volume(v)) => {
            let vol = (*v).clone();
            let chosen = show_format_dialog(
                conn,
                screen_num,
                win,
                text,
                &vol,
                scale,
                pal,
                &mut repaint_cb,
            )?;
            params.insert("label".into(), chosen.label);
            params.insert("fs".into(), chosen.fs);
            params.insert("quick".into(), if chosen.quick { "1" } else { "0" }.into());
        }
        ("paths", ItemRef::Volume(v)) => {
            let vol = (*v).clone();
            let info = read_explorer_letters();
            let chosen = show_paths_dialog(
                conn,
                screen_num,
                win,
                text,
                &vol,
                info.as_ref(),
                scale,
                pal,
                &mut repaint_cb,
            )?;
            effective_action = "letter".into();
            params.insert("letter".into(), chosen);
        }
        ("initialize", ItemRef::Disk(d)) => {
            let disk = (*d).clone();
            let style = show_initialize_dialog(
                conn,
                screen_num,
                win,
                text,
                &disk,
                scale,
                pal,
                &mut repaint_cb,
            )?;
            params.insert("style".into(), style);
        }
        _ => {}
    }

    execute_planned_action_ui(
        conn,
        screen_num,
        win,
        depth,
        surf,
        text,
        lay,
        ui,
        &effective_action,
        id,
        &params,
        scale,
        pal,
        hits,
    )
}

#[allow(clippy::too_many_arguments)]
fn execute_planned_action_ui(
    conn: &RustConnection,
    screen_num: usize,
    win: Window,
    depth: u8,
    surf: &mut ShmSurface,
    text: &mut TextEngine,
    lay: &mut Layout,
    _ui: &mut UiState,
    action: &str,
    id: &str,
    params: &HashMap<String, String>,
    scale: f32,
    pal: &Palette,
    _hits: &mut FrameHits,
) -> Option<(bool, String)> {
    let mut repaint_cb = || {
        if let Ok(gc) = conn.generate_id() {
            let _ = conn.create_gc(gc, win, &Default::default());
            let _ = surf.present(conn, win, gc, depth);
            let _ = conn.free_gc(gc);
            let _ = conn.flush();
        }
    };

    let plan = match make_plan(lay, action, id, params) {
        Ok(p) => p,
        Err(why) => {
            log_change("refused", action, id, "-", &why);
            show_message_modal(
                conn,
                screen_num,
                win,
                text,
                action_title(action),
                &why,
                None,
                true,
                scale,
                pal,
                &mut repaint_cb,
            );
            return Some((false, why));
        }
    };

    // Enforce read-only agent/harness gate BEFORE showing real confirmation
    let gate_why = if plan.action == "letter" {
        letter_gate()
    } else {
        mutation_gate()
    };
    if let Some(why) = gate_why {
        log_change("refused", &plan.action, &plan.subject, plan.tier.as_str(), &why);
        let det = plan.plan_text();
        show_message_modal(
            conn,
            screen_num,
            win,
            text,
            &plan.title,
            &why,
            Some(&det),
            false,
            scale,
            pal,
            &mut repaint_cb,
        );
        return Some((false, why));
    }

    // 3-Tier confirmation gate
    let confirmed = match plan.tier {
        SafetyTier::A => {
            let why = "Refused (Tier A): running system disk or volume cannot be modified.";
            log_change("refused", &plan.action, &plan.subject, "A", why);
            show_message_modal(
                conn,
                screen_num,
                win,
                text,
                &plan.title,
                why,
                None,
                true,
                scale,
                pal,
                &mut repaint_cb,
            );
            return Some((false, why.into()));
        }
        SafetyTier::B => show_confirm_tier_b(
            conn,
            screen_num,
            win,
            text,
            &plan,
            scale,
            pal,
            &mut repaint_cb,
        ),
        SafetyTier::C => {
            if plan.question.is_empty()
                || env::var("THANKSOS_DISKMGMT_CONFIRM").ok().as_deref() == Some("0")
            {
                true
            } else {
                show_confirm_tier_c(
                    conn,
                    screen_num,
                    win,
                    text,
                    &plan,
                    scale,
                    pal,
                    &mut repaint_cb,
                )
            }
        }
    };

    if !confirmed {
        log_change("cancelled", &plan.action, &plan.subject, plan.tier.as_str(), "user cancelled");
        return None;
    }

    match execute_plan(&plan) {
        Ok(msg) => Some((true, msg)),
        Err(err) => {
            let err_title = if i18n::current_locale() == "en" {
                format!("{} failed", plan.title)
            } else {
                format!("{} — {}", i18n::tr_dyn(&plan.title), i18n::tr("Failed"))
            };
            show_message_modal(
                conn,
                screen_num,
                win,
                text,
                &err_title,
                &err,
                None,
                true,
                scale,
                pal,
                &mut repaint_cb,
            );
            Some((false, err))
        }
    }
}

fn launch_usbwriter_process(device: Option<&str>) {
    // Test hook: a stand-in writer command, honoured only inside a test harness.
    let custom = if paths::in_test() {
        model::split_shell_words(&env::var("THANKSOS_DISKMGMT_WRITER").unwrap_or_default())
    } else {
        Vec::new()
    };
    let mut cmd = match custom.split_first() {
        Some((prog, rest)) => {
            let mut c = Command::new(prog);
            c.args(rest);
            c
        }
        None => {
            let mut c = paths::self_command("thanksos-diskmgmt");
            c.arg("--write-image");
            c
        }
    };
    if let Some(dev) = device.filter(|d| !d.is_empty()) {
        cmd.args(["--to", dev]);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let ro_val = env::var("THANKSOS_DISKMGMT_READONLY")
        .ok()
        .filter(|v| !v.is_empty() && v != "0");
    for (k, _) in env::vars() {
        if k.starts_with("THANKSOS_DISKMGMT_") {
            cmd.env_remove(&k);
        }
    }
    if let Some(ro) = ro_val {
        cmd.env("THANKSOS_DISKMGMT_READONLY", ro);
    }
    let _ = paths::spawn_reaped(&mut cmd);
}

#[cfg(test)]
#[path = "../tests/unit/src/lib__tests.rs"]
mod tests;
