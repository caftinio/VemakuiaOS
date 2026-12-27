// Tests moved from src/icons.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_vector_icons_render_non_empty() {
    let pal = Palette::from_mode(false, "#000000");
    let mut cache = FirewallIcons::new();
    for name in &[
        "app", "shield_uac", "shield_on", "shield_off", "shield_amber", "allow", "block",
        "allow_off", "inbound", "outbound", "wall", "monitor", "activity", "search", "plus",
        "lan", "new", "filter", "properties", "refresh", "restore", "help", "info", "export",
        "import", "delete", "back", "forward", "up", "tree", "pane", "program", "bell",
        "public",
    ] {
        let ic = cache.get(name, 32, &pal);
        assert_eq!(ic.w, 32);
        assert_eq!(ic.h, 32);
        assert!(
            ic.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0),
            "icon {name} rendered empty"
        );
    }
}

/// Logo rule #1: every cell of the THANKSOS 3x3 emblem is a hard-edged square. All four corner
/// pixels of each cell must be the exact, fully opaque fill (no anti-aliased rounding).
#[test]
fn test_admin_shield_emblem_cells_have_sharp_90_degree_corners() {
    for light in [false, true] {
        let pal = Palette::from_mode(light, "#000000");
        for size in [32u32, 48, 64] {
            let ic = render_admin_shield(size, &pal);
            let grid_px = ((size as f32) * 0.52).round() as i32;
            let cell = (grid_px / 4).max(1);
            let gap = (cell / 3).max(1);
            let total = cell * 3 + gap * 2;
            let x0 = (size as i32 - total) / 2;
            let y0 = ((size as f32) * 0.25).round() as i32;
            for r in 0..3 {
                for c in 0..3 {
                    let want: Rgb = if r == 1 && c == 1 { (0xff, 0xd7, 0x00) } else { (0x38, 0xbd, 0xf8) };
                    let cx = x0 + c * (cell + gap);
                    let cy = y0 + r * (cell + gap);
                    for (px, py) in [(cx, cy), (cx + cell - 1, cy), (cx, cy + cell - 1), (cx + cell - 1, cy + cell - 1)] {
                        let off = ((py as u32 * size + px as u32) * 4) as usize;
                        let got = &ic.rgba[off..off + 4];
                        assert_eq!(
                            (got[0], got[1], got[2], got[3]),
                            (want.0, want.1, want.2, 255),
                            "size {size} cell ({r},{c}) corner ({px},{py}) is not a sharp square corner"
                        );
                    }
                }
            }
        }
    }
}
