//! System Properties (`thanksos-sysprop-rs`) — 1:1 native Rust drop-in replacement for `thanksos-sysprop`.

mod envd;
mod i18n;
mod idle;
mod keymap;
mod palette;
mod rules;
mod sysbus;
mod remote_ssh;
mod ssh_connect;
mod ssh_firewall;
mod ssh_install;
#[cfg(test)]
mod test_bus;
mod sysinfo;
mod ui_dialogs;
mod ui_main;
mod widgets;

use thanksos_common_rs::cli;
use thanksos_common_rs::config;
use thanksos_common_rs::ipc::{self, AskResult, InstanceLock, LineServer};
use thanksos_common_rs::shm_surface;
use thanksos_common_rs::theme::{self, ThemeTarget};
use serde_json::{json, Value};
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

const APP: &str = "thanksos-sysprop";

const HELP: &str = r#"System Properties (sysdm.cpl) for ThanksOS.

    thanksos-sysprop [--tab name|hardware|advanced|protection|remote]
                                     System Properties on that tab (default: Computer Name)
    thanksos-sysprop --env               Environment Variables on their own
    thanksos-sysprop --performance | --startup | --profiles
                                     Performance Options / Startup and Recovery / User Profiles
    thanksos-sysprop --list [--json] [--values]
                                     computer name, boot menu, variables, backups, swap, profiles
    thanksos-sysprop --mitigations [--json]
                                     CPU security mitigations state (Current Boot vs Next Boot)
    thanksos-sysprop --set-mitigations on|off [--json]
                                     toggle CPU security mitigations via the polkit root helper
    thanksos-sysprop --signin --sh|--check
                                     sign-in environment.d importer
    thanksos-sysprop --status            JSON: running, tab, dialogs, helper, theme fields
    thanksos-sysprop --get KEY | --set KEY=VALUE [...] | --keys [--json]
    thanksos-sysprop --quit              close the open window
    thanksos-sysprop --standalone        run isolated without single-instance hand-over

Keys: theme (follow, dark, light), import_all (true/false).
Exit codes: 0 done, 1 refused / not readable, 2 usage."#;

fn stopped_state() -> serde_json::Map<String, Value> {
    let cfg = config::read(&ui_main::settings_path());
    let setting = cfg
        .get("theme")
        .and_then(Value::as_str)
        .unwrap_or("follow");
    let mut m = theme::status_fields(ThemeTarget::Apps);
    m.insert("visible".into(), json!(false));
    m.insert("theme_setting".into(), json!(setting));
    m.insert("has_light".into(), json!(true));
    m
}

fn cmd_list(args: &[String]) -> i32 {
    let mut want_json = false;
    let mut want_values = false;
    for a in args {
        match a.as_str() {
            "--json" => want_json = true,
            "--values" => want_values = true,
            other => {
                eprintln!("{APP}: unknown option {other} for --list");
                return cli::USAGE;
            }
        }
    }
    let cfg = config::read(&ui_main::settings_path());
    let import_all = cfg.get("import_all").and_then(Value::as_bool).unwrap_or(true);
    let data = sysinfo::build_listing(want_values, import_all);
    if want_json {
        println!("{}", serde_json::to_string_pretty(&data).unwrap_or_default());
    } else {
        sysinfo::print_listing(&data);
    }
    cli::OK
}

fn cmd_mitigations(args: &[String]) -> i32 {
    let mut want_json = false;
    for a in args {
        if a == "--json" {
            want_json = true;
        } else {
            eprintln!("{APP}: unknown option {a} for --mitigations");
            return cli::USAGE;
        }
    }
    let st = sysinfo::mitigations();
    if want_json {
        println!("{}", serde_json::to_string_pretty(&st).unwrap_or_default());
    } else {
        println!("Current Boot: {}", st.current_label);
        println!("Next Boot:    {}", st.next_label);
        if st.pending_reboot {
            println!("Pending:      reboot required for change to take effect");
        }
        println!(
            "Hardware:     {} entries ({} mitigated, {} vulnerable, {} not affected)",
            st.summary.total, st.summary.mitigated, st.summary.vulnerable, st.summary.not_affected
        );
    }
    cli::OK
}

