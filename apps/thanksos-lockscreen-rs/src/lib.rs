//! `thanksos-lockscreen-rs`: Native Rust Lock Screen UI, Fail-Closed Auth Relay & Locker Daemon.
//!
//! 1:1 drop-in contract & pixel parity with `thanksos-lockscreen`:
//! - Curtain clock/date/wallpaper UI + acrylic blurred sign-in screen + strict 90° sharp
//!   3×3 THANKSOS emblem (`dialogs::draw_thanksos_logo_3x3`) + Accessibility & Power menus.
//! - Fail-closed `xsecurelock` / `authproto_pam` integration (`--auth`, `--saver`, `--run-locker`).
//! - Resident fail-closed logind watcher daemon (`--daemon`, `PrepareForSleep` delay inhibitor,
//!   `Session.Lock`/`Session.Unlock` strictly filtered to own session, idle lock, `was-locked`).
//! - Interactive zero-grab preview window (`--preview`, `xcursor::CursorManager`, F1 About dialog).
//! - All 14 settings keys (`--status`, `--get`, `--set`, `--keys [--json]`, `--quit`, `--version`).

mod auth;
mod daemon;
mod dm_switch;
mod graphics;
mod idle_inhibit;
mod layout_switch;
mod locker;
mod settings;
mod strings;
mod ui_app;
mod view;
mod x11_util;

