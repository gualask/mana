//! The volume of the window: + and − change it, M mutes it, and its bar
//! shows a moment after each change.

use std::time::{Duration, Instant};

use super::App;
use crate::backend::Volume;

/// How long the volume's bar shows after the volume changed.
const VOLUME_SHOWN: Duration = Duration::from_secs(2);

impl App {
    /// Raises or lowers the volume a step, or mutes it or not.
    pub(super) fn change_volume(&mut self, change: impl FnOnce(&Volume)) {
        change(&self.volume);
        self.volume_changed = Some(Instant::now());
    }

    /// Whether the volume changed a moment ago: its bar shows.
    pub fn volume_shown(&self) -> bool {
        self.volume_changed.is_some_and(|at| at.elapsed() < VOLUME_SHOWN)
    }

    /// Whether the volume's bar has just gone, its time up.
    pub(super) fn volume_bar_gone(&mut self) -> bool {
        self.volume_changed.take_if(|at| at.elapsed() >= VOLUME_SHOWN).is_some()
    }
}