fn cmd_set_mitigations(args: &[String]) -> i32 {
    let mut want_json = false;
    let mut rest = Vec::new();
    for a in args {
        if a == "--json" {
            want_json = true;
        } else {
            rest.push(a.as_str());
        }
    }
    if rest.len() != 1 || !matches!(rest[0], "on" | "off") {
        eprintln!("{APP}: --set-mitigations expects on or off");
        return cli::USAGE;
    }
    if let Some(why) = sysbus::gate() {
        eprintln!("{APP}: {why}");
        return cli::REFUSED;
    }
    let enabled = rest[0] == "on";
    let helper = sysbus::HelperClient;
    let st = match helper.mitigations() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{APP}: {}", e.message);
            return cli::REFUSED;
        }
    };
    let res = match helper.set_mitigations(enabled, &st.base) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{APP}: {}", e.message);
            return cli::REFUSED;
        }
    };
    if want_json {
        println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
    } else {
        let nxt = res
            .get("state")
            .and_then(|s| s.get("next_label"))
            .and_then(Value::as_str)
            .unwrap_or(if enabled {
                "On — Safe Default"
            } else {
                "Off — Max Performance"
            });
        if res.get("changed").and_then(Value::as_bool).unwrap_or(false) {
            println!("Next Boot set to: {nxt} (reboot required)");
        } else {
            println!("Already {nxt}");
        }
    }
    cli::OK
}

fn cmd_signin(args: &[String]) -> i32 {
    let cfg = config::read(&ui_main::settings_path());
    let import_all = cfg.get("import_all").and_then(Value::as_bool).unwrap_or(true);
    let env_map = sysinfo::session_env();
    match args.first().map(String::as_str) {
        Some("--sh") => {
            let r = envd::signin_compute(&env_map, import_all, None);
            for (k, v) in &r.exports_map {
                println!("export {}={}", k, envd::sh_quote(v));
            }
            cli::OK
        }
        Some("--check") => {
            let r = envd::signin_compute(&env_map, import_all, None);
            let out = json!({
                "import_all": r.import_all,
                "export": r.export,
                "skipped": r.skipped,
                "path_before": r.path_before,
                "path_after": r.path_after,
            });
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
            cli::OK
        }
        _ => {
            eprintln!("{APP}: --signin expects --sh or --check");
            cli::USAGE
        }
    }
}

