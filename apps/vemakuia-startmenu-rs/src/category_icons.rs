//! Bundled VemakuiaOS 5.0 Titanium Neon Start Menu category vector icons.
//!
//! Embedded directly inside `vemakuia-startmenu-rs` (and therefore `vemakuia-shell-bin`) so every
//! installation renders cohesive, high-contrast 200% HiDPI category icons out of the box
//! ahead of legacy disk PNGs or generic XDG theme fallbacks.

/// Canonical Start Menu All Programs category names in visual review order.
#[cfg(test)]
pub const CANONICAL_CATEGORIES: &[&str] = &[
    "Development",
    "Games",
    "Graphics",
    "Internet",
    "Multimedia",
    "VEMAKUIA Administrative Tools",
    "VEMAKUIA System",
    "Office",
    "Settings",
    "System",
    "Utilities",
    "Lost & Found",
];

struct BundledCategorySvg {
    slug: &'static str,
    multi: &'static str,
    vemakuia: &'static str,
}

const BUNDLED: &[BundledCategorySvg] = &[
    BundledCategorySvg {
        slug: "development",
        multi: include_str!("../assets/category/development-multi.svg"),
        vemakuia: include_str!("../assets/category/development-vemakuia.svg"),
    },
    BundledCategorySvg {
        slug: "games",
        multi: include_str!("../assets/category/games-multi.svg"),
        vemakuia: include_str!("../assets/category/games-vemakuia.svg"),
    },
    BundledCategorySvg {
        slug: "graphics",
        multi: include_str!("../assets/category/graphics-multi.svg"),
        vemakuia: include_str!("../assets/category/graphics-vemakuia.svg"),
    },
    BundledCategorySvg {
        slug: "internet",
        multi: include_str!("../assets/category/internet-multi.svg"),
        vemakuia: include_str!("../assets/category/internet-vemakuia.svg"),
    },
    BundledCategorySvg {
        slug: "multimedia",
        multi: include_str!("../assets/category/multimedia-multi.svg"),
        vemakuia: include_str!("../assets/category/multimedia-vemakuia.svg"),
    },
    BundledCategorySvg {
        slug: "vemakuia-administrative-tools",
        multi: include_str!("../assets/category/vemakuia-administrative-tools-multi.svg"),
        vemakuia: include_str!("../assets/category/vemakuia-administrative-tools-vemakuia.svg"),
    },
    BundledCategorySvg {
        slug: "vemakuia-system",
        multi: include_str!("../assets/category/vemakuia-system-multi.svg"),
        vemakuia: include_str!("../assets/category/vemakuia-system-vemakuia.svg"),
    },
    BundledCategorySvg {
        slug: "office",
        multi: include_str!("../assets/category/office-multi.svg"),
        vemakuia: include_str!("../assets/category/office-vemakuia.svg"),
    },
    BundledCategorySvg {
        slug: "settings",
        multi: include_str!("../assets/category/settings-multi.svg"),
        vemakuia: include_str!("../assets/category/settings-vemakuia.svg"),
    },
    BundledCategorySvg {
        slug: "system",
        multi: include_str!("../assets/category/system-multi.svg"),
        vemakuia: include_str!("../assets/category/system-vemakuia.svg"),
    },
    BundledCategorySvg {
        slug: "utilities",
        multi: include_str!("../assets/category/utilities-multi.svg"),
        vemakuia: include_str!("../assets/category/utilities-vemakuia.svg"),
    },
    BundledCategorySvg {
        slug: "lost-and-found",
        multi: include_str!("../assets/category/lost-and-found-multi.svg"),
        vemakuia: include_str!("../assets/category/lost-and-found-vemakuia.svg"),
    },
    BundledCategorySvg {
        slug: "help",
        multi: include_str!("../assets/category/help-multi.svg"),
        vemakuia: include_str!("../assets/category/help-vemakuia.svg"),
    },
];

/// Return the embedded Titanium Neon SVG source for a normalized category `slug` and `colourway`.
pub fn bundled_category_icon_svg(slug: &str, colourway: &str) -> Option<&'static str> {
    let entry = BUNDLED.iter().find(|e| e.slug == slug)?;
    Some(match colourway.trim() {
        "vemakuia" => entry.vemakuia,
        _ => entry.multi,
    })
}
