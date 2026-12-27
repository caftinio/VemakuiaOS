//! `thanksos-power-rs`: Control Panel Power Options (`powercfg.cpl`) + native resident
//! power-button & logind inhibitor handler for ThanksOS.

mod cooling;
mod countdown;
mod daemon;
mod gpu_tune;
mod guard;
mod icons;
mod idle_inhibit;
mod power;
#[cfg(test)]
mod test_fence;
mod theme;
mod ui;
mod xinput;

use serde_json::{json, Map, Value};
use std::env;
use std::path::PathBuf;
use ui::{Page, UiOpts};

const HELP: &str = "\
thanksos-power: Power Options for ThanksOS, and the resident power-button handler.

    thanksos-power                       open Power Options (also: powercfg.cpl, control powercfg.cpl)
    thanksos-power --page plans|edit|buttons|advanced
                                     open a specific Control Panel page
    thanksos-power --standalone          open window without single-instance handover
    thanksos-power --status              JSON: plan, button actions, times, inhibitor held, handler pid
    thanksos-power --get KEY             print effective setting (or plan, cooling_profile, <plan>.<key>)
    thanksos-power --set K=V [K=V ...]   validate and apply/save setting(s)
    thanksos-power --do ACTION           dispatch a power action (nothing|ask|display_off|sleep|hibernate|shutdown) to the handler
    thanksos-power --keys [--json]       the settings table (key, values, default, meaning)
    thanksos-power --plan [balanced|power-saver|performance|max-performance]
                                     print or set the power plan (persisted + power-profiles-daemon)
    thanksos-power --start | --restart   start/restart the handler unit thanksos-power.service
    thanksos-power --quit                stop the running handler cleanly
    thanksos-power --daemon              run the resident power-button & inhibitor handler
    thanksos-power --guard               schedule the post-stop power-key guard
    thanksos-power --guard-check         verify power-key holder and recover if needed
    thanksos-power --countdown           built-in 5-second shut-down notice, then logind PowerOff
    thanksos-power --shot FILE [--page P] [--theme dark|light] [--style classic|modern] [--show-extra] [--laptop-demo]
                                     render one frame to PNG and exit (testing/benchmarks)

Exit codes: 0 done, 1 refused / not possible, 2 usage, 3 automation read-only gate.";

fn usage(msg: Option<&str>) -> i32 {
    if let Some(m) = msg {
        eprintln!("thanksos-power: {m}");
    }
    eprintln!("{HELP}");
    2
}

fn split_plan_timeout_key(key: &str) -> Option<(String, &'static str)> {
    let parts: Vec<&str> = key.split('.').collect();
    let (p_raw, t_raw) = if parts.len() == 3 && parts[0] == "plan_timeouts" {
        (parts[1], parts[2])
    } else if parts.len() == 2 {
        (parts[0], parts[1])
    } else {
        return None;
    };
    let tkey = power::TIMEOUT_KEYS
        .iter()
        .copied()
        .find(|&k| k == t_raw)?;
    let p = power::normalize_plan(p_raw);
    if power::PLANS.contains(&p.as_str()) {
        Some((p, tkey))
    } else {
        None
    }
}

fn cmd_plan(rest: &[String]) -> i32 {
    if rest.is_empty() {
        let info = power::plans();
        let out = json!({
            "active": info.active,
            "offered": info.offered,
            "ppd_offered": info.ppd_offered,
            "drivers": info.drivers,
            "error": info.error,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&out).unwrap_or_else(|_| "{}".into())
        );
        return if info.active.is_some() { 0 } else { 1 };
    }
    if rest.len() != 1 {
        return usage(Some("--plan takes one name"));
    }
    if cooling::in_automation() {
        eprintln!("thanksos-power --plan: refused from an automation session");
        return 3;
    }
    let (ok, text) = power::set_plan_ex(&rest[0], Some(gpu_tune::TIMEOUT), true);
    if ok {
        println!("thanksos-power: plan {text}");
        0
    } else {
        eprintln!("thanksos-power: {text}");
        1
    }
}

fn cmd_get(rest: &[String]) -> i32 {
    if rest.len() != 1 {
        return usage(Some("--get takes one key"));
    }
    let k = rest[0].as_str();
    if k == "plan" {
        println!(
            "{}",
            serde_json::to_string(&power::plans().active).unwrap_or_else(|_| "null".into())
        );
        return 0;
    }
    if k == "cooling_profile" {
        println!(
            "{}",
            serde_json::to_string(&power::cooling_state(None).profile)
                .unwrap_or_else(|_| "null".into())
        );
        return 0;
    }
    if let Some((plan_name, tkey)) = split_plan_timeout_key(k) {
        let v = power::timeouts_for_plan(Some(&plan_name), None)
            .get(tkey)
            .cloned()
            .unwrap_or(Value::Null);
        println!("{}", serde_json::to_string(&v).unwrap_or_else(|_| "null".into()));
        return 0;
    }
    let st = power::settings(None, None);
    if let Some(v) = st.get(k) {
        println!("{}", serde_json::to_string(v).unwrap_or_else(|_| "null".into()));
        0
    } else {
        eprintln!("thanksos-power: unknown setting {k:?}");
        2
    }
}