fn run_main() -> i32 {
    shm_surface::configure_glibc_allocator();
    let args: Vec<String> = env::args().skip(1).collect();

    if matches!(args.first().map(String::as_str), Some("--help" | "-h")) {
        println!("{HELP}");
        return cli::OK;
    }

    let sock = ipc::socket_path(APP, false);
    if let Some(first) = args.first() {
        if cli::HOOKS.contains(&first.as_str()) {
            let keys = ui_main::app_keys();
            let mut stdout = std::io::stdout();
            let mut stderr = std::io::stderr();
            if let Some(rc) = cli::run_hooks(
                &args,
                APP,
                &keys,
                Some(&sock),
                &ui_main::settings_path(),
                true,
                stopped_state,
                || ipc::lock_pid(APP),
                &mut stdout,
                &mut stderr,
            ) {
                return rc;
            }
        }
        match first.as_str() {
            "--list" => return cmd_list(&args[1..]),
            "--mitigations" => return cmd_mitigations(&args[1..]),
            "--set-mitigations" => return cmd_set_mitigations(&args[1..]),
            "--signin" => return cmd_signin(&args[1..]),
            "--quit" => {
                let _ = ipc::ask(&sock, "QUIT", Duration::from_secs(3));
                return cli::OK;
            }
            _ => {}
        }
    }

    // Parse GUI flags
    let mut standalone = false;
    let mut shot_path: Option<PathBuf> = None;
    let mut target = ui_main::LaunchTarget::Tab(0);
    let mut wire_line = "TAB\tname".to_string();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--standalone" => {
                standalone = true;
                i += 1;
            }
            "--shot" => {
                let Some(p) = args.get(i + 1) else {
                    eprintln!("{APP}: --shot needs a file path");
                    return cli::USAGE;
                };
                shot_path = Some(PathBuf::from(p));
                standalone = true;
                i += 2;
            }
            "--tab" => {
                let Some(t) = args.get(i + 1) else {
                    eprintln!("{APP}: --tab needs one of {}", ui_main::TABS.join(", "));
                    return cli::USAGE;
                };
                let Some(idx) = ui_main::TABS.iter().position(|&x| x == t.as_str()) else {
                    eprintln!("{APP}: --tab needs one of {}", ui_main::TABS.join(", "));
                    return cli::USAGE;
                };
                target = ui_main::LaunchTarget::Tab(idx);
                wire_line = format!("TAB\t{t}");
                i += 2;
            }
            "--env" => {
                target = ui_main::LaunchTarget::Dialog("env".into());
                wire_line = "OPEN\tenv".into();
                i += 1;
            }
            "--performance" => {
                target = ui_main::LaunchTarget::Dialog("performance".into());
                wire_line = "OPEN\tperformance".into();
                i += 1;
            }
            "--startup" => {
                target = ui_main::LaunchTarget::Dialog("startup".into());
                wire_line = "OPEN\tstartup".into();
                i += 1;
            }
            "--profiles" => {
                target = ui_main::LaunchTarget::Dialog("profiles".into());
                wire_line = "OPEN\tprofiles".into();
                i += 1;
            }
            other => {
                eprintln!("{APP}: unknown argument {other} (see --help)");
                return cli::USAGE;
            }
        }
    }

    if !standalone {
        match ipc::ask(&sock, &wire_line, Duration::from_secs(5)) {
            AskResult::Reply(r) => {
                if let Some(err) = r.strip_prefix("ERR ") {
                    eprintln!("{APP}: {err}");
                    return cli::REFUSED;
                }
                return cli::OK;
            }
            AskResult::NoReply => {
                eprintln!("{APP}: the open System Properties window does not answer");
                return cli::REFUSED;
            }
            AskResult::NoServer => {}
        }

        let lock = match InstanceLock::acquire_app(APP) {
            Ok(Some(l)) => l,
            Ok(None) => {
                return if ipc::hand_over(
                    &sock,
                    &wire_line,
                    Duration::from_secs(5),
                    Duration::from_secs(5),
                )
                .is_some()
                {
                    cli::OK
                } else {
                    cli::REFUSED
                };
            }
            Err(e) => {
                eprintln!("{APP}: lock error: {e}");
                return cli::REFUSED;
            }
        };
        let mut server = match LineServer::bind(&sock) {
            Ok(Some(s)) => s,
            Ok(None) => {
                return if ipc::hand_over(
                    &sock,
                    &wire_line,
                    Duration::from_secs(5),
                    Duration::from_secs(5),
                )
                .is_some()
                {
                    cli::OK
                } else {
                    cli::REFUSED
                };
            }
            Err(e) => {
                eprintln!("{APP}: socket error: {e}");
                return cli::REFUSED;
            }
        };
        let rc = match ui_main::run_gui(target, Some(&mut server), None) {
            Ok(code) => code,
            Err(e) => {
                eprintln!("{APP}: {e}");
                cli::REFUSED
            }
        };
        drop(server);
        drop(lock);
        return rc;
    }

    match ui_main::run_gui(target, None, shot_path.as_deref()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("{APP}: {e}");
            cli::REFUSED
        }
    }
}

pub fn __thanksos_applet_main() -> std::process::ExitCode {
    std::process::Termination::report(__thanksos_orig_main())
}

fn __thanksos_orig_main() -> ExitCode  {
    i18n::reload();
    ExitCode::from((run_main() & 0xff) as u8)
}

#[cfg(test)]
#[path = "../tests/unit/src/lib__tests.rs"]
mod tests;
