//! VemakuiaOS BusyBox-style multi-call binary (`vemakuia-shell-bin`).
//!
//! Links all 69 VemakuiaOS applets (apps, shell surfaces, admin consoles, control-panel dialogs,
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
/// including CLI paths in crates that print with `println!` (e.g. `vemakuia-shell --doctor`).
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
    "vemakuia-accounts",
    "vemakuia-actioncenter",
    "vemakuia-alttab",
    "vemakuia-arcworker",
    "vemakuia-archive",
    "vemakuia-cad",
    "vemakuia-cleanup",
    "vemakuia-clipboard",
    "vemakuia-clock",
    "vemakuia-copydialog",
    "vemakuia-desktop",
    "vemakuia-devices",
    "vemakuia-devicesd",
    "vemakuia-devmgr",
    "vemakuia-diskmgmt",
    "vemakuia-edge-grab",
    "vemakuia-eventviewer",
    "vemakuia-evtwatch",
    "vemakuia-explorer",
    "vemakuia-filedialog",
    "vemakuia-firewall",
    "vemakuia-fmproxy",
    "vemakuia-fontmgr",
    "vemakuia-fontview",
    "vemakuia-greeter",
    "vemakuia-hwsetup",
    "vemakuia-input-guard",
    "vemakuia-keybinder",
    "vemakuia-lockscreen",
    "vemakuia-lockscreend",
    "vemakuia-msinfo",
    "vemakuia-network",
    "vemakuia-network-agent",
    "vemakuia-osd",
    "vemakuia-polkit-agent",
    "vemakuia-power",
    "vemakuia-powerd",
    "vemakuia-programs",
    "vemakuia-project",
    "vemakuia-run",
    "vemakuia-search",
    "vemakuia-search-daemon",
    "vemakuia-search-ui",
    "vemakuia-searchd",
    "vemakuia-security",
    "vemakuia-services",
    "vemakuia-settings",
    "vemakuia-shell",
    "vemakuia-snip",
    "vemakuia-sound",
    "vemakuia-startmenu",
    "vemakuia-startup",
    "vemakuia-studio",
    "vemakuia-syscheck",
    "vemakuia-sysprop",
    "vemakuia-taskbar",
    "vemakuia-taskmgr",
    "vemakuia-terminal",
    "vemakuia-tray",
    "vemakuia-usbwriter",
    "vemakuia-window-memory"
];

