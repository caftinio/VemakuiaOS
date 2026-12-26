//! ThanksOS BusyBox-style multi-call binary (`thanksos-shell-bin`).
//!
//! Links all 69 ThanksOS applets (apps, shell surfaces, admin consoles, control-panel dialogs,
//! background daemons, and CLI tools) into one shared ELF executable so the Linux kernel
//! maps `.text` and `.rodata` once across every running process.

use std::env;
use std::ffi::CString;
use std::fmt;
use std::io::{self, Write};
use std::os::unix::fs::symlink;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, ExitCode};

type AppletFn = fn() -> ExitCode;

/// The reader of our stdout/stderr went away (`head`, a closed parent such as System Check
/// mid-scan). There is nobody left to tell anything, so leave quietly and successfully.
fn exit_on_closed_pipe() -> ! {
    // SAFETY: `_exit` skips atexit/stdio flushing on purpose: the buffered output has
    // nowhere to go, and flushing it could hit the same closed pipe again.
    unsafe { libc::_exit(0) }
}

/// `println!`/`eprintln!` panic when the pipe is closed (EPIPE: Rust ignores SIGPIPE), and the
/// release build aborts on panic, so a vanished reader used to leave a core dump. True for
/// exactly that panic message from std's print macros.
fn is_closed_stdio_pipe_panic(msg: &str) -> bool {
    let msg = msg.trim_start();
    (msg.starts_with("failed printing to stdout") || msg.starts_with("failed printing to stderr"))
        && msg.contains(&format!("(os error {})", libc::EPIPE))
}

/// Turn the print macros' broken-pipe panic into a quiet exit for every applet linked here,
/// including CLI paths in crates that print with `println!` (e.g. `thanksos-shell --doctor`).
/// Every other panic keeps the default report.
fn install_closed_pipe_exit() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let msg = match payload
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| payload.downcast_ref::<&str>().copied())
        {
            Some(m) => m.to_string(),
            // "panicked at <file>:<line>:\n<message>"
            None => info.to_string().split_once('\n').map(|(_, m)| m.to_string()).unwrap_or_default(),
        };
        if is_closed_stdio_pipe_panic(&msg) {
            exit_on_closed_pipe();
        }
        previous(info);
    }));
}

/// Fallible write of this binary's own stdout: once the reader is gone, exit quietly. Other
/// errors are dropped (there is no better place to report them).
fn write_out(args: fmt::Arguments<'_>) {
    let mut w = io::stdout().lock();
    if let Err(e) = w.write_fmt(args).and_then(|()| w.flush()) {
        if e.kind() == io::ErrorKind::BrokenPipe {
            exit_on_closed_pipe();
        }
    }
}

/// Fallible write of a diagnostic: if stderr is gone the message is lost, but the caller still
/// returns its own exit code.
fn write_err(args: fmt::Arguments<'_>) {
    let _ = io::stderr().lock().write_fmt(args);
}

macro_rules! outln {
    ($($t:tt)*) => { write_out(format_args!("{}\n", format_args!($($t)*))) };
}

macro_rules! errln {
    ($($t:tt)*) => { write_err(format_args!("{}\n", format_args!($($t)*))) };
}

pub const APPLETS: &[&str] = &[
    "thanksos-accounts",
    "thanksos-alttab",
    "thanksos-arcworker",
    "thanksos-archive",
    "thanksos-clipboard",
    "thanksos-copydialog",
    "thanksos-desktop",
    "thanksos-devices",
    "thanksos-devicesd",
    "thanksos-diskmgmt",
    "thanksos-edge-grab",
    "thanksos-explorer",
    "thanksos-filedialog",
    "thanksos-firewall",
    "thanksos-fmproxy",
    "thanksos-greeter",
    "thanksos-hwsetup",
    "thanksos-lockscreen",
    "thanksos-lockscreend",
    "thanksos-network",
    "thanksos-network-agent",
    "thanksos-osd",
    "thanksos-polkit-agent",
    "thanksos-power",
    "thanksos-powerd",
    "thanksos-search",
    "thanksos-search-daemon",
    "thanksos-search-ui",
    "thanksos-searchd",
    "thanksos-services",
    "thanksos-settings",
    "thanksos-shell",
    "thanksos-snip",
    "thanksos-sound",
    "thanksos-startmenu",
    "thanksos-sysprop",
    "thanksos-taskbar",
    "thanksos-taskmgr",
    "thanksos-terminal",
    "thanksos-tray",
    "thanksos-usbwriter",
    "thanksos-window-memory"
];