fn cmd_set(rest: &[String]) -> i32 {
    if rest.is_empty() {
        return usage(Some("--set requires KEY=VALUE"));
    }
    if cooling::in_automation() {
        eprintln!("thanksos-power --set: refused from an automation session");
        return 3;
    }

    let pairs: Vec<(String, String)> = if rest.len() == 2 && !rest[0].contains('=') {
        vec![(rest[0].clone(), rest[1].clone())]
    } else if rest.iter().all(|a| a.contains('=')) {
        rest.iter()
            .filter_map(|a| a.split_once('=').map(|(k, v)| (k.to_string(), v.to_string())))
            .collect()
    } else {
        return usage(Some("--set expects KEY=VALUE [KEY=VALUE ...] or KEY VALUE"));
    };

    let mut normal = Map::new();
    let mut results = Map::new();
    for (k, v) in pairs {
        if k == "plan" {
            let (ok, text) = power::set_plan_ex(&v, Some(gpu_tune::TIMEOUT), true);
            if !ok {
                eprintln!("thanksos-power: {text}");
                return 1;
            }
            results.insert("plan".into(), json!(text));
        } else if k == "cooling_profile" {
            let (ok, text) = cooling::set_platform_profile(&v, None);
            if !ok {
                eprintln!("thanksos-power: {text}");
                return 1;
            }
            results.insert("cooling_profile".into(), json!(text));
        } else if let Some((plan_name, tkey)) = split_plan_timeout_key(&k) {
            let mut m = Map::new();
            m.insert(tkey.to_string(), json!(v));
            let (ok, text) = power::send_plan_timeouts(&plan_name, &m);
            if !ok {
                eprintln!("thanksos-power: {text}");
                return 1;
            }
            let updated = power::timeouts_for_plan(Some(&plan_name), None)
                .get(tkey)
                .cloned()
                .unwrap_or(Value::Null);
            results.insert(k, updated);
        } else {
            normal.insert(k, json!(v));
        }
    }

    if !normal.is_empty() {
        let (ok, text) = power::send_settings(&normal);
        if !ok {
            eprintln!("thanksos-power: {text}");
            return 1;
        }
        let st = power::settings(None, None);
        for k in normal.keys() {
            if let Some(val) = st.get(k) {
                results.insert(k.clone(), val.clone());
            }
        }
    }

    if results.len() == 1 {
        if let Some(only) = results.values().next() {
            println!("{}", serde_json::to_string(only).unwrap_or_else(|_| "null".into()));
        }
    } else {
        println!("{}", serde_json::to_string(&results).unwrap_or_else(|_| "{}".into()));
    }
    0
}

fn cmd_do(rest: &[String]) -> i32 {
    if rest.len() != 1 {
        return usage(Some("--do takes one action (nothing|ask|display_off|sleep|hibernate|shutdown)"));
    }
    if cooling::in_automation() {
        eprintln!("thanksos-power --do: refused from an automation session");
        return 3;
    }
    let action = rest[0].trim();
    const VALID_ACTIONS: &[&str] = &["nothing", "ask", "display_off", "sleep", "hibernate", "shutdown"];
    if !VALID_ACTIONS.contains(&action) {
        eprintln!(
            "thanksos-power --do: unknown action {:?} (expected one of: {})",
            action,
            VALID_ACTIONS.join(", ")
        );
        return 1;
    }
    let sock = power::daemon_socket_path();
    let cmd = format!("DO {action}");
    match thanksos_common_rs::ipc::ask(&sock, &cmd, std::time::Duration::from_secs(5)) {
        thanksos_common_rs::ipc::AskResult::Reply(r) => {
            if let Some(tail) = r.strip_prefix("OK") {
                let msg = tail.trim();
                if msg.is_empty() {
                    println!("OK");
                } else {
                    println!("{msg}");
                }
                0
            } else {
                let msg = r.trim().strip_prefix("ERR ").unwrap_or(r.trim());
                eprintln!("thanksos-power --do: {msg}");
                1
            }
        }
        thanksos_common_rs::ipc::AskResult::NoServer => {
            eprintln!("thanksos-power --do: handler is not running");
            1
        }
        thanksos_common_rs::ipc::AskResult::NoReply => {
            eprintln!("thanksos-power --do: handler did not answer");
            1
        }
    }
}