fn lookup_applet(name: &str) -> Option<AppletFn> {
    match name {
        "vemakuia-accounts" | "vemakuia-accounts-rs" => Some(vemakuia_accounts_rs::__vemakuia_applet_main),
        "vemakuia-actioncenter" | "vemakuia-actioncenter-rs" => Some(vemakuia_actioncenter_rs::__vemakuia_applet_main),
        "vemakuia-alttab" | "vemakuia-alttab-rs" => Some(vemakuia_alttab_rs::__vemakuia_applet_main),
        "vemakuia-arcworker" | "vemakuia-arcworker-rs" => Some(vemakuia_arcworker_rs::__vemakuia_applet_main),
        "vemakuia-archive" | "vemakuia-archive-rs" => Some(vemakuia_archive_rs::__vemakuia_applet_main),
        "vemakuia-cad" | "vemakuia-cad-rs" => Some(vemakuia_cad_rs::__vemakuia_applet_main),
        "vemakuia-cleanup" | "vemakuia-cleanup-rs" => Some(vemakuia_cleanup_rs::__vemakuia_applet_main),
        "vemakuia-clipboard" | "vemakuia-clipboard-rs" => Some(vemakuia_clipboard_rs::__vemakuia_applet_main),
        "vemakuia-clock" | "vemakuia-clock-rs" => Some(vemakuia_clock_rs::__vemakuia_applet_main),
        "vemakuia-desktop" | "vemakuia-desktop-rs" => Some(vemakuia_desktop_rs::__vemakuia_applet_main),
        "vemakuia-devices" | "vemakuia-devices-rs" => Some(vemakuia_devices_rs::__vemakuia_applet_main),
        "vemakuia-devmgr" | "vemakuia-devmgr-rs" => Some(vemakuia_devmgr_rs::__vemakuia_applet_main),
        "vemakuia-diskmgmt" | "vemakuia-diskmgmt-rs" | "vemakuia-usbwriter" | "vemakuia-usbwriter-rs" => Some(vemakuia_diskmgmt_rs::__vemakuia_applet_main),
        "vemakuia-edge-grab" | "vemakuia-edge-grab-rs" => Some(vemakuia_edge_grab_rs::__vemakuia_applet_main),
        "vemakuia-eventviewer" | "vemakuia-eventviewer-rs" => Some(vemakuia_eventviewer_rs::__vemakuia_applet_main),
        "vemakuia-explorer" | "vemakuia-explorer-rs" | "vemakuia-copydialog" => Some(vemakuia_explorer_rs::__vemakuia_applet_main),
        "vemakuia-filedialog" | "vemakuia-filedialog-rs" => Some(vemakuia_filedialog_rs::__vemakuia_applet_main),
        "vemakuia-firewall" | "vemakuia-firewall-rs" => Some(vemakuia_firewall_rs::__vemakuia_applet_main),
        "vemakuia-fontmgr" | "vemakuia-fontmgr-rs" | "vemakuia-fontview" => Some(vemakuia_fontmgr_rs::__vemakuia_applet_main),
        "vemakuia-greeter" | "vemakuia-greeter-rs" => Some(vemakuia_greeter_rs::__vemakuia_applet_main),
        "vemakuia-hwsetup" | "vemakuia-hwsetup-rs" => Some(vemakuia_hwsetup_rs::__vemakuia_applet_main),
        "vemakuia-keybinder" | "vemakuia-keybinder-rs" => Some(vemakuia_keybinder_rs::__vemakuia_applet_main),
        "vemakuia-lockscreen" | "vemakuia-lockscreen-rs" => Some(vemakuia_lockscreen_rs::__vemakuia_applet_main),
        "vemakuia-msinfo" | "vemakuia-msinfo-rs" => Some(vemakuia_msinfo_rs::__vemakuia_applet_main),
        "vemakuia-network-agent" | "vemakuia-network-agent-rs" => Some(vemakuia_network_agent_rs::__vemakuia_applet_main),
        "vemakuia-network" | "vemakuia-network-rs" => Some(vemakuia_network_rs::__vemakuia_applet_main),
        "vemakuia-osd" | "vemakuia-osd-rs" => Some(vemakuia_osd_rs::__vemakuia_applet_main),
        "vemakuia-polkit-agent" | "vemakuia-polkit-agent-rs" => Some(vemakuia_polkit_agent_rs::__vemakuia_applet_main),
        "vemakuia-power" | "vemakuia-power-rs" => Some(vemakuia_power_rs::__vemakuia_applet_main),
        "vemakuia-programs" | "vemakuia-programs-rs" => Some(vemakuia_programs_rs::__vemakuia_applet_main),
        "vemakuia-project" | "vemakuia-project-rs" => Some(vemakuia_project_rs::__vemakuia_applet_main),
        "vemakuia-run" | "vemakuia-run-rs" => Some(vemakuia_run_rs::__vemakuia_applet_main),
        "vemakuia-search-ui" | "vemakuia-search-ui-rs" | "vemakuia-search" => Some(vemakuia_search_ui_rs::__vemakuia_applet_main),
        "vemakuia-searchd" | "vemakuia-searchd-rs" | "vemakuia-search-daemon" => Some(vemakuia_searchd_rs::__vemakuia_applet_main),
        "vemakuia-security" | "vemakuia-security-rs" => Some(vemakuia_security_rs::__vemakuia_applet_main),
        "vemakuia-services" | "vemakuia-services-rs" => Some(vemakuia_services_rs::__vemakuia_applet_main),
        "vemakuia-settings" | "vemakuia-settings-rs" => Some(vemakuia_settings_rs::__vemakuia_applet_main),
        "vemakuia-shell" | "vemakuia-shell-rs" => Some(vemakuia_shell_rs::__vemakuia_applet_main),
        "vemakuia-snip" | "vemakuia-snip-rs" => Some(vemakuia_snip_rs::__vemakuia_applet_main),
        "vemakuia-sound" | "vemakuia-sound-rs" => Some(vemakuia_sound_rs::__vemakuia_applet_main),
        "vemakuia-startmenu" | "vemakuia-startmenu-rs" => Some(vemakuia_startmenu_rs::__vemakuia_applet_main),
        "vemakuia-startup" | "vemakuia-startup-rs" => Some(vemakuia_startup_rs::__vemakuia_applet_main),
        "vemakuia-studio" | "vemakuia-studio-rs" => Some(vemakuia_studio_rs::__vemakuia_applet_main),
        "vemakuia-syscheck" | "vemakuia-syscheck-rs" => Some(vemakuia_syscheck_rs::__vemakuia_applet_main),
        "vemakuia-sysprop" | "vemakuia-sysprop-rs" => Some(vemakuia_sysprop_rs::__vemakuia_applet_main),
        "vemakuia-taskbar" | "vemakuia-taskbar-rs" => Some(vemakuia_taskbar_rs::__vemakuia_applet_main),
        "vemakuia-taskmgr" | "vemakuia-taskmgr-rs" => Some(vemakuia_taskmgr_rs::__vemakuia_applet_main),
        "vemakuia-terminal" | "vemakuia-terminal-rs" => Some(vemakuia_terminal_rs::__vemakuia_applet_main),
        "vemakuia-tray" | "vemakuia-tray-rs" => Some(vemakuia_tray_rs::__vemakuia_applet_main),
        "vemakuia-window-memory" | "vemakuia-window-memory-rs" => Some(vemakuia_window_memory_rs::__vemakuia_applet_main),
        "vemakuia-devicesd" | "vemakuia-devicesd-rs" => Some(|| vemakuia_devices_rs::devicesd_main(vemakuia_watchers_rs::applets::devicesd::__vemakuia_applet_main)),
        "vemakuia-evtwatch" | "vemakuia-evtwatch-rs" => Some(vemakuia_watchers_rs::applets::evtwatch::__vemakuia_applet_main),
        "vemakuia-fmproxy" | "vemakuia-fmproxy-rs" => Some(vemakuia_watchers_rs::applets::fmproxy::__vemakuia_applet_main),
        "vemakuia-input-guard" | "vemakuia-input-guard-rs" => Some(vemakuia_watchers_rs::applets::input_guard::__vemakuia_applet_main),
        "vemakuia-lockscreend" | "vemakuia-lockscreend-rs" => Some(vemakuia_watchers_rs::applets::lockscreend::__vemakuia_applet_main),
        "vemakuia-powerd" | "vemakuia-powerd-rs" => Some(vemakuia_watchers_rs::applets::powerd::__vemakuia_applet_main),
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
    env::set_var("VEMAKUIA_SHELL_APPLET", applet_name);
    env::set_var("VEMAKUIA_SHELL_APPLET_PID", &pid_str);
    set_proc_comm(applet_name);
    entry()
}

fn install_symlinks(dir: &Path, target: &Path) -> ExitCode {
    if let Err(e) = std::fs::create_dir_all(dir) {
        errln!("vemakuia-shell-bin: cannot create {}: {e}", dir.display());
        return ExitCode::from(1);
    }
    let mut created = 0usize;
    for &name in APPLETS {
        let link_path = dir.join(name);
        if link_path.exists() || link_path.symlink_metadata().is_ok() {
            if let Err(e) = std::fs::remove_file(&link_path) {
                errln!("vemakuia-shell-bin: cannot replace {}: {e}", link_path.display());
                return ExitCode::from(1);
            }
        }
        if let Err(e) = symlink(target, &link_path) {
            errln!("vemakuia-shell-bin: cannot symlink {} -> {}: {e}", link_path.display(), target.display());
            return ExitCode::from(1);
        }
        created += 1;
    }
    outln!("installed {created} symlinks in {} -> {}", dir.display(), target.display());
    ExitCode::SUCCESS
}

fn print_help() {
    outln!("vemakuia-shell-bin {} — VemakuiaOS multi-call binary ({} applets)", env!("CARGO_PKG_VERSION"), APPLETS.len());
    outln!("Usage:");
    outln!("  vemakuia-shell-bin <applet> [args...]");
    outln!("  vemakuia-shell-bin --list");
    outln!("  vemakuia-shell-bin --install-symlinks <dir> [--target <bin-path>]");
    outln!("  <symlink-name> [args...]");
}

fn main() -> ExitCode {
    install_closed_pipe_exit();
    let args: Vec<String> = env::args().collect();
    let argv0_base = args
        .first()
        .and_then(|s| Path::new(s).file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("vemakuia-shell-bin");

    // 1. Direct symlink invocation (e.g. /usr/bin/vemakuia-taskbar, /usr/bin/vemakuia-explorer)
    if let Some(entry) = lookup_applet(argv0_base) {
        return dispatch(argv0_base, entry);
    }

    // 2. Built-in multi-call CLI flags when invoked directly as vemakuia-shell-bin
    let arg1 = args.get(1).map(String::as_str);
    match arg1 {
        None | Some("--help" | "-h") => {
            print_help();
            return ExitCode::SUCCESS;
        }
        Some("--version" | "-V") => {
            outln!("vemakuia-shell-bin {} ({} applets)", env!("CARGO_PKG_VERSION"), APPLETS.len());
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
                errln!("vemakuia-shell-bin: --install-symlinks requires a target directory");
                return ExitCode::from(2);
            };
            let target = if args.get(3).map(String::as_str) == Some("--target") {
                match args.get(4) {
                    Some(t) => std::path::PathBuf::from(t),
                    None => {
                        errln!("vemakuia-shell-bin: --target requires a path");
                        return ExitCode::from(2);
                    }
                }
            } else {
                env::current_exe().unwrap_or_else(|_| std::path::PathBuf::from("/usr/lib/vemakuia-os/vemakuia-shell-bin"))
            };
            return install_symlinks(Path::new(dir), &target);
        }
        Some(sub) => {
            // 3. Explicit subcommand dispatch (`vemakuia-shell-bin vemakuia-calc --status`):
            //    re-exec /proc/self/exe in-place with argv[0]=<subcommand> and args[2..]
            //    so every applet sees identical std::env::args() without shifting!
            if lookup_applet(sub).is_some() {
                let exe = env::current_exe().unwrap_or_else(|_| std::path::PathBuf::from("/proc/self/exe"));
                let err = Command::new(exe).arg0(sub).args(&args[2..]).exec();
                errln!("vemakuia-shell-bin: exec failed for {sub}: {err}");
                return ExitCode::from(126);
            }
        }
    }

    // 4. Direct self-reexec fallback: if a running applet called Command::new(current_exe()),
    //    its direct child inherits VEMAKUIA_SHELL_APPLET + VEMAKUIA_SHELL_APPLET_PID == getppid().
    if let (Ok(parent_applet), Ok(parent_pid_s)) = (env::var("VEMAKUIA_SHELL_APPLET"), env::var("VEMAKUIA_SHELL_APPLET_PID")) {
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

    errln!("vemakuia-shell-bin: unknown applet '{}'. Run `vemakuia-shell-bin --list`.", arg1.unwrap_or(argv0_base));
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
        assert_eq!(APPLETS.len(), 69, "expected 69 applets, got {}", APPLETS.len());
        let mut seen = std::collections::BTreeSet::new();
        for &name in APPLETS {
            assert!(seen.insert(name), "duplicate applet name: {name}");
            assert!(lookup_applet(name).is_some(), "missing dispatch arm for {name}");
        }
        // Also check -rs suffixes resolve cleanly
        assert!(lookup_applet("vemakuia-taskbar-rs").is_some());
        assert!(lookup_applet("vemakuia-powerd-rs").is_some());
        assert!(lookup_applet("vemakuia-input-guard-rs").is_some());
        assert!(lookup_applet("vemakuia-polkit-agent-rs").is_some());
        assert!(lookup_applet("vemakuia-shell-rs").is_some());
        assert!(lookup_applet("vemakuia-archive-rs").is_some());
        assert!(lookup_applet("vemakuia-arcworker-rs").is_some());
    }
}