fn lookup_applet(name: &str) -> Option<AppletFn> {
    match name {
        "thanksos-accounts" | "thanksos-accounts-rs" => Some(thanksos_accounts_rs::__thanksos_applet_main),
        "thanksos-alttab" | "thanksos-alttab-rs" => Some(thanksos_alttab_rs::__thanksos_applet_main),
        "thanksos-arcworker" | "thanksos-arcworker-rs" => Some(thanksos_arcworker_rs::__thanksos_applet_main),
        "thanksos-archive" | "thanksos-archive-rs" => Some(thanksos_archive_rs::__thanksos_applet_main),
        "thanksos-clipboard" | "thanksos-clipboard-rs" => Some(thanksos_clipboard_rs::__thanksos_applet_main),
        "thanksos-desktop" | "thanksos-desktop-rs" => Some(thanksos_desktop_rs::__thanksos_applet_main),
        "thanksos-devices" | "thanksos-devices-rs" => Some(thanksos_devices_rs::__thanksos_applet_main),
        "thanksos-diskmgmt" | "thanksos-diskmgmt-rs" | "thanksos-usbwriter" | "thanksos-usbwriter-rs" => Some(thanksos_diskmgmt_rs::__thanksos_applet_main),
        "thanksos-edge-grab" | "thanksos-edge-grab-rs" => Some(thanksos_edge_grab_rs::__thanksos_applet_main),
        "thanksos-explorer" | "thanksos-explorer-rs" | "thanksos-copydialog" => Some(thanksos_explorer_rs::__thanksos_applet_main),
        "thanksos-filedialog" | "thanksos-filedialog-rs" => Some(thanksos_filedialog_rs::__thanksos_applet_main),
        "thanksos-firewall" | "thanksos-firewall-rs" => Some(thanksos_firewall_rs::__thanksos_applet_main),
        "thanksos-greeter" | "thanksos-greeter-rs" => Some(thanksos_greeter_rs::__thanksos_applet_main),
        "thanksos-hwsetup" | "thanksos-hwsetup-rs" => Some(thanksos_hwsetup_rs::__thanksos_applet_main),
        "thanksos-lockscreen" | "thanksos-lockscreen-rs" => Some(thanksos_lockscreen_rs::__thanksos_applet_main),
        "thanksos-network-agent" | "thanksos-network-agent-rs" => Some(thanksos_network_agent_rs::__thanksos_applet_main),
        "thanksos-network" | "thanksos-network-rs" => Some(thanksos_network_rs::__thanksos_applet_main),
        "thanksos-osd" | "thanksos-osd-rs" => Some(thanksos_osd_rs::__thanksos_applet_main),
        "thanksos-polkit-agent" | "thanksos-polkit-agent-rs" => Some(thanksos_polkit_agent_rs::__thanksos_applet_main),
        "thanksos-power" | "thanksos-power-rs" => Some(thanksos_power_rs::__thanksos_applet_main),
        "thanksos-search-ui" | "thanksos-search-ui-rs" | "thanksos-search" => Some(thanksos_search_ui_rs::__thanksos_applet_main),
        "thanksos-searchd" | "thanksos-searchd-rs" | "thanksos-search-daemon" => Some(thanksos_searchd_rs::__thanksos_applet_main),
        "thanksos-services" | "thanksos-services-rs" => Some(thanksos_services_rs::__thanksos_applet_main),
        "thanksos-settings" | "thanksos-settings-rs" => Some(thanksos_settings_rs::__thanksos_applet_main),
        "thanksos-shell" | "thanksos-shell-rs" => Some(thanksos_shell_rs::__thanksos_applet_main),
        "thanksos-snip" | "thanksos-snip-rs" => Some(thanksos_snip_rs::__thanksos_applet_main),
        "thanksos-sound" | "thanksos-sound-rs" => Some(thanksos_sound_rs::__thanksos_applet_main),
        "thanksos-startmenu" | "thanksos-startmenu-rs" => Some(thanksos_startmenu_rs::__thanksos_applet_main),
        "thanksos-sysprop" | "thanksos-sysprop-rs" => Some(thanksos_sysprop_rs::__thanksos_applet_main),
        "thanksos-taskbar" | "thanksos-taskbar-rs" => Some(thanksos_taskbar_rs::__thanksos_applet_main),
        "thanksos-taskmgr" | "thanksos-taskmgr-rs" => Some(thanksos_taskmgr_rs::__thanksos_applet_main),
        "thanksos-terminal" | "thanksos-terminal-rs" => Some(thanksos_terminal_rs::__thanksos_applet_main),
        "thanksos-tray" | "thanksos-tray-rs" => Some(thanksos_tray_rs::__thanksos_applet_main),
        "thanksos-window-memory" | "thanksos-window-memory-rs" => Some(thanksos_window_memory_rs::__thanksos_applet_main),
        "thanksos-devicesd" | "thanksos-devicesd-rs" => Some(|| thanksos_devices_rs::devicesd_main(thanksos_watchers_rs::applets::devicesd::__thanksos_applet_main)),
        "thanksos-fmproxy" | "thanksos-fmproxy-rs" => Some(thanksos_watchers_rs::applets::fmproxy::__thanksos_applet_main),
        "thanksos-lockscreend" | "thanksos-lockscreend-rs" => Some(thanksos_watchers_rs::applets::lockscreend::__thanksos_applet_main),
        "thanksos-powerd" | "thanksos-powerd-rs" => Some(thanksos_watchers_rs::applets::powerd::__thanksos_applet_main),
        _ => None,
    }
}

