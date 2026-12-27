//! The rubber band on a still desktop: each motion repaints only what it changed.
//!
//! [`LassoLayer`] keeps the desktop without the band, in tiles taken the first time the band or a
//! toggled icon reaches them. A frame touches the ring between the old and the new band plus the icons
//! whose selection flipped; the inside of the band, possibly most of a 4K screen, stays as it is.

use std::collections::HashSet;

use thanksos_common_rs::icon_loader::IconLoader;
use thanksos_common_rs::shm_surface::ShmSurface;
use thanksos_common_rs::text::{TextEngine, TextMode};

use crate::icons::{blend_fill, BAND_EDGE, BAND_FILL};
use crate::{draw_desktop_base_icons, CleanTileCache, DesktopState};

/// Half-open rectangle in device pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PxRect {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl PxRect {
    pub fn sized(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x0: x, y0: y, x1: x + w, y1: y + h }
    }

    pub fn is_empty(self) -> bool {
        self.x0 >= self.x1 || self.y0 >= self.y1
    }

    pub fn intersect(self, o: Self) -> Self {
        Self { x0: self.x0.max(o.x0), y0: self.y0.max(o.y0), x1: self.x1.min(o.x1), y1: self.y1.min(o.y1) }
    }

    pub fn union(self, o: Self) -> Self {
        Self { x0: self.x0.min(o.x0), y0: self.y0.min(o.y0), x1: self.x1.max(o.x1), y1: self.y1.max(o.y1) }
    }

    pub fn clip(self, w: i32, h: i32) -> Self {
        self.intersect(Self::sized(0, 0, w, h))
    }

    fn inset(self, by: i32) -> Self {
        Self { x0: self.x0 + by, y0: self.y0 + by, x1: self.x1 - by, y1: self.y1 - by }
    }

    /// What is left of `self` around `hole`, which must lie inside it.
    fn around(self, hole: Self) -> impl Iterator<Item = Self> {
        [
            Self { y1: hole.y0, ..self },
            Self { y0: hole.y1, ..self },
            Self { x1: hole.x0, y0: hole.y0, y1: hole.y1, ..self },
            Self { x0: hole.x1, y0: hole.y0, y1: hole.y1, ..self },
        ]
        .into_iter()
        .filter(|r| !r.is_empty())
    }
}

/// Draw the part of `band` inside `clip`; `edge` is the width of its border.
pub fn draw_band(surface: &mut ShmSurface, band: PxRect, edge: i32, clip: PxRect) {
    let part = band.intersect(clip);
    if part.is_empty() {
        return;
    }
    let (w, h) = (part.x1 - part.x0, part.y1 - part.y0);
    blend_fill(surface, part.x0, part.y0, w, h, BAND_FILL.0, BAND_FILL.1);
    let inside = band.inset(edge);
    let border = if inside.is_empty() { vec![band] } else { band.around(inside).collect() };
    for r in border {
        let r = r.intersect(clip);
        if !r.is_empty() {
            surface.fill_rect(r.x0, r.y0, r.x1 - r.x0, r.y1 - r.y0, BAND_EDGE);
        }
    }
}

/// Every pixel that differs between two bands, as few rectangles inside their union.
pub fn band_dirty(old: Option<PxRect>, new: Option<PxRect>, edge: i32) -> Vec<PxRect> {
    match (old, new) {
        (Some(a), Some(b)) if a == b => Vec::new(),
        (Some(a), Some(b)) => {
            let same = a.inset(edge).intersect(b.inset(edge));
            if same.is_empty() { vec![a, b] } else { a.union(b).around(same).collect() }
        }
        (a, b) => a.into_iter().chain(b).collect(),
    }
}

/// Items whose selection differs between two frames.
pub fn toggled(old: &HashSet<String>, new: &HashSet<String>) -> Vec<String> {
    old.symmetric_difference(new).cloned().collect()
}

pub struct LassoLayer {
    /// The desktop without the band.
    base: CleanTileCache,
    shown: Option<PxRect>,
    selected: HashSet<String>,
    valid: bool,
    dirty: Vec<PxRect>,
}

