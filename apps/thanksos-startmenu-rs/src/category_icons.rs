//! Bundled ThanksOS 5.0 Titanium Neon Start Menu category vector icons.
//!
//! Embedded directly inside `thanksos-startmenu-rs` (and therefore `thanksos-shell-bin`) so every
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
    "THANKSOS Administrative Tools",
    "THANKSOS System",
    "Office",
    "Settings",
    "System",
    "Utilities",
    "Lost & Found",
];

struct BundledCategorySvg {
    slug: &'static str,
    multi: &'static str,
    thanksos: &'static str,
}

const BUNDLED: &[BundledCategorySvg] = &[
    BundledCategorySvg {
        slug: "development",
        multi: include_str!("../assets/category/development-multi.svg"),
        thanksos: include_str!("../assets/category/development-thanksos.svg"),
    },
    BundledCategorySvg {
        slug: "games",
        multi: include_str!("../assets/category/games-multi.svg"),
        thanksos: include_str!("../assets/category/games-thanksos.svg"),
    },
    BundledCategorySvg {
        slug: "graphics",
        multi: include_str!("../assets/category/graphics-multi.svg"),
        thanksos: include_str!("../assets/category/graphics-thanksos.svg"),
    },
    BundledCategorySvg {
        slug: "internet",
        multi: include_str!("../assets/category/internet-multi.svg"),
        thanksos: include_str!("../assets/category/internet-thanksos.svg"),
    },
    BundledCategorySvg {
        slug: "multimedia",
        multi: include_str!("../assets/category/multimedia-multi.svg"),
        thanksos: include_str!("../assets/category/multimedia-thanksos.svg"),
    },
    BundledCategorySvg {
        slug: "thanksos-administrative-tools",
        multi: include_str!("../assets/category/thanksos-administrative-tools-multi.svg"),
        thanksos: include_str!("../assets/category/thanksos-administrative-tools-thanksos.svg"),
    },
    BundledCategorySvg {
        slug: "thanksos-system",
        multi: include_str!("../assets/category/thanksos-system-multi.svg"),
        thanksos: include_str!("../assets/category/thanksos-system-thanksos.svg"),
    },
    BundledCategorySvg {
        slug: "office",
        multi: include_str!("../assets/category/office-multi.svg"),
        thanksos: include_str!("../assets/category/office-thanksos.svg"),
    },
    BundledCategorySvg {
        slug: "settings",
        multi: include_str!("../assets/category/settings-multi.svg"),
        thanksos: include_str!("../assets/category/settings-thanksos.svg"),
    },
    BundledCategorySvg {
        slug: "system",
        multi: include_str!("../assets/category/system-multi.svg"),
        thanksos: include_str!("../assets/category/system-thanksos.svg"),
    },
    BundledCategorySvg {
        slug: "utilities",
        multi: include_str!("../assets/category/utilities-multi.svg"),
        thanksos: include_str!("../assets/category/utilities-thanksos.svg"),
    },
    BundledCategorySvg {
        slug: "lost-and-found",
        multi: include_str!("../assets/category/lost-and-found-multi.svg"),
        thanksos: include_str!("../assets/category/lost-and-found-thanksos.svg"),
    },
    BundledCategorySvg {
        slug: "help",
        multi: include_str!("../assets/category/help-multi.svg"),
        thanksos: include_str!("../assets/category/help-thanksos.svg"),
    },
];

/// Return the embedded Titanium Neon SVG source for a normalized category `slug` and `colourway`.
pub fn bundled_category_icon_svg(slug: &str, colourway: &str) -> Option<&'static str> {
    let entry = BUNDLED.iter().find(|e| e.slug == slug)?;
    Some(match colourway.trim() {
        "thanksos" => entry.thanksos,
        _ => entry.multi,
    })
}