use thanksos_common_rs::cli;
use thanksos_common_rs::i18n;
use thanksos_common_rs::ipc::{self, AskResult};
use thanksos_common_rs::paths;
use settings::{APP, VERSION};
use std::env;
use std::io;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const HELP: &str = "\
thanksos-lockscreen: lock screen UI, fail-closed auth relay, locker runner, and resident daemon.

  thanksos-lockscreen --lock            lock now (the daemon does it; without a daemon this process does)
  thanksos-lockscreen --switch-user     lock now, wait for verified lock, then switch to greeter
  thanksos-lockscreen --preview         the lock screen in an ordinary window: no grab, no PAM
  thanksos-lockscreen --status          JSON: settings in force, the core, last lock / unlock, errors
  thanksos-lockscreen --get KEY | --set KEY VALUE | --set K1=V1 K2=V2
  thanksos-lockscreen --keys [--json]   list all 14 settings keys and defaults
  thanksos-lockscreen --daemon          resident: logind Lock, idle lock, lock before sleep inhibitor
  thanksos-lockscreen --run-locker      fail-closed xsecurelock runner
  thanksos-lockscreen --saver           xsecurelock saver module (reads XSCREENSAVER_WINDOW)
  thanksos-lockscreen --auth            fail-closed xsecurelock auth module (relays to authproto_pam)
  thanksos-lockscreen --demo STATE [--time \"YYYY-MM-DD HH:MM\"] [--user NAME] [--shot PNG] [--hard-pixel]
  thanksos-lockscreen --quit            stop the running daemon
  thanksos-lockscreen --restart         restart the running daemon via systemd-run
  thanksos-lockscreen --version         print version
On the live USB session (`boot=casper`) --lock and --daemon do nothing (exit 0).
Exit codes: 0 done, 1 refused / failed, 2 wrong usage.";

fn print_help() {
    println!("{HELP}");
    println!("\nSettings:");
    let table = settings::key_table();
    for name in table.setting_names() {
        if let Some(spec) = table.get(name) {
            let def = serde_json::to_string(&spec.default_value()).unwrap_or_else(|_| "null".into());
            println!(
                "  {:<20} {:<28} default {:<10} {}",
                name,
                spec.takes(),
                def,
                spec.help_text()
            );
        }
    }
}

fn cmd_restart() -> i32 {
    if cfg!(test) || paths::in_automation() || paths::in_test() {
        eprintln!("{APP}: --restart refused inside an automation or test session");
        return cli::REFUSED;
    }
    if settings::is_live_session() {
        eprintln!("{APP}: the live session is never locked (--restart does nothing here)");
        return cli::OK;
    }
    let sock_path = settings::daemon_socket_path();
    let _ = ipc::ask(&sock_path, "QUIT", Duration::from_secs(3));
    let stop_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < stop_deadline {
        if ipc::ask(&sock_path, ipc::PING, Duration::from_millis(200)) == AskResult::NoServer {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    let argv = paths::self_exec_argv(APP);
    let mut cmd = Command::new("systemd-run");
    cmd.args([
        "--user",
        "--collect",
        &format!("--unit={APP}"),
        "--property=Restart=on-failure",
        "--description=THANKSOS Lock Screen Daemon",
        "--",
    ]);
    cmd.args(&argv);
    cmd.arg("--daemon")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let status = cmd.output();

    match status {
        Ok(o) if o.status.success() => {}
        Ok(o) => {
            eprintln!(
                "{APP}: restart failed: {}",
                String::from_utf8_lossy(&o.stderr).trim()
            );
            return cli::REFUSED;
        }
        Err(e) => {
            eprintln!("{APP}: restart failed: systemd-run: {e}");
            return cli::REFUSED;
        }
    }

    let start_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < start_deadline {
        if ipc::ask(&sock_path, ipc::PING, Duration::from_millis(250))
            == AskResult::Reply("PONG".into())
        {
            println!("{APP}: restarted: systemd user unit {APP}");
            return cli::OK;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    eprintln!("{APP}: restart failed: daemon did not answer PING");
    cli::REFUSED
}

fn lock_now() -> i32 {
    if settings::is_live_session() {
        eprintln!("{APP}: the live session is never locked (--lock does nothing here)");
        return 0;
    }
    if let Some(pid) = daemon::daemon_pid() {
        unsafe {
            if libc::kill(pid as libc::pid_t, libc::SIGUSR1) == 0 {
                return 0;
            }
        }
    }
    let test_mode = settings::lock_env_var("TEST_LOCK").as_deref() == Some("1");
    locker::run_locker(test_mode, 10.0)
}

/// Fail-closed switch-user flow: trigger lock, poll until a verified `locked-<pid>` marker
/// exists in `marker_dir` (refusing `locking-<pid>` or timeout), and only then invoke `switch_fn`.
pub(crate) fn switch_user_with<F, G>(
    marker_dir: &std::path::Path,
    uid: u32,
    timeout: Duration,
    trigger_lock: F,
    switch_fn: G,
) -> Result<(), String>
where
    F: FnOnce() -> Result<(), String>,
    G: FnOnce() -> Result<(), String>,
{
    if !thanksos_common_rs::lockwatch::dir_has_verified_locked_marker(marker_dir, uid) {
        trigger_lock()?;
        let deadline = Instant::now() + timeout;
        while !thanksos_common_rs::lockwatch::dir_has_verified_locked_marker(marker_dir, uid) {
            if Instant::now() >= deadline {
                return Err(
                    "timed out waiting for verified lock marker; refusing unlocked VT switch".into(),
                );
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
    switch_fn()
}

fn switch_user() -> i32 {
    if settings::is_live_session() {
        eprintln!("{APP}: --switch-user refused on live session (cannot verify lock)");
        return 1;
    }
    // Without a display manager that serves switch-to-greeter there is nothing to switch to:
    // refuse before locking anything.
    // The same executable the lock UI would run, resolved the same way for probe and switch.
    let dm_tool = ui_app::dm_tool_path();
    if !dm_switch::switch_to_greeter_available(&dm_tool) {
        eprintln!(
            "{APP}: --switch-user: no display manager owns {} (switching is unavailable)",
            dm_switch::DM_BUS_NAME
        );
        return 1;
    }
    let rdir = settings::runtime_dir();
    let uid = paths::effective_uid();
    let res = switch_user_with(
        &rdir,
        uid,
        Duration::from_secs(5),
        || {
            if let Some(pid) = daemon::daemon_pid() {
                if unsafe { libc::kill(pid as libc::pid_t, libc::SIGUSR1) } == 0 {
                    return Ok(());
                }
            }
            let sock = settings::daemon_socket_path();
            if let AskResult::Reply(r) = ipc::ask(&sock, "LOCK", Duration::from_millis(500)) {
                if r.starts_with("OK") {
                    return Ok(());
                }
            }
            let mut cmd = paths::self_command(APP);
            cmd.arg("--run-locker")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            paths::spawn_reaped(&mut cmd)
                .map(|_| ())
                .map_err(|e| format!("failed to spawn locker: {e}"))
        },
        || match dm_switch::run_switch_to_greeter(&dm_tool, dm_switch::SWITCH_TIMEOUT) {
            dm_switch::SwitchResult::Switched => Ok(()),
            dm_switch::SwitchResult::Failed(why) => Err(why),
        },
    );
    match res {
        Ok(()) => 0,
        Err(msg) => {
            eprintln!("{APP}: --switch-user: {msg}");
            1
        }
    }
}

fn parse_demo_args(args: &[String]) -> Result<ui_app::DemoOpts, String> {
    let mut state = String::new();
    let mut time_str = "2026-11-16 10:24".to_string();
    let mut user_override = None;
    let mut shot_path = None;
    let mut hard_pixel = false;
    let mut scale_override = None;
    let mut size_override = None;

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--demo" => {
                i += 1;
                if i >= args.len() {
                    return Err("--demo requires a state name".into());
                }
                state = args[i].clone();
            }
            "--time" => {
                i += 1;
                if i >= args.len() {
                    return Err("--time requires \"YYYY-MM-DD HH:MM\"".into());
                }
                time_str = args[i].clone();
            }
            "--user" => {
                i += 1;
                if i >= args.len() {
                    return Err("--user requires a display name".into());
                }
                user_override = Some(args[i].clone());
            }
            "--shot" => {
                i += 1;
                if i >= args.len() {
                    return Err("--shot requires an output PNG path".into());
                }
                shot_path = Some(PathBuf::from(&args[i]));
            }
            "--hard-pixel" => {
                hard_pixel = true;
            }
            "--scale" => {
                i += 1;
                if i >= args.len() {
                    return Err("--scale requires a number".into());
                }
                scale_override = args[i].parse::<f32>().ok().filter(|v| v.is_finite() && *v >= 0.5 && *v <= 4.0);
            }
            "--size" => {
                i += 1;
                if i >= args.len() {
                    return Err("--size requires WxH".into());
                }
                if let Some((ws, hs)) = args[i].split_once('x') {
                    if let (Ok(w), Ok(h)) = (ws.parse::<u32>(), hs.parse::<u32>()) {
                        size_override = Some((w.max(320), h.max(200)));
                    }
                }
            }
            other => return Err(format!("unknown --demo argument {other:?}")),
        }
        i += 1;
    }
    if state.is_empty() {
        return Err("--demo requires a state name".into());
    }
    Ok(ui_app::DemoOpts {
        state,
        time_str,
        user_override,
        shot_path,
        hard_pixel,
        scale_override,
        size_override,
    })
}

pub fn __thanksos_applet_main() -> std::process::ExitCode {
    __thanksos_orig_main();
    std::process::ExitCode::SUCCESS
}

fn __thanksos_orig_main() {
    let _ = i18n::reload_active_locale();
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        print_help();
        std::process::exit(2);
    }
    let first = args[0].as_str();
    if first == "-h" || first == "--help" {
        print_help();
        std::process::exit(0);
    }
    if first == "--version" || first == "-V" {
        println!("{VERSION}");
        std::process::exit(0);
    }

    let table = settings::key_table();
    let cfg_path = settings::config_path();
    let sock_path = settings::daemon_socket_path();

    if cli::HOOKS.contains(&first) {
        let mut out = io::stdout();
        let mut err = io::stderr();
        let rc = cli::run_hooks(
            &args,
            APP,
            &table,
            Some(&sock_path),
            &cfg_path,
            true,
            daemon::status_extra_map,
            daemon::daemon_pid,
            &mut out,
            &mut err,
        )
        .unwrap_or(2);
        std::process::exit(rc);
    }

    let rc = match first {
        "--demo" => match parse_demo_args(&args) {
            Ok(opts) => ui_app::run_demo(opts),
            Err(e) => {
                eprintln!("{APP}: {e}");
                2
            }
        },
        "--touch-ready" => {
            if args.len() != 2 {
                eprintln!("{APP}: --touch-ready requires a single file path");
                2
            } else {
                match locker::touch_ready_file(std::path::Path::new(&args[1])) {
                    Ok(()) => 0,
                    Err(e) => {
                        eprintln!("{APP}: --touch-ready failed: {e}");
                        1
                    }
                }
            }
        }
        _ if args.len() != 1 => {
            eprintln!("{APP}: {first} takes no arguments");
            2
        }
        "--lock" => lock_now(),
        "--switch-user" => switch_user(),
        "--run-locker" => {
            let test_mode = settings::lock_env_var("TEST_LOCK").as_deref() == Some("1");
            locker::run_locker(test_mode, 10.0)
        }
        "--auth" => auth::run_auth_module(),
        "--saver" => ui_app::run_saver(),
        "--preview" => ui_app::run_preview(),
        "--daemon" => daemon::run_daemon(),
        "--quit" => {
            let _ = ipc::ask(&sock_path, "QUIT", Duration::from_secs(2));
            0
        }
        "--restart" => cmd_restart(),
        other => {
            eprintln!("{APP}: unknown option {other} (see --help)");
            2
        }
    };
    std::process::exit(rc);
}

#[cfg(test)]
#[path = "../tests/unit/src/lib__tests.rs"]
mod tests;
