//! Volume arithmetic shared by every mixer.

use super::wire::{VOLUME_MAX, VOLUME_NORM};

/// A per-channel volume (`pa_cvolume`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Vol(pub Vec<u32>);

impl Vol {
    /// The loudest channel (`pa_cvolume_max`); 0 for no channels.
    pub fn max(&self) -> u32 {
        self.0.iter().copied().max().unwrap_or(0)
    }

    /// Loudest channel in percent, rounded (100 % = [`VOLUME_NORM`]).
    pub fn pct(&self) -> u16 {
        pct_of(self.max())
    }

    /// The same balance with the loudest channel at `pct` percent (`pa_cvolume_scale`): quieter
    /// channels keep their ratio to the loudest one. All channels silent: every channel goes to
    /// `pct`.
    pub fn scaled_to(&self, pct: u16) -> Vol {
        let target = raw_of(pct);
        let max = self.max();
        if self.0.is_empty() {
            return Vol(vec![target; 2]);
        }
        if max == 0 {
            return Vol(vec![target; self.0.len()]);
        }
        Vol(self
            .0
            .iter()
            .map(|&c| ((c as u64 * target as u64 + max as u64 / 2) / max as u64).min(VOLUME_MAX as u64) as u32)
            .collect())
    }

    /// Every channel at `pct` percent.
    pub fn flat(channels: usize, pct: u16) -> Vol {
        Vol(vec![raw_of(pct); channels.max(1)])
    }
}

/// Raw volume of `pct` percent (linear in the `pa_volume_t` scale, as `pactl N%` uses).
pub fn raw_of(pct: u16) -> u32 {
    ((pct as u64 * VOLUME_NORM as u64 + 50) / 100).min(VOLUME_MAX as u64) as u32
}

/// Percent of a raw volume, rounded.
pub fn pct_of(raw: u32) -> u16 {
    ((raw as u64 * 100 + VOLUME_NORM as u64 / 2) / VOLUME_NORM as u64).min(u16::MAX as u64) as u16
}

#[cfg(test)]
#[path = "../../tests/unit/src/pulse/model__tests.rs"]
mod tests;
