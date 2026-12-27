//! `thanksos-devices-rs`: Native 1:1 Rust rewrite of ThanksOS Devices and Printers.
//!
//! Full 1:1 parity with `thanksos-devices`:
//! - Four device groups: Devices, Printers, Found on the network, Unspecified
//! - Native hardware/sysfs/EDID/udev scanner, BlueZ, UDisks2, CUPS, Avahi, GVfs
//! - All CLI flags (`--printers`, `--list [--json]`, `--plan`, `--watch [--once]`,
//!   `--status`, `--get`, `--set`, `--do refresh`, `--keys`, `--quit`, `--standalone`)
//! - Dark & Light shell themes, 100–200% HiDPI zero-flicker MIT-SHM rendering
//! - Fail-closed agent-session / harness / `$THANKSOS_DEVICES_READONLY` safety gates

mod actions;
mod cups;
mod dbus_ops;
mod dialogs_ui;
mod eject;
mod gate;
pub mod hotplug;
mod hw;
mod hwwatch;
mod icons;
mod phones;
mod removable;
mod troubleshoot;
mod ui;

use dbus_ops::APP;
use hw::Page;
use thanksos_common_rs::cli;
use thanksos_common_rs::i18n;
use thanksos_common_rs::ipc::{self, AskResult, InstanceLock};
use thanksos_common_rs::paths;
use thanksos_common_rs::theme::{self, ThemeTarget};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::env;
use std::fs::OpenOptions;
use std::io;
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::process;
use std::time::Duration;

const HELP: &str = "\
Devices and Printers (ThanksOS): one picture per device, grouped into Devices, Printers and
Unspecified, with Add a device (Bluetooth), Add a printer, See what's printing, Eject, Remove
device, Set as default printer, Properties and Troubleshoot.

    thanksos-devices                     open the page (a second start brings the open window up)
    thanksos-devices --printers          open it at the Printers group
    thanksos-devices --standalone        run a standalone window without single-instance handover
    thanksos-devices --list [--json]     every tile without a window (read-only)
    thanksos-devices --plan ACTION TILE [ARG]   (printing-on / printing-off: any TILE, e.g. -)
                                     what an action would do (dry run; also says whether this
                                     process may change anything)
    thanksos-devices --watch             stay running: \"Printer ready: NAME\" the first time a printer
                                     is announced on the network or by ipp-usb (autostarted)
    thanksos-devices --watch --once      look once, notify new printers, exit
    thanksos-devices --removable [--json]     removable USB drives that can be ejected (read-only)
    thanksos-devices --eject DEV [--dry-run]  flush, unmount and power off a removable USB drive
    thanksos-devices --watch-hardware    stay running: restore the saved display mode and the default
                                     sound output after a monitor was switched off and on
    thanksos-devices --hw-status         JSON: saved and live display mode, what would be done (read-only)
    thanksos-devices --status            JSON: running, pid, visible, counts, theme
    thanksos-devices --do refresh        read everything again in the open window
    thanksos-devices --quit              close the open window";

fn stopped_state() -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("visible".into(), Value::Bool(false));
    for (k, v) in theme::status_fields(ThemeTarget::Apps) {
        m.insert(k, v);
    }
    m
}

fn run_plan(args: &[String]) -> i32 {
    if args.len() < 2 {
        eprintln!(
            "{APP}: --plan ACTION TILE [ARG]  (actions: {})",
            actions::ACTIONS.join(", ")
        );
        return 2;
    }
    let action = args[0].as_str();
    let target = args[1].as_str();
    let extra = args.get(2).map(String::as_str).unwrap_or("");
    let page = Page::read_live();
    let tile = if actions::NO_TILE_ACTIONS.contains(&action) {
        None
    } else {
        page.find(target)
    };
    let res = actions::plan(action, tile, extra, Some(&page));
    println!(
        "{}",
        serde_json::to_string_pretty(&res.as_json()).unwrap_or_else(|_| "{}".into())
    );
    if res.possible { 0 } else { 1 }
}

fn printer_has_queue(p: &dbus_ops::FoundPrinter) -> bool {
    if cups::service_state().0 != "on" {
        return false;
    }
    let Ok((0, text)) = cups::run_cmd("lpstat", &["-e"]) else {
        return false;
    };
    let want = cups::queue_name(&p.name).to_ascii_lowercase();
    text.lines()
        .map(|l| l.trim().to_ascii_lowercase())
        .any(|l| l == want)
}

