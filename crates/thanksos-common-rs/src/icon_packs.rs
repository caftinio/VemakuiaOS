//! Icon pack install and apply for the freedesktop icon-theme layout.
//!
//! A pack is one or more normal theme folders (`index.theme` plus size/context folders) under
//! `~/.local/share/icons/<Theme>/`. The active pack is one theme name, written to the ThanksOS
//! pointer file, the session config, the GTK settings and the icon cache. Running apps re-read
//! it live through `icon_loader`.
//!
//! `install` accepts a `.tar.gz` / `.tar.xz` / `.tar.zst` / `.zip` archive from a link or a local
//! file, unpacks it, finds every folder that has an `index.theme`, copies the themes in and
//! applies the first one when no pack is active yet.

use serde_json::{Map, Value};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::config;
use crate::paths::{self, XdgKind};

/// Built-in open-source packs the user can install with one click.
pub const PRESETS: &[(&str, &str, &str)] = &[
    (
        "papirus",
        "Papirus",
        "https://github.com/PapirusDevelopmentTeam/papirus-icon-theme/archive/master.tar.gz",
    ),
    (
        "numix",
        "Numix",
        "https://github.com/numixproject/numix-icon-theme/archive/master.tar.gz",
    ),
];

/// `~/.local/share/icons`, where user icon themes live.
pub fn themes_dir() -> PathBuf {
    crate::icon_loader::user_icon_dir()
}

/// `~/.config/thanksos/shell/icon-pack-status`: the last install message.
pub fn status_file() -> PathBuf {
    paths::shell_file("icon-pack-status")
}

fn session_config_file() -> PathBuf {
    paths::xdg_base(XdgKind::Config)
        .join(paths::ROOT)
        .join("session")
        .join("config.json")
}

/// A theme name that is safe to use as one folder name.
pub fn valid_theme_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 96
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.chars().any(|c| c == '\0' || c.is_control())
}

/// `true` when a folder for this theme exists in a user or system icon directory.
pub fn theme_available(name: &str) -> bool {
    if !valid_theme_name(name) {
        return false;
    }
    crate::icon_loader::icon_base_dirs()
        .iter()
        .any(|base| base.join(name).join("index.theme").is_file())
}

fn theme_dir(name: &str) -> Option<PathBuf> {
    crate::icon_loader::icon_base_dirs()
        .into_iter()
        .map(|base| base.join(name))
        .find(|dir| dir.join("index.theme").is_file())
}

/// Theme names installed in `~/.local/share/icons` (no `hicolor`, sorted).
pub fn installed_themes() -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(themes_dir()) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name == "hicolor" || name.starts_with('.') || !valid_theme_name(&name) {
                continue;
            }
            let path = e.path();
            let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if is_dir && path.join("index.theme").is_file() {
                out.push(name);
            }
        }
    }
    out.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
    out
}

/// Name of the active icon theme; `hicolor` means no pack is applied.
pub fn active_theme() -> String {
    crate::icon_loader::read_active_icon_theme().unwrap_or_else(|| "hicolor".to_string())
}

fn set_status(msg: &str) {
    let path = status_file();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(path, msg);
}

