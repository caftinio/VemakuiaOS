// Tests moved from src/lib.rs (module `modern_menu_tests`). Compiled only in test builds.
use super::*;
use thanksos_common_rs::modern_ui::ModernPaletteId;
use std::process::Command;

const CHILD_ENV: &str = "THANKSOS_DESKTOP_MENU_STYLE_CHILD";

#[test]
fn desktop_menu_bg_titanium_vs_classic() {
    let tok = ModernTokens::for_palette(ModernPaletteId::CarbonPitch, false, "#000000");
    let m = desktop_menu_bg_for(Some(&tok), false);
    assert_eq!(m, tok.card);
    assert!(m.2 > m.0, "Titanium slate surface is blue-tinted");
    assert_ne!(m, (43, 43, 43));
    // Classic stays the flat menu greys, untouched.
    assert_eq!(desktop_menu_bg_for(None, false), (43, 43, 43));
    assert_eq!(desktop_menu_bg_for(None, true), (242, 242, 242));
    // Menu icon tint stays visible on the Titanium surface.
    let tint = visible_menu_tint("#000000", m);
    let rgb = theme::hex_to_rgb(&tint).unwrap();
    assert!(theme::contrast_ratio_rgb(rgb, m) >= 3.4);
}

fn sample_desktop_menu() -> Vec<MenuItem> {
    vec![
        MenuItem::submenu("View", vec![MenuItem::action("v_large", "Large icons")]),
        MenuItem::submenu("Sort by", vec![MenuItem::action("s_name", "Name")]),
        MenuItem::action("refresh", "Refresh"),
        MenuItem::Separator,
        MenuItem::action("paste", "Paste").with_enabled(false),
        MenuItem::Separator,
        MenuItem::action("personalize", "Personalize"),
    ]
}

/// Render the menu through the shared renderer under the pinned UI style; returns
/// (corner pixel, top-edge midpoint pixel, interior pixel, width).
type ProbeTriple = ((u8, u8, u8), (u8, u8, u8), (u8, u8, u8));
fn render_probe() -> Option<ProbeTriple> {
    let mut eng = TextEngine::new(None)?;
    let mut icons = thanksos_common_rs::icon_loader::IconLoader::new();
    let items = sample_desktop_menu();
    let scale = 2.0;
    let geom = context_menu::measure_menu(&items, &mut eng, scale);
    let mut surf = ShmSurface::new_offscreen(geom.width, geom.height);
    context_menu::render_menu_into_themed(
        &mut surf, &mut eng, &mut icons, &items, &geom, None, scale, Some(false),
    );
    let w = geom.width as i32;
    let px = |x: i32, y: i32| {
        let o = ((y * w + x) * 4) as usize;
        let d = surf.pixels();
        (d[o + 2], d[o + 1], d[o])
    };
    Some((px(0, 0), px(w / 2, 0), px(w / 2, 6)))
}

/// Child half: runs only inside the env-pinned child process spawned below.
#[test]
fn child_render_probe() {
    let Ok(style) = std::env::var(CHILD_ENV) else {
        return;
    };
    let Some((corner, edge, inner)) = render_probe() else {
        println!("PROBE none");
        return;
    };
    println!(
        "PROBE {style} {:02x}{:02x}{:02x} {:02x}{:02x}{:02x} {:02x}{:02x}{:02x}",
        corner.0, corner.1, corner.2, edge.0, edge.1, edge.2, inner.0, inner.1, inner.2
    );
}

fn run_child(style: &str) -> Option<Vec<String>> {
    let exe = std::env::current_exe().ok()?;
    let dir = std::env::temp_dir().join(format!("thanksos-desktop-menu-probe-{}", std::process::id()));
    let out = Command::new(exe)
        .args(["--exact", "modern_menu_tests::child_render_probe", "--nocapture", "--test-threads=1"])
        .env(CHILD_ENV, style)
        .env("THANKSOS_SHELL_UI_STYLE", style)
        .env("THANKSOS_SHELL_THEME", "dark:dark")
        .env("THANKSOS_SHELL_ACCENT", "#000000")
        .env("THANKSOS_SHELL_THEME_FILE", dir.join("theme.json"))
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let line = text.lines().find_map(|l| l.find("PROBE ").map(|i| l[i..].to_string()))?;
    Some(line.split_whitespace().map(str::to_string).collect())
}

#[test]
fn desktop_menu_modern_titanium_rounded_vs_classic_square() {
    let (Some(modern), Some(classic)) = (run_child("modern"), run_child("classic")) else {
        panic!("probe child did not report");
    };
    if modern.get(1).map(String::as_str) == Some("none") {
        return; // no fonts on this host: renderer needs a TextEngine
    }
    let tok = ModernTokens::for_palette(ModernPaletteId::CarbonPitch, false, "#000000");
    let hex = |c: (u8, u8, u8)| format!("{:02x}{:02x}{:02x}", c.0, c.1, c.2);
    // Modern: the hairline runs along the straight edge but curves away from the corner
    // (rounded; the common menu's X11 SHAPE mask clips the corner on screen), slate card inside.
    assert_eq!(modern[3], hex(tok.border_strong), "Modern hairline on the straight edge");
    assert_ne!(modern[2], hex(tok.border_strong), "Modern corner must be rounded");
    assert_eq!(modern[4], hex(tok.card), "Modern surface is the Carbon Pitch card");
    // Classic: sharp 90-degree box, flat #2b2b2b surface with the #535353 border at the corner.
    assert_eq!(classic[2], "535353");
    assert_eq!(classic[4], "2b2b2b");
}