impl LassoLayer {
    pub fn new() -> Self {
        Self {
            base: CleanTileCache::new(),
            shown: None,
            selected: HashSet::new(),
            valid: false,
            dirty: Vec::new(),
        }
    }

    /// What the last [`Self::advance`] changed on the surface.
    pub fn dirty(&self) -> &[PxRect] {
        &self.dirty
    }

    /// Start over from a surface that was just painted whole, without the band, and put the band on it.
    /// `still`: the wallpaper does not move, so the next frames may build on this one.
    pub fn restart(&mut self, surface: &mut ShmSurface, st: &DesktopState, still: bool) {
        self.base.clear();
        self.valid = still && st.lasso.is_some();
        self.selected = if self.valid { st.selected.clone() } else { HashSet::new() };
        self.shown = st.lasso_px();
        if let Some(r) = self.shown {
            if self.valid {
                self.base.mark_rect(surface, r.x0, r.y0, r.x1, r.y1);
            }
            draw_band(surface, r, st.band_px(), r);
        }
    }

    /// Bring the surface from the last shown band and selection to the present ones. `false`: there is
    /// nothing to build on, paint the desktop whole. `wallpaper` learns every tile that gets painted.
    pub fn advance(
        &mut self,
        surface: &mut ShmSurface,
        st: &mut DesktopState,
        eng: &mut Option<TextEngine>,
        icon_loader: &mut IconLoader,
        shell_text_mode: TextMode,
        wallpaper: &mut CleanTileCache,
    ) -> bool {
        self.dirty.clear();
        if !self.valid || st.kbd_focus {
            return false;
        }
        let edge = st.band_px();
        let band = st.lasso_px();
        if let Some(r) = band {
            // Tiles seen for the first time: nothing was ever painted there but what they should keep.
            wallpaper.mark_rect(surface, r.x0, r.y0, r.x1, r.y1);
            self.base.mark_rect(surface, r.x0, r.y0, r.x1, r.y1);
        }
        self.dirty = band_dirty(self.shown, band, edge);
        let mut compose = self.dirty.clone();

        let flipped = if st.cfg.show_icons { toggled(&self.selected, &st.selected) } else { Vec::new() };
        if !flipped.is_empty() {
            if let Some(e) = eng.as_mut() {
                e.set_mode(st.label_mode());
            }
            let spots: Vec<PxRect> = flipped
                .iter()
                .map(|id| st.ink_rect(id, true, eng.as_mut()).union(st.ink_rect(id, false, eng.as_mut())))
                .collect();
            // Labels can reach into other cells: repaint every item that touches a spot, keep the spots.
            let mut near = HashSet::new();
            let mut near_rects = Vec::new();
            for id in st.live_order() {
                let r = st.ink_rect(&id, st.selected.contains(&id), eng.as_mut());
                if spots.iter().any(|s| !s.intersect(r).is_empty()) {
                    self.base.mark_rect(surface, r.x0, r.y0, r.x1, r.y1);
                    near_rects.push(r);
                    near.insert(id);
                }
            }
            for r in &spots {
                self.base.mark_rect(surface, r.x0, r.y0, r.x1, r.y1);
            }
            for &r in &spots {
                wallpaper.restore_rect(surface, r);
            }
            draw_desktop_base_icons(surface, st, eng, icon_loader, shell_text_mode, true, Some(&near));
            for &r in &spots {
                self.base.update_rect(surface, r);
            }
            compose.extend(near_rects);
            compose.extend(&spots);
            self.dirty.extend(spots);
            self.selected.clone_from(&st.selected);
        }

        for r in compose {
            self.base.restore_rect(surface, r);
            if let Some(b) = band {
                draw_band(surface, b, edge, r);
            }
        }
        self.shown = band;
        if st.lasso.is_none() {
            self.valid = false;
            self.base.clear();
        }
        true
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/lasso__tests.rs"]
mod tests;
