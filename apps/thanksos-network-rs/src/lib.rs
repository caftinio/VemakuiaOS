//! `thanksos-network-rs`: Native Rust drop-in rewrite of ThanksOS Network Settings & Network Connections.

mod actions;
mod consts;
mod diagnose;
mod draw;
mod gate;
mod icons;
mod ipconf;
mod keytext;
mod linkinfo;
mod listing;
mod model;
mod nm;
mod proxy;
mod qrcode;
mod regdomain;
mod render;
mod state;
mod theme;
mod ui;
mod wifi;

use consts as K;
use thanksos_common_rs::cli::{self, KeySpec, KeyTable};
use thanksos_common_rs::ipc::{self, AskResult};
use thanksos_common_rs::paths::{self, XdgKind};
use serde_json::json;
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

fn config_path() -> PathBuf {
    if let Ok(p) = env::var("THANKSOS_NETWORK_CONFIG") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    paths::xdg_base(XdgKind::Config)
        .join("thanksos")
        .join(K::ID)
        .join("settings.json")
}

fn sock_path() -> PathBuf {
    ipc::socket_path(K::APP, false)
}

fn key_table() -> KeyTable {
    let mut t = KeyTable::new();
    t.insert(
        "start_page",
        KeySpec::word(
            "status",
            &[
                "status", "ethernet", "wifi", "airplane", "vpn", "proxy",
            ],
            "page the main window opens on",
        ),
    );
    t.insert(
        "adapters_view",
        KeySpec::word(
            "tiles",
            &["tiles", "details"],
            "Network Connections: View > Tiles / Details",
        ),
    );
    t.insert(
        "show_hidden_adapters",
        KeySpec::bool(
            false,
            "Network Connections also lists loopback and helper devices",
        ),
    );
    t.insert("refresh", KeySpec::Action {
        help: "read NetworkManager again".to_string(),
    });
    t
}

fn usage_text() -> &'static str {
    "    thanksos-network [--page status|ethernet|wifi|airplane|vpn|proxy|adapters|reset]\n\
    thanksos-network --import FILE | --import-vpn FILE Add a VPN connection from a WireGuard / OpenVPN / plugin file\n\
    thanksos-network --properties NAME|UUID|IFACE      Properties of a connection profile\n\
    thanksos-network --details IFACE                   Status of an adapter\n\
    thanksos-network --local-ip [--json]               Primary local IP address (read-only)\n\
    thanksos-network --list [--json]                   everything NetworkManager knows (read-only)\n\
    thanksos-network --plan WHAT ... [--json]          what a change would write and how it is warned about (read-only)\n\
    thanksos-network --status | --get KEY | --set KEY=VALUE [...] | --do refresh\n\
    thanksos-network --quit | --version | --help | --standalone | --shot FILE | --theme dark|light|follow\n\
    thanksos-network --agent-status | --agent-stop\n"
}

fn parse_window_args(args: &[String]) -> Result<ui::WindowRequest, String> {
    let mut req = ui::WindowRequest::default();
    let mut i = 0usize;
    while i < args.len() {
        let a = &args[i];
        if a == "--standalone" {
            req.standalone = true;
            i += 1;
            continue;
        }
        if matches!(
            a.as_str(),
            "--page" | "--properties" | "--details" | "--import-vpn" | "--import" | "--shot" | "--theme"
        ) {
            if i + 1 >= args.len() {
                return Err(format!("{a} needs a value"));
            }
            let v = args[i + 1].clone();
            match a.as_str() {
                "--page" => {
                    if !K::PAGES.contains(&v.as_str()) {
                        return Err(format!("--page is one of: {}", K::PAGES.join(", ")));
                    }
                    req.page = Some(v);
                }
                "--properties" => req.properties = Some(v),
                "--details" => req.details = Some(v),
                "--shot" => req.shot = Some(PathBuf::from(v)),
                "--theme" => {
                    if !matches!(v.as_str(), "dark" | "light" | "follow") {
                        return Err("--theme is one of: dark, light, follow".to_string());
                    }
                    req.theme_pin = Some(v);
                }
                _ => req.import_vpn = Some(v),
            }
            i += 2;
        } else if let Some(v) = a.strip_prefix("--page=") {
            if !K::PAGES.contains(&v) {
                return Err(format!("--page is one of: {}", K::PAGES.join(", ")));
            }
            req.page = Some(v.to_string());
            i += 1;
        } else if let Some(v) = a.strip_prefix("--shot=") {
            req.shot = Some(PathBuf::from(v));
            i += 1;
        } else if let Some(v) = a.strip_prefix("--theme=") {
            if !matches!(v, "dark" | "light" | "follow") {
                return Err("--theme is one of: dark, light, follow".to_string());
            }
            req.theme_pin = Some(v.to_string());
            i += 1;
        } else if let Some(v) = a
            .strip_prefix("--import=")
            .or_else(|| a.strip_prefix("--import-vpn="))
        {
            req.import_vpn = Some(v.to_string());
            i += 1;
        } else if !a.starts_with('-')
            && req.import_vpn.is_none()
            && (a.to_ascii_lowercase().ends_with(".ovpn")
                || a.to_ascii_lowercase().ends_with(".conf"))
        {
            req.import_vpn = Some(a.clone());
            i += 1;
        } else {
            return Err(format!("unknown argument {a:?}"));
        }
    }
    Ok(req)
}

