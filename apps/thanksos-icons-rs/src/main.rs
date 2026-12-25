//! `thanksos-icons`: install an icon pack from a link or a file, apply it to the whole desktop,
//! remove it, or pin an icon for one app.

use std::process::ExitCode;

use thanksos_common_rs::icon_packs;

fn usage() {
    eprintln!(
        "thanksos-icons: icon packs for the whole ThanksOS desktop\n\
         \n\
         Use:\n\
         \x20 thanksos-icons list                       show installed packs and the active one\n\
         \x20 thanksos-icons install <link | file>      install an icon theme archive (.tar.gz, .tar.xz, .tar.zst, .zip)\n\
         \x20 thanksos-icons install papirus|numix      install a built-in open-source pack\n\
         \x20 thanksos-icons apply <Theme>              apply an installed pack to the whole desktop\n\
         \x20 thanksos-icons remove <Theme>             remove an installed pack\n\
         \x20 thanksos-icons reset                      go back to the built-in icons\n\
         \x20 thanksos-icons set-app <app> <icon>       pin an icon name or icon file for one app\n\
         \x20 thanksos-icons clear-app <app>            remove the pinned icon of one app"
    );
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        usage();
        return ExitCode::from(2);
    };
    match cmd {
        "list" => {
            let active = icon_packs::active_theme();
            println!("Active: {active}");
            let themes = icon_packs::installed_themes();
            if themes.is_empty() {
                println!("Installed packs: none");
            } else {
                println!("Installed packs:");
                for t in themes {
                    if t == active {
                        println!("  {t} (active)");
                    } else {
                        println!("  {t}");
                    }
                }
            }
            ExitCode::SUCCESS
        }
        "install" => {
            let Some(src) = args.get(1) else {
                usage();
                return ExitCode::from(2);
            };
            let res = match src.as_str() {
                "papirus" | "numix" => icon_packs::install_preset(src),
                other => icon_packs::install_from_url(other),
            };
            match res {
                Ok(names) => {
                    println!("Installed: {}", names.join(", "));
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::from(1)
                }
            }
        }
        "resolve" => {
            let Some(name) = args.get(1) else {
                usage();
                return ExitCode::from(2);
            };
            let size: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(48);
            match thanksos_common_rs::icon_loader::resolve_icon_path(name, size) {
                Some(p) => {
                    println!("{}", p.display());
                    ExitCode::SUCCESS
                }
                None => ExitCode::from(1),
            }
        }
        "apply" => {
            let Some(name) = args.get(1) else {
                usage();
                return ExitCode::from(2);
            };
            match icon_packs::apply(name) {
                Ok(()) => {
                    println!("Applied: {name}");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::from(1)
                }
            }
        }
        "remove" => {
            let Some(name) = args.get(1) else {
                usage();
                return ExitCode::from(2);
            };
            match icon_packs::remove(name) {
                Ok(()) => {
                    println!("Removed: {name}");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::from(1)
                }
            }
        }
        "reset" => match icon_packs::reset() {
            Ok(()) => {
                println!("Icon pack reset.");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                ExitCode::from(1)
            }
        },
        "set-app" => {
            let (Some(key), Some(source)) = (args.get(1), args.get(2)) else {
                usage();
                return ExitCode::from(2);
            };
            match icon_packs::set_app_icon(key, source) {
                Ok(()) => {
                    println!("Pinned icon for {key}: {source}");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::from(1)
                }
            }
        }
        "clear-app" => {
            let Some(key) = args.get(1) else {
                usage();
                return ExitCode::from(2);
            };
            match icon_packs::clear_app_icon(key) {
                Ok(()) => {
                    println!("Cleared the pinned icon for {key}");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::from(1)
                }
            }
        }
        "-h" | "--help" | "help" => {
            usage();
            ExitCode::SUCCESS
        }
        _ => {
            usage();
            ExitCode::from(2)
        }
    }
}