fn set_proc_comm(name: &str) {
    // Linux PR_SET_NAME accepts up to 15 bytes + NUL.
    let truncated: String = name.bytes().take(15).map(|b| b as char).collect();
    if let Ok(c) = CString::new(truncated) {
        // SAFETY: valid NUL-terminated <= 16-byte buffer for PR_SET_NAME.
        unsafe {
            libc::prctl(libc::PR_SET_NAME, c.as_ptr(), 0, 0, 0);
        }
    }
}

fn dispatch(applet_name: &str, entry: AppletFn) -> ExitCode {
    let pid_str = std::process::id().to_string();
    env::set_var("THANKSOS_SHELL_APPLET", applet_name);
    env::set_var("THANKSOS_SHELL_APPLET_PID", &pid_str);
    set_proc_comm(applet_name);
    entry()
}

fn install_symlinks(dir: &Path, target: &Path) -> ExitCode {
    if let Err(e) = std::fs::create_dir_all(dir) {
        errln!("thanksos-shell-bin: cannot create {}: {e}", dir.display());
        return ExitCode::from(1);
    }
    let mut created = 0usize;
    for &name in APPLETS {
        let link_path = dir.join(name);
        if link_path.exists() || link_path.symlink_metadata().is_ok() {
            if let Err(e) = std::fs::remove_file(&link_path) {
                errln!("thanksos-shell-bin: cannot replace {}: {e}", link_path.display());
                return ExitCode::from(1);
            }
        }
        if let Err(e) = symlink(target, &link_path) {
            errln!("thanksos-shell-bin: cannot symlink {} -> {}: {e}", link_path.display(), target.display());
            return ExitCode::from(1);
        }
        created += 1;
    }
    outln!("installed {created} symlinks in {} -> {}", dir.display(), target.display());
    ExitCode::SUCCESS
}

fn print_help() {
    outln!("thanksos-shell-bin {} — ThanksOS multi-call binary ({} applets)", env!("CARGO_PKG_VERSION"), APPLETS.len());
    outln!("Usage:");
    outln!("  thanksos-shell-bin <applet> [args...]");
    outln!("  thanksos-shell-bin --list");
    outln!("  thanksos-shell-bin --install-symlinks <dir> [--target <bin-path>]");
    outln!("  <symlink-name> [args...]");
}