fn run_agent_hook(flag: &str) -> i32 {
    let agent_app = format!("{}-agent", K::APP);
    let sock = ipc::socket_path(&agent_app, false);
    if flag == "--agent-status" {
        match ipc::ask(&sock, "STATUS", Duration::from_secs(2)) {
            AskResult::Reply(r) => {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&r) {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&v).unwrap_or(r)
                    );
                } else {
                    println!("{r}");
                }
                0
            }
            AskResult::NoReply => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "running": true,
                        "answering": false,
                        "pid": ipc::lock_pid(&agent_app).unwrap_or(0),
                    }))
                    .unwrap()
                );
                1
            }
            AskResult::NoServer => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "running": false,
                        "pid": ipc::lock_pid(&agent_app).unwrap_or(0),
                        "registered": false,
                        "pending": [],
                    }))
                    .unwrap()
                );
                1
            }
        }
    } else {
        match ipc::ask(&sock, "QUIT", Duration::from_secs(2)) {
            AskResult::Reply(_) => println!("stopped"),
            _ => println!("not running"),
        }
        0
    }
}

fn run(args: Vec<String>) -> i32 {
    let first = args.first().map(|s| s.as_str()).unwrap_or("");
    if first == "--help" || first == "-h" {
        print!("{}", usage_text());
        return 0;
    }
    if first == "--version" {
        println!("{} {}", K::NAME, K::VERSION);
        return 0;
    }
    if first == "--agent-status" || first == "--agent-stop" {
        return run_agent_hook(first);
    }
    if first == "--local-ip" {
        let mut as_json = false;
        for a in &args[1..] {
            if a == "--json" {
                as_json = true;
            } else {
                eprintln!("{} --local-ip: unknown option {a:?}", K::APP);
                return 2;
            }
        }
        let mut client = nm::NmClient::new();
        let snap = model::snapshot(&mut client);
        let ip = if snap.running {
            model::local_ip(&snap)
        } else {
            String::new()
        };
        if as_json {
            let ifaces = if snap.running {
                model::local_ips(&snap)
            } else {
                Vec::new()
            };
            let primary = ifaces.first().map(|e| e.iface.as_str());
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ip": ip,
                    "primary": primary,
                    "interfaces": ifaces,
                }))
                .unwrap()
            );
        } else if !ip.is_empty() {
            println!("{ip}");
        }
        return if ip.is_empty() { 1 } else { 0 };
    }
    if first == "--list" {
        let as_json = args[1..].iter().any(|a| a == "--json");
        let mut client = nm::NmClient::new();
        let snap = model::snapshot(&mut client);
        if as_json {
            println!(
                "{}",
                serde_json::to_string_pretty(&listing::as_json(&snap)).unwrap()
            );
        } else {
            println!("{}", listing::as_text(&snap));
        }
        return if snap.running { 0 } else { 1 };
    }
    if first == "--plan" {
        let as_json = args[1..].iter().any(|a| a == "--json");
        let words: Vec<String> = args[1..]
            .iter()
            .filter(|a| *a != "--json")
            .cloned()
            .collect();
        let mut client = nm::NmClient::new();
        let snap = model::snapshot(&mut client);
        if !snap.running {
            eprintln!(
                "{}: {}",
                K::APP,
                snap.error.as_deref().unwrap_or("NetworkManager is not running")
            );
            return 1;
        }
        match listing::plan(&snap, &words) {
            Ok(p) => {
                if as_json {
                    println!("{}", serde_json::to_string_pretty(&p).unwrap());
                } else {
                    println!("{}", listing::plan_text(&p));
                }
                if p.get("refused").and_then(|v| v.as_bool()).unwrap_or(false) {
                    1
                } else {
                    0
                }
            }
            Err(e) => {
                eprintln!("{} --plan: {e}", K::APP);
                2
            }
        }
    } else {
        let keys = key_table();
        let sock = sock_path();
        let cfg = config_path();
        if first == "--do" {
            let Some(act) = args.get(1) else {
                eprintln!("{} --do: missing action name", K::APP);
                return 2;
            };
            if act != "refresh" {
                eprintln!("{} --do: unknown action {act:?}", K::APP);
                return 2;
            }
            let cmd = if let Some(arg) = args.get(2) {
                format!("DO {act} {arg}")
            } else {
                format!("DO {act}")
            };
            return match ipc::ask(&sock, &cmd, Duration::from_secs(2)) {
                AskResult::Reply(r) if r.starts_with("OK") => 0,
                AskResult::Reply(r) => {
                    eprintln!("{}: {r}", K::APP);
                    1
                }
                _ => {
                    eprintln!("{}: not running", K::APP);
                    1
                }
            };
        }
        if let Some(rc) = cli::run_hooks(
            &args,
            K::APP,
            &keys,
            Some(&sock),
            &cfg,
            false,
            || {
                let mut m = serde_json::Map::new();
                m.insert("windows".into(), json!([]));
                m
            },
            || ipc::lock_pid(K::APP),
            &mut std::io::stdout(),
            &mut std::io::stderr(),
        ) {
            return rc;
        }
        if first == "--quit" {
            return match ipc::ask(&sock, "QUIT", Duration::from_secs(2)) {
                AskResult::Reply(_) => 0,
                _ => 1,
            };
        }
        let req = match parse_window_args(&args) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("{}: {e}\n{}", K::APP, usage_text());
                return 2;
            }
        };
        ui::run_gui(req, &cfg, &sock, &keys)
    }
}

pub fn __thanksos_applet_main() -> std::process::ExitCode {
    std::process::Termination::report(__thanksos_orig_main())
}

fn __thanksos_orig_main() -> ExitCode  {
    let _ = thanksos_common_rs::i18n::reload_active_locale();
    let args: Vec<String> = env::args().skip(1).collect();
    ExitCode::from(run(args).clamp(0, 255) as u8)
}

#[cfg(test)]
#[path = "../tests/unit/src/lib__tests.rs"]
mod tests;
