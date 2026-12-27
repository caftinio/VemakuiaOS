//! Stacking order as a pure function: layers, raise order and transients.

use std::collections::{HashMap, HashSet};
use x11rb::protocol::xproto::Window;

/// Stacking layers, bottom to top.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Layer {
    Desktop,
    Below,
    Normal,
    Above,
    Dock,
    Fullscreen,
    Popup,
    /// Trusted authentication and security surfaces (the polkit password prompt): over
    /// everything the WM stacks, a fullscreen window included, so a prompt is never hidden.
    Secure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Item {
    pub win: Window,
    pub layer: Layer,
    pub parent: Option<Window>,
}

/// Layer of a managed popup (notification, tooltip, splash): above everything, except that a
/// foreign one (not of the game, not of the window in use) never covers a fullscreen game; it
/// gives way to `Above`, below `Fullscreen`, so the game keeps direct scan-out.
pub fn popup_layer(layer: Layer, yields_to_fullscreen: bool) -> Layer {
    if layer == Layer::Popup && yields_to_fullscreen {
        Layer::Above
    } else {
        layer
    }
}

/// Final bottom-to-top order for `items` (given in raise order, oldest first).
///
/// A transient sits directly above its parent and is lifted into the parent's layer; one that
/// belongs to a higher layer by itself stays there. Parent cycles are broken instead of looping.
pub fn order(items: &[Item]) -> Vec<Window> {
    let by_win: HashMap<Window, &Item> = items.iter().map(|i| (i.win, i)).collect();
    let mut roots: Vec<&Item> = Vec::new();
    let mut children: HashMap<Window, Vec<Window>> = HashMap::new();
    for it in items {
        match it.parent.filter(|p| *p != it.win).and_then(|p| by_win.get(&p)) {
            Some(p) if effective_layer(&by_win, p) >= it.layer && !in_cycle(&by_win, it.win) => {
                children.entry(p.win).or_default().push(it.win);
            }
            _ => roots.push(it),
        }
    }
    roots.sort_by_key(|i| i.layer);
    let mut out = Vec::with_capacity(items.len());
    for r in roots {
        // Depth-first; children pushed reversed so that the oldest is emitted first (lowest).
        let mut todo = vec![r.win];
        while let Some(w) = todo.pop() {
            out.push(w);
            todo.extend(children.get(&w).into_iter().flatten().rev());
        }
    }
    out
}

fn ancestors(by_win: &HashMap<Window, &Item>, win: Window) -> (Vec<Window>, bool) {
    let mut seen = HashSet::from([win]);
    let mut chain = Vec::new();
    let mut cur = win;
    while let Some(p) = by_win.get(&cur).and_then(|i| i.parent).filter(|p| by_win.contains_key(p)) {
        if !seen.insert(p) {
            return (chain, p == win);
        }
        chain.push(p);
        cur = p;
    }
    (chain, false)
}

fn in_cycle(by_win: &HashMap<Window, &Item>, win: Window) -> bool {
    ancestors(by_win, win).1
}

fn effective_layer(by_win: &HashMap<Window, &Item>, it: &Item) -> Layer {
    ancestors(by_win, it.win).0.iter().map(|w| by_win[w].layer).fold(it.layer, Layer::max)
}

/// Minimal restack: the slice of `new` (both bottom to top) that has to be re-placed.
pub fn changed_span(old: &[Window], new: &[Window]) -> std::ops::Range<usize> {
    let top = old.iter().rev().zip(new.iter().rev()).take_while(|(a, b)| a == b).count();
    if top == new.len() {
        return 0..0;
    }
    let room = old.len().min(new.len()) - top.min(old.len());
    let bottom = old.iter().zip(new).take(room).take_while(|(a, b)| a == b).count();
    bottom..new.len() - top
}

#[cfg(test)]
#[path = "../tests/unit/src/stack__tests.rs"]
mod tests;