fn parse_ui_args(args: &[String]) -> Result<UiOpts, String> {
    let mut opts = UiOpts::default();
    let mut i = 0usize;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "powercfg.cpl" => i += 1,
            "control" => {
                if args.get(i + 1).map(String::as_str) != Some("powercfg.cpl") {
                    return Err("expected `control powercfg.cpl`".into());
                }
                i += 2;
            }
            "--standalone" => {
                opts.standalone = true;
                i += 1;
            }
            "--show-extra" => {
                opts.show_extra = true;
                i += 1;
            }
            "--laptop-demo" => {
                opts.laptop_demo = true;
                i += 1;
            }
            "--page" => {
                let Some(val) = args.get(i + 1) else {
                    return Err("--page takes one of: plans, edit, buttons, advanced".into());
                };
                opts.page = Page::from_str(val)
                    .ok_or_else(|| "--page takes one of: plans, edit, buttons, advanced".to_string())?;
                i += 2;
            }
            "--theme" => {
                let Some(val) = args.get(i + 1) else {
                    return Err("--theme takes dark or light".into());
                };
                opts.theme_override = match val.as_str() {
                    "light" => Some(true),
                    "dark" => Some(false),
                    _ => return Err("--theme takes dark or light".into()),
                };
                i += 2;
            }
            "--style" => {
                let Some(val) = args.get(i + 1) else {
                    return Err("--style takes classic or modern".into());
                };
                let style = thanksos_common_rs::theme::UiStyle::from_str_opt(val)
                    .ok_or_else(|| "--style takes classic or modern".to_string())?;
                opts.style_override = Some(style);
                i += 2;
            }
            "--shot" => {
                let Some(val) = args.get(i + 1) else {
                    return Err("--shot takes an output PNG path".into());
                };
                opts.shot = Some(PathBuf::from(val));
                i += 2;
            }
            other => return Err(format!("unknown option {other:?}")),
        }
    }
    Ok(opts)
}

fn run_main(args: &[String]) -> i32 {
    if args.is_empty() {
        return ui::run_ui(UiOpts::default());
    }
    let op = args[0].as_str();
    let rest = &args[1..];
    match op {
        "-h" | "--help" => {
            println!("{HELP}");
            0
        }
        "--status" => {
            if !rest.is_empty() {
                return usage(Some("--status takes no arguments"));
            }
            let st = power::full_status();
            println!(
                "{}",
                serde_json::to_string_pretty(&Value::Object(st)).unwrap_or_else(|_| "{}".into())
            );
            0
        }
        "--keys" => {
            let table = power::key_table();
            if rest.first().map(String::as_str) == Some("--json") {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&table.keys_json())
                        .unwrap_or_else(|_| "{}".into())
                );
            } else {
                println!("{}", table.markdown_table());
            }
            0
        }
        "--plan" => cmd_plan(rest),
        "--get" => cmd_get(rest),
        "--set" => cmd_set(rest),
        "--do" => cmd_do(rest),
        "--daemon" => {
            // The resident handler takes logind inhibitors and drives X blanking: an automation
            // session may only start it inside a hidden test run (which insists on a private bus).
            if cooling::in_automation() && !power::in_test() {
                eprintln!("thanksos-power --daemon: refused from an automation session (read-only)");
                return 3;
            }
            daemon::run_daemon()
        }
        "--start" => guard::start_or_restart(false),
        "--restart" => guard::start_or_restart(true),
        "--quit" => guard::quit_handler(),
        "--guard" => guard::run_guard(),
        "--guard-check" => guard::guard_check(),
        "--countdown" => {
            let mut shot: Option<PathBuf> = None;
            let mut theme_ov: Option<bool> = None;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--shot" => {
                        shot = rest.get(i + 1).map(PathBuf::from);
                        i += 2;
                    }
                    "--theme" => {
                        theme_ov = match rest.get(i + 1).map(String::as_str) {
                            Some("light") => Some(true),
                            Some("dark") => Some(false),
                            _ => None,
                        };
                        i += 2;
                    }
                    _ => i += 1,
                }
            }
            countdown::run_countdown(shot.as_deref(), theme_ov)
        }
        "powercfg.cpl" | "control" | "--page" | "--standalone" | "--shot" | "--theme"
        | "--style" | "--show-extra" | "--laptop-demo" => match parse_ui_args(args) {
            Ok(opts) => ui::run_ui(opts),
            Err(e) => usage(Some(&e)),
        },
        other => usage(Some(&format!("unknown option {other:?}"))),
    }
}

pub fn __thanksos_applet_main() -> std::process::ExitCode {
    __thanksos_orig_main();
    std::process::Termination::report(())
}

pub(crate) fn is_uk() -> bool {
    thanksos_common_rs::i18n::current_locale() == "uk"
}

#[inline]
pub(crate) fn tr_tpl(en: &'static str, uk_fallback: &'static str) -> &'static str {
    let translated = thanksos_common_rs::i18n::tr(en);
    if translated == en && is_uk() {
        uk_fallback
    } else {
        translated
    }
}

pub(crate) fn uk_plural(n: i64, one: &'static str, few: &'static str, many: &'static str) -> &'static str {
    let abs = n.abs() % 100;
    let ones = abs % 10;
    if (11..=19).contains(&abs) {
        many
    } else if ones == 1 {
        one
    } else if (2..=4).contains(&ones) {
        few
    } else {
        many
    }
}

fn __thanksos_orig_main() {
    let _ = thanksos_common_rs::i18n::reload_active_locale();
    let args: Vec<String> = env::args().skip(1).collect();
    std::process::exit(run_main(&args));
}

/// Every test in this crate that changes the process environment holds this lock.
#[cfg(test)]
pub(crate) static TEST_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
#[path = "../tests/unit/src/lib__tests.rs"]
mod tests;
