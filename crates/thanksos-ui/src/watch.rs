//! Live reload of the effective per-app `UiStyle` (Classic ↔ Modern) and theme.
//!
//! One `stat()` per [`StyleWatch::poll`]; `theme.json` is only re-read when its signature
//! changes, so it is cheap enough to call on every event-loop tick.

use thanksos_common_rs::config::{self, FileSig};
use thanksos_common_rs::theme::{self, UiStyle};
use std::path::PathBuf;

/// Result of one [`StyleWatch::poll`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchEvent {
    /// `theme.json` did not change.
    Unchanged,
    /// `theme.json` changed (mode, accent, palette …) but the UI style stayed the same.
    ThemeChanged,
    /// The effective UI style flipped (Classic ↔ Modern).
    StyleChanged(UiStyle),
}

impl WatchEvent {
    /// True when the window needs a repaint.
    pub fn needs_repaint(self) -> bool {
        !matches!(self, Self::Unchanged)
    }
}

/// Tracks `theme.json` and the effective `UiStyle` for one app name.
#[derive(Debug, Clone)]
pub struct StyleWatch {
    app: String,
    path: PathBuf,
    sig: Option<FileSig>,
    style: UiStyle,
}

impl StyleWatch {
    /// Start watching for `app` (the `app_ui_styles` key, e.g. `"taskmgr"`).
    pub fn new(app: &str) -> Self {
        let path = theme::theme_file();
        let sig = config::signature(&path);
        Self {
            app: app.to_string(),
            path,
            sig,
            style: theme::effective_ui_style(app),
        }
    }

    /// Build with a fixed style (tests, `--style` overrides); polling still works.
    pub fn with_style(app: &str, style: UiStyle) -> Self {
        let mut w = Self::new(app);
        w.style = style;
        w
    }

    pub fn app(&self) -> &str {
        &self.app
    }

    /// The style in effect after the last poll.
    pub fn style(&self) -> UiStyle {
        self.style
    }

    pub fn is_modern(&self) -> bool {
        self.style.is_modern()
    }

    /// Check `theme.json` once.
    pub fn poll(&mut self) -> WatchEvent {
        let sig = config::signature(&self.path);
        if sig == self.sig {
            return WatchEvent::Unchanged;
        }
        self.sig = sig;
        self.refresh()
    }

    /// Re-read the effective style unconditionally (e.g. after an IPC "reload").
    pub fn refresh(&mut self) -> WatchEvent {
        let now = theme::effective_ui_style(&self.app);
        if now != self.style {
            self.style = now;
            WatchEvent::StyleChanged(now)
        } else {
            WatchEvent::ThemeChanged
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/src/watch__tests.rs"]
mod tests;