/// Last install message written by `install_*`.
pub fn last_status() -> Option<String> {
    let raw = fs::read_to_string(status_file()).ok()?;
    let t = raw.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

fn write_gtk_icon_theme(name: &str) {
    let base = paths::xdg_base(XdgKind::Config);
    for ver in ["gtk-3.0", "gtk-4.0"] {
        let dir = base.join(ver);
        if fs::create_dir_all(&dir).is_err() {
            continue;
        }
        let path = dir.join("settings.ini");
        let text = fs::read_to_string(&path).unwrap_or_default();
        let line = format!("gtk-icon-theme-name={name}");
        let mut out: Vec<String> = Vec::new();
        let mut in_settings = false;
        let mut had_settings = false;
        let mut wrote = false;
        for l in text.lines() {
            let t = l.trim();
            if t.starts_with('[') && t.ends_with(']') {
                if in_settings && !wrote {
                    out.push(line.clone());
                    wrote = true;
                }
                in_settings = t.eq_ignore_ascii_case("[Settings]");
                if in_settings {
                    had_settings = true;
                }
                out.push(l.to_string());
                continue;
            }
            if in_settings
                && t.split_once('=')
                    .map(|(k, _)| k.trim().eq_ignore_ascii_case("gtk-icon-theme-name"))
                    .unwrap_or(false)
            {
                if !wrote {
                    out.push(line.clone());
                    wrote = true;
                }
                continue;
            }
            out.push(l.to_string());
        }
        if in_settings && !wrote {
            out.push(line.clone());
        }
        if !had_settings {
            out.push("[Settings]".to_string());
            out.push(line.clone());
        }
        let mut joined = out.join("\n");
        joined.push('\n');
        let _ = fs::write(&path, joined);
    }
}

fn update_xsettings_xml(name: &str) {
    let path = paths::xdg_base(XdgKind::Config)
        .join("xfce4")
        .join("xfconf")
        .join("xfce-perchannel-xml")
        .join("xsettings.xml");
    let Ok(raw) = fs::read_to_string(&path) else {
        return;
    };
    let mut out: Vec<String> = Vec::new();
    let mut changed = false;
    for line in raw.lines() {
        if line.contains("IconThemeName") {
            if let Some(idx) = line.find("value=\"") {
                let start = idx + 7;
                if let Some(end) = line[start..].find('"') {
                    let new_line = format!(
                        "{}{}{}",
                        &line[..start],
                        name,
                        &line[start + end..]
                    );
                    out.push(new_line);
                    changed = true;
                    continue;
                }
            }
        }
        out.push(line.to_string());
    }
    if changed {
        let mut joined = out.join("\n");
        joined.push('\n');
        let _ = fs::write(&path, joined);
    }
}

fn refresh_icon_cache(name: &str) {
    let Some(dir) = theme_dir(name) else {
        return;
    };
    let Some(dir_s) = dir.to_str() else {
        return;
    };
    let _ = Command::new("gtk-update-icon-cache")
        .args(["-f", "-q", "-t", dir_s])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Apply one icon theme to the whole desktop: pointer file, session config, GTK settings,
/// XSETTINGS file and the icon cache. Running apps switch to it at once.
pub fn apply(name: &str) -> Result<(), String> {
    let name = name.trim();
    if !valid_theme_name(name) {
        return Err("Invalid icon theme name.".into());
    }
    if name != "hicolor" && !theme_available(name) {
        return Err(format!("The icon theme \"{name}\" is not installed."));
    }
    let ptr = crate::icon_loader::active_theme_pointer();
    if let Some(parent) = ptr.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    fs::write(&ptr, format!("{name}\n")).map_err(|e| format!("{}: {e}", ptr.display()))?;

    let mut changes = Map::new();
    changes.insert("icon_theme".to_string(), Value::String(name.to_string()));
    let _ = config::merge_write(&session_config_file(), &changes, &[], true);

    write_gtk_icon_theme(name);
    update_xsettings_xml(name);
    refresh_icon_cache(name);
    Ok(())
}

/// Go back to the built-in icons (no icon pack).
pub fn reset() -> Result<(), String> {
    apply("hicolor")
}

/// Remove one installed pack. The active pack falls back to `hicolor`.
pub fn remove(name: &str) -> Result<(), String> {
    let name = name.trim();
    if !valid_theme_name(name) || name == "hicolor" {
        return Err("This icon pack cannot be removed.".into());
    }
    let dir = themes_dir().join(name);
    let meta = fs::symlink_metadata(&dir).map_err(|e| format!("{name}: {e}"))?;
    if !meta.file_type().is_dir() {
        return Err(format!("The icon pack \"{name}\" is not in your user icon folder."));
    }
    fs::remove_dir_all(&dir).map_err(|e| format!("{name}: {e}"))?;
    if active_theme() == name {
        reset()?;
    }
    Ok(())
}

fn find_theme_dirs(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if dir.join("index.theme").is_file() {
        out.push(dir.to_path_buf());
        return;
    }
    if depth >= 3 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        let Ok(ft) = e.file_type() else {
            continue;
        };
        if ft.is_dir() {
            find_theme_dirs(&e.path(), depth + 1, out);
        }
    }
}

fn copy_tree(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("{}: {e}", dst.display()))?;
    let rd = fs::read_dir(src).map_err(|e| format!("{}: {e}", src.display()))?;
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else {
            continue;
        };
        let from = e.path();
        let to = dst.join(e.file_name());
        if ft.is_dir() {
            copy_tree(&from, &to)?;
        } else if ft.is_file() {
            fs::copy(&from, &to).map_err(|e| format!("{}: {e}", to.display()))?;
        }
        // Links and special files are skipped on purpose.
    }
    Ok(())
}

