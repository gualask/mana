//! What the screens say of the list, the same on every device: its state,
//! from the channels shown and the downloads, and what a download asked
//! from the settings came to. Their words are each app's.

use super::{Failure, Outcome, Updater};

/// The list's state.
#[derive(Debug, PartialEq)]
pub enum ListState<'a> {
    Channels(usize),
    /// No channels yet, and a download asked has not ended.
    Downloading,
    /// No channels, and why the last download failed.
    Unavailable(&'a Failure),
    /// No URL given, and none chosen.
    NotSet,
    /// A list downloaded without channels.
    Empty,
}

impl Updater {
    /// The list's state with `count` channels shown: its channels, else a
    /// download still running, which is newer than the last failure, else
    /// that failure.
    pub fn state(&self, count: usize) -> ListState<'_> {
        match &self.failure {
            _ if count > 0 => ListState::Channels(count),
            _ if self.downloading() => ListState::Downloading,
            Some(reason) => ListState::Unavailable(reason),
            None if self.url.is_none() => ListState::NotSet,
            None => ListState::Empty,
        }
    }
}

/// What a download asked from the settings came to.
#[derive(Debug, PartialEq)]
pub enum Notice {
    Downloading,
    /// Saved with this many channels.
    Saved(usize),
    /// Taken with this many channels, but not kept for the next start.
    Loaded(usize),
    Failed(Failure),
}

impl Notice {
    /// What the download that brought `outcome` came to.
    pub fn of(outcome: &Outcome) -> Self {
        match outcome {
            Outcome::Channels { channels, kept: true } => Self::Saved(channels.len()),
            Outcome::Channels { channels, kept: false } => Self::Loaded(channels.len()),
            Outcome::Failed(failure) => Self::Failed(failure.clone()),
        }
    }

    /// Whether the list was taken, or is on its way.
    pub fn taken(&self) -> bool {
        !matches!(self, Self::Failed(_))
    }
}