fn watch_tell(found: &[dbus_ops::FoundPrinter]) -> Vec<dbus_ops::FoundPrinter> {
    let on = cups::service_state().0 == "on";
    let browsed = if on {
        dbus_ops::systemd_cups_units()
            .get("cups-browsed.service")
            .map(|u| u.active == "active")
            .unwrap_or(false)
    } else {
        false
    };
    let queued: Vec<dbus_ops::FoundPrinter> = found
        .iter()
        .filter(|p| printer_has_queue(p))
        .cloned()
        .collect();
    let queued_ids: HashSet<String> = queued.iter().map(dbus_ops::printer_seen_key).collect();
    let list: Vec<dbus_ops::FoundPrinter> = if !browsed {
        dbus_ops::mark_first_time(&queued);
        found
            .iter()
            .filter(|p| !queued_ids.contains(&dbus_ops::printer_seen_key(p)))
            .cloned()
            .collect()
    } else {
        found.to_vec()
    };
    dbus_ops::notify_printers_found(&list, on, &queued_ids)
}

fn run_watch(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "--once") {
        let st = dbus_ops::avahi_state(Duration::from_secs(3));
        if !st.ok {
            eprintln!("{APP} --watch: {}", st.why);
            return 1;
        }
        let told = watch_tell(&st.printers);
        for p in told {
            println!("told: {}", p.name);
        }
        return 0;
    }

    let lock_path = paths::runtime_dir().join(format!("{APP}-watch.lock"));
    let Ok(lk) = OpenOptions::new().create(true).append(true).open(&lock_path) else {
        eprintln!("{APP} --watch: cannot open lock file");
        return 1;
    };
    // SAFETY: valid open file descriptor.
    if unsafe { libc::flock(lk.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        eprintln!("{APP} --watch runs already");
        return 0;
    }

    hwwatch::spawn();
    hotplug::spawn();

    // Continuous polling / Avahi watch loop
    loop {
        let st = dbus_ops::avahi_state(Duration::from_secs(3));
        if st.ok && !st.printers.is_empty() {
            let _ = watch_tell(&st.printers);
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}

/// Hardware commands shared by `thanksos-devices` and `thanksos-devicesd`; `None` = not one of them.
fn run_hardware_command(args: &[String]) -> Option<i32> {
    match args.first()?.as_str() {
        "--eject" => Some(eject::run_cli(&args[1..])),
        "--removable" => {
            let drives = removable::scan();
            if args.iter().any(|a| a == "--json") {
                let rows: Vec<Value> = drives.iter().map(|d| d.to_json()).collect();
                println!("{}", Value::Array(rows));
            } else {
                for d in &drives {
                    println!("{}\t{}\t{}", d.dev_path, d.title(), d.places());
                }
            }
            Some(0)
        }
        "--watch-hardware" => Some(hwwatch::run()),
        "--hw-status" => Some(hwwatch::print_status()),
        _ => None,
    }
}

/// Entry point for the resident `thanksos-devicesd`: answers the hardware commands, starts the
/// display / sound recovery thread for a resident start, then runs `printer_watcher`.
pub fn devicesd_main(printer_watcher: fn() -> process::ExitCode) -> process::ExitCode {
    i18n::reload_active_locale();
    let args: Vec<String> = env::args().skip(1).collect();
    if let Some(code) = run_hardware_command(&args) {
        process::exit(code);
    }
    let resident = args.first().is_none_or(|a| a == "--watch") && !args.iter().any(|a| a == "--once");
    if resident {
        hwwatch::spawn();
        hotplug::spawn();
    }
    printer_watcher()
}

pub fn __thanksos_applet_main() -> process::ExitCode {
    __thanksos_orig_main();
    process::ExitCode::SUCCESS
}

fn __thanksos_orig_main() {
    i18n::reload_active_locale();
    let args: Vec<String> = env::args().skip(1).collect();
    if matches!(args.first().map(String::as_str), Some("--help" | "-h")) {
        println!("{HELP}");
        return;
    }

    if let Some(code) = run_hardware_command(&args) {
        process::exit(code);
    }

    let sock = ipc::socket_path(APP, false);
    if args.first().map(String::as_str) == Some("--do") {
        let Some(action) = args.get(1).map(String::as_str) else {
            eprintln!("{APP}: --do ACTION [ARG]");
            process::exit(2);
        };
        if action != "refresh" {
            eprintln!("{APP}: unknown action {action}");
            process::exit(2);
        }
        let line = if let Some(arg) = args.get(2) {
            format!("DO\t{action}\t{arg}")
        } else {
            format!("DO\t{action}")
        };
        match ipc::ask(&sock, &line, Duration::from_secs(5)) {
            AskResult::Reply(r) if r == "OK" || r.starts_with("OK ") => process::exit(0),
            AskResult::Reply(r) => {
                eprintln!("{APP}: {r}");
                process::exit(1);
            }
            AskResult::NoServer => {
                eprintln!("{APP}: not running");
                process::exit(1);
            }
            AskResult::NoReply => {
                eprintln!("{APP}: the open window does not answer");
                process::exit(1);
            }
        }
    }
    if let Some(first) = args.first().map(String::as_str) {
        if cli::HOOKS.contains(&first) {
            let schema = ui::keys_schema();
            let cfg = ui::state_file();
            let mut out = io::stdout();
            let mut err = io::stderr();
            if let Some(code) = cli::run_hooks(
                &args,
                APP,
                &schema,
                Some(&sock),
                &cfg,
                true,
                stopped_state,
                || ipc::lock_pid(APP),
                &mut out,
                &mut err,
            ) {
                process::exit(code);
            }
        }
    }

    if args.first().map(String::as_str) == Some("--list") {
        let page = Page::read_live();
        if args.iter().any(|a| a == "--json") {
            println!(
                "{}",
                serde_json::to_string_pretty(&page.as_json()).unwrap_or_else(|_| "{}".into())
            );
        } else {
            println!("{}", page.text());
        }
        return;
    }

    if args.first().map(String::as_str) == Some("--plan") {
        process::exit(run_plan(&args[1..]));
    }

    if args.first().map(String::as_str) == Some("--watch") {
        process::exit(run_watch(&args[1..]));
    }

    if args.first().map(String::as_str) == Some("--quit") {
        let _ = ipc::ask(&sock, "QUIT", Duration::from_secs(3));
        return;
    }

    let mut initial_where = String::new();
    let mut standalone = false;
    let mut shot_path: Option<PathBuf> = None;
    let mut select_id: Option<String> = None;
    let mut light_override: Option<bool> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--printers" => initial_where = "printers".to_string(),
            "--standalone" => standalone = true,
            "--shot" if i + 1 < args.len() => {
                i += 1;
                shot_path = Some(PathBuf::from(&args[i]));
                standalone = true;
            }
            "--select" if i + 1 < args.len() => {
                i += 1;
                select_id = Some(args[i].clone());
            }
            "--theme" if i + 1 < args.len() => {
                i += 1;
                light_override = Some(args[i].eq_ignore_ascii_case("light"));
            }
            unknown => {
                eprintln!("{APP}: unknown argument {unknown} (see --help)");
                process::exit(2);
            }
        }
        i += 1;
    }

    let _lock: Option<InstanceLock> = if !standalone {
        let cmd = format!("SHOW\t{initial_where}");
        match ipc::ask(&sock, &cmd, Duration::from_secs(5)) {
            AskResult::Reply(_) => return,
            AskResult::NoReply => {
                eprintln!("{APP}: the open window does not answer");
                process::exit(1);
            }
            AskResult::NoServer => {}
        }
        match InstanceLock::acquire_app(APP).ok().flatten() {
            Some(l) => Some(l),
            None => {
                if ipc::hand_over(&sock, &cmd, Duration::from_secs(8), Duration::from_secs(3))
                    .is_some()
                {
                    return;
                }
                process::exit(1);
            }
        }
    } else {
        None
    };

    let code = ui::run_window(ui::RunOptions {
        initial_where,
        standalone,
        shot_path,
        select_id,
        light_override,
    });
    process::exit(code);
}

#[cfg(test)]
#[path = "../tests/unit/src/lib__tests.rs"]
mod tests;