fn now_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

fn is_zip_file(path: &Path) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06") || bytes.starts_with(b"PK\x07\x08")
}

fn install_archive(path: &Path) -> Result<Vec<String>, String> {
    let meta = fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("Not a file: {}", path.display()));
    }
    let tmp = env::temp_dir().join(format!("thanksos-icons-{}-{}", std::process::id(), now_nanos()));
    let extract = tmp.join("x");
    fs::create_dir_all(&extract).map_err(|e| format!("{}: {e}", extract.display()))?;

    let ok = if is_zip_file(path) {
        Command::new("unzip")
            .args(["-q", "-o"])
            .arg(path)
            .arg("-d")
            .arg(&extract)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    } else {
        Command::new("tar")
            .arg("-xf")
            .arg(path)
            .arg("-C")
            .arg(&extract)
            .args(["--no-same-owner", "--no-same-permissions"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    };
    if !ok {
        let _ = fs::remove_dir_all(&tmp);
        return Err("Could not unpack the archive. Use a .tar.gz, .tar.xz, .tar.zst or .zip icon theme archive.".into());
    }

    let mut found: Vec<PathBuf> = Vec::new();
    find_theme_dirs(&extract, 0, &mut found);
    let dest_root = themes_dir();
    fs::create_dir_all(&dest_root).map_err(|e| format!("{}: {e}", dest_root.display()))?;
    let mut names: Vec<String> = Vec::new();
    for tdir in found {
        let Some(name) = tdir.file_name().and_then(|n| n.to_str()).map(str::to_string) else {
            continue;
        };
        if name == "hicolor" || !valid_theme_name(&name) {
            continue;
        }
        let dest = dest_root.join(&name);
        if let Ok(m) = fs::symlink_metadata(&dest) {
            if m.file_type().is_symlink() {
                let _ = fs::remove_file(&dest);
            } else if m.is_dir() {
                let _ = fs::remove_dir_all(&dest);
            } else {
                let _ = fs::remove_file(&dest);
            }
        }
        if let Err(e) = copy_tree(&tdir, &dest) {
            let _ = fs::remove_dir_all(&tmp);
            return Err(e);
        }
        names.push(name);
    }
    let _ = fs::remove_dir_all(&tmp);
    if names.is_empty() {
        return Err("No icon theme (folder with index.theme) was found in the archive.".into());
    }
    names.sort();
    let cur = active_theme();
    if cur == "hicolor" || !theme_available(&cur) {
        apply(&names[0])?;
    }
    for n in &names {
        refresh_icon_cache(n);
    }
    Ok(names)
}

/// Install a pack from a local archive file (`.tar.gz`, `.tar.xz`, `.tar.zst` or `.zip`).
pub fn install_from_path(path: &Path) -> Result<Vec<String>, String> {
    let res = install_archive(path);
    match &res {
        Ok(names) => set_status(&format!("Installed: {}", names.join(", "))),
        Err(e) => set_status(&format!("Install failed: {e}")),
    }
    res
}

fn download_to(url: &str, dest: &Path) -> Result<(), String> {
    let ok = Command::new("curl")
        .args(["-fsSL", "--retry", "2", "--connect-timeout", "20", "-o"])
        .arg(dest)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        return Err("Could not download the icon pack. Check the link and the network connection.".into());
    }
    Ok(())
}

