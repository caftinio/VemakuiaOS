//! Disk Cleanup (`vemakuia-cleanup-rs`) — native Rust X11 MIT-SHM 1:1 rewrite of `vemakuia-cleanup`.

mod categories;
mod cli;
mod dbus_client;
mod drives;
mod fmt_size;
mod gate;
mod guard;
mod icons;
mod model;
mod sense;
mod strings;
mod theme;
mod ui;

use std::env;
use std::process;

pub fn __vemakuia_applet_main() -> std::process::ExitCode {
    __vemakuia_orig_main();
    std::process::ExitCode::SUCCESS
}

fn __vemakuia_orig_main() {
    let _ = vemakuia_common_rs::i18n::reload_active_locale();
    let raw_args: Vec<String> = env::args().skip(1).collect();
    let parsed = match cli::parse_args(&raw_args) {
        Ok(p) => p,
        Err(code) => {
            eprintln!("{}", cli::USAGE);
            process::exit(code);
        }
    };
    if let Some(rc) = cli::run_cli(&parsed) {
        process::exit(rc);
    }
    let rc = ui::run_gui(&parsed);
    process::exit(rc);
}

#[cfg(test)]
mod tests;