fn main() -> ExitCode {
    install_closed_pipe_exit();
    let args: Vec<String> = env::args().collect();
    let argv0_base = args
        .first()
        .and_then(|s| Path::new(s).file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("thanksos-shell-bin");

    // 1. Direct symlink invocation (e.g. /usr/bin/thanksos-taskbar, /usr/bin/thanksos-explorer)
    if let Some(entry) = lookup_applet(argv0_base) {
        return dispatch(argv0_base, entry);
    }

    // 2. Built-in multi-call CLI flags when invoked directly as thanksos-shell-bin
    let arg1 = args.get(1).map(String::as_str);
    match arg1 {
        None | Some("--help" | "-h") => {
            print_help();
            return ExitCode::SUCCESS;
        }
        Some("--version" | "-V") => {
            outln!("thanksos-shell-bin {} ({} applets)", env!("CARGO_PKG_VERSION"), APPLETS.len());
            return ExitCode::SUCCESS;
        }
        Some("--list") => {
            for &name in APPLETS {
                outln!("{name}");
            }
            return ExitCode::SUCCESS;
        }
        Some("--install-symlinks") => {
            let Some(dir) = args.get(2) else {
                errln!("thanksos-shell-bin: --install-symlinks requires a target directory");
                return ExitCode::from(2);
            };
            let target = if args.get(3).map(String::as_str) == Some("--target") {
                match args.get(4) {
                    Some(t) => std::path::PathBuf::from(t),
                    None => {
                        errln!("thanksos-shell-bin: --target requires a path");
                        return ExitCode::from(2);
                    }
                }
            } else {
                env::current_exe().unwrap_or_else(|_| std::path::PathBuf::from("/usr/lib/thanksos-os/thanksos-shell-bin"))
            };
            return install_symlinks(Path::new(dir), &target);
        }
        Some(sub) => {
            // 3. Explicit subcommand dispatch (`thanksos-shell-bin thanksos-calc --status`):
            //    re-exec /proc/self/exe in-place with argv[0]=<subcommand> and args[2..]
            //    so every applet sees identical std::env::args() without shifting!
            if lookup_applet(sub).is_some() {
                let exe = env::current_exe().unwrap_or_else(|_| std::path::PathBuf::from("/proc/self/exe"));
                let err = Command::new(exe).arg0(sub).args(&args[2..]).exec();
                errln!("thanksos-shell-bin: exec failed for {sub}: {err}");
                return ExitCode::from(126);
            }
        }
    }

    // 4. Direct self-reexec fallback: if a running applet called Command::new(current_exe()),
    //    its direct child inherits THANKSOS_SHELL_APPLET + THANKSOS_SHELL_APPLET_PID == getppid().
    if let (Ok(parent_applet), Ok(parent_pid_s)) = (env::var("THANKSOS_SHELL_APPLET"), env::var("THANKSOS_SHELL_APPLET_PID")) {
        if let Ok(expected_ppid) = parent_pid_s.parse::<u32>() {
            // SAFETY: getppid is always safe.
            let actual_ppid = unsafe { libc::getppid() } as u32;
            if actual_ppid == expected_ppid {
                if let Some(entry) = lookup_applet(&parent_applet) {
                    return dispatch(&parent_applet, entry);
                }
            }
        }
    }

    errln!("thanksos-shell-bin: unknown applet '{}'. Run `thanksos-shell-bin --list`.", arg1.unwrap_or(argv0_base));
    ExitCode::from(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_print_macros_broken_pipe_panic_is_swallowed() {
        let epipe = libc::EPIPE;
        assert!(is_closed_stdio_pipe_panic(&format!(
            "failed printing to stdout: Broken pipe (os error {epipe})"
        )));
        assert!(is_closed_stdio_pipe_panic(&format!(
            "failed printing to stderr: Broken pipe (os error {epipe})"
        )));
        assert!(!is_closed_stdio_pipe_panic(
            "failed printing to stdout: No space left on device (os error 28)"
        ));
        assert!(!is_closed_stdio_pipe_panic(&format!(
            "index out of bounds (os error {epipe})"
        )));
        assert!(!is_closed_stdio_pipe_panic(""));
    }

    #[test]
    fn test_all_applets_registered_and_unique() {
        assert_eq!(APPLETS.len(), 42, "expected 42 applets, got {}", APPLETS.len());
        let mut seen = std::collections::BTreeSet::new();
        for &name in APPLETS {
            assert!(seen.insert(name), "duplicate applet name: {name}");
            assert!(lookup_applet(name).is_some(), "missing dispatch arm for {name}");
        }
        // Also check -rs suffixes resolve cleanly
        assert!(lookup_applet("thanksos-taskbar-rs").is_some());
        assert!(lookup_applet("thanksos-powerd-rs").is_some());
        assert!(lookup_applet("thanksos-polkit-agent-rs").is_some());
        assert!(lookup_applet("thanksos-shell-rs").is_some());
        assert!(lookup_applet("thanksos-archive-rs").is_some());
        assert!(lookup_applet("thanksos-arcworker-rs").is_some());
    }
}