fn download_and_install(url: &str) -> Result<Vec<String>, String> {
    let url = url.trim();
    let local = url.strip_prefix("file://").unwrap_or(url);
    if !url.starts_with("http://") && !url.starts_with("https://") {
        let path = crate::assets::expand_tilde(local);
        return install_archive(&path);
    }
    let tmp = env::temp_dir().join(format!("thanksos-icons-dl-{}-{}", std::process::id(), now_nanos()));
    fs::create_dir_all(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let file = tmp.join("pack");
    let dl = download_to(url, &file);
    let res = match dl {
        Ok(()) => install_archive(&file),
        Err(e) => Err(e),
    };
    let _ = fs::remove_dir_all(&tmp);
    res
}

/// Install a pack from a web link or a local archive path.
pub fn install_from_url(url: &str) -> Result<Vec<String>, String> {
    let res = download_and_install(url);
    match &res {
        Ok(names) => set_status(&format!("Installed: {}", names.join(", "))),
        Err(e) => set_status(&format!("Install failed: {e}")),
    }
    res
}

/// Install one of the built-in packs: `papirus` or `numix`.
pub fn install_preset(id: &str) -> Result<Vec<String>, String> {
    let key = id.trim().to_lowercase();
    let Some((_, _, url)) = PRESETS.iter().find(|(pid, _, _)| *pid == key) else {
        return Err(format!("Unknown icon pack: {id}"));
    };
    install_from_url(url)
}

/// Pin one icon for one app (or any icon key), as an icon name from the theme or an icon file.
pub fn set_app_icon(key: &str, source: &str) -> Result<(), String> {
    let key = key.trim();
    let source = source.trim();
    if key.is_empty() || source.is_empty() {
        return Err("Usage: thanksos-icons set-app <app or icon key> <icon name or file>".into());
    }
    let expanded = crate::assets::expand_tilde(source);
    let src = if expanded.is_absolute() {
        expanded.to_string_lossy().into_owned()
    } else {
        source.to_string()
    };
    let path = crate::assets::icons_file();
    let existing = config::read(&path);
    let mut slots = match existing.get("slots") {
        Some(Value::Object(old)) => old.clone(),
        _ => Map::new(),
    };
    let mut entry = Map::new();
    entry.insert("source".to_string(), Value::String(src));
    entry.insert("tint".to_string(), Value::Bool(false));
    slots.insert(key.to_string(), Value::Object(entry));
    let mut changes = Map::new();
    changes.insert("format".to_string(), Value::from(1));
    changes.insert("slots".to_string(), Value::Object(slots));
    config::merge_write(&path, &changes, &[], true).map(|_| ())
}

/// Remove the pinned icon of one app (or any icon key).
pub fn clear_app_icon(key: &str) -> Result<(), String> {
    let key = key.trim();
    let path = crate::assets::icons_file();
    let existing = config::read(&path);
    let Some(Value::Object(mut slots)) = existing.get("slots").cloned() else {
        return Ok(());
    };
    if slots.remove(key).is_none() {
        return Ok(());
    }
    let mut changes = Map::new();
    changes.insert("slots".to_string(), Value::Object(slots));
    config::merge_write(&path, &changes, &[], true).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_valid_theme_name() {
        assert!(valid_theme_name("Papirus"));
        assert!(valid_theme_name("Numix-Light"));
        assert!(!valid_theme_name(""));
        assert!(!valid_theme_name(".."));
        assert!(!valid_theme_name("a/b"));
    }

    #[test]
    fn test_presets_have_real_links() {
        assert_eq!(PRESETS.len(), 2);
        for (id, name, url) in PRESETS {
            assert!(!id.is_empty() && !name.is_empty());
            assert!(url.starts_with("https://github.com/"));
            assert!(url.ends_with(".tar.gz"));
        }
    }
}
