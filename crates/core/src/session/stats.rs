//! What a viewing shows the screens: its state, with what live and playback
//! keep each for itself.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::reopen::{MAX_REOPENINGS, PAUSES};
use crate::source;
use crate::language::{Language, Localized, display_in_english};
use crate::live::playable;
use crate::live::{Cause, Interruption, Quality};
use crate::playback::Phase;
use crate::{live, playback};
use crate::text;

/// Where a viewing is.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    /// Before its decoder is loaded.
    #[default]
    Starting,
    Playing,
    /// Playing out the end of a file.
    Ending,
    /// Paused by the viewer: stopped until resumed.
    Paused,
    /// Ended without an error: at its end, or stopped.
    Stopped,
    /// Ended by this error.
    Failed(Failure),
}

impl State {
    pub fn ended(&self) -> bool {
        matches!(self, Self::Stopped | Self::Failed(_))
    }
}

impl Localized for State {
    fn text(&self, language: Language) -> String {
        match self {
            Self::Starting => text!(language, "state-starting"),
            Self::Playing => text!(language, "state-playing"),
            Self::Ending => text!(language, "state-ending"),
            Self::Paused => text!(language, "state-paused"),
            Self::Stopped => text!(language, "state-stopped"),
            Self::Failed(failure) => text!(language, "state-failed", failure = failure.text(language)),
        }
    }
}

/// Why a viewing ended, or could not start.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// A `.stream` file that cannot be used.
    Playable(playable::Error),
    /// The live stream stopped, and opening it again cannot help.
    Live(Interruption),
    Playback(playback::Error),
    /// The stream's token was refused after every new resolution allowed.
    RefusedAgain(Cause),
    /// A stream the list gives, refused again after every pause.
    RefusedRetried(Cause),
    /// The source gave once more the stream just refused twice.
    RefusedSame(Cause),
    /// The candidate playing, refused, is no longer among its item's.
    Withdrawn,
    /// The viewing's thread could not start, as the system says.
    Thread(String),
    /// A source gave nothing to play: no candidate, or none that resolved.
    Source(source::run::Failure),
    /// The live stream showed no new picture for this long.
    NoPicture(Duration),
}

impl From<playback::Error> for Failure {
    fn from(error: playback::Error) -> Self {
        Self::Playback(error)
    }
}

impl Localized for Failure {
    fn text(&self, language: Language) -> String {
        match self {
            Self::Playable(error) => error.text(language),
            Self::Live(interruption) => interruption.text(language),
            Self::Playback(error) => error.text(language),
            Self::RefusedAgain(cause) => {
                text!(language, "live-refused-again", count = MAX_REOPENINGS, cause = cause.text(language))
            }
            Self::RefusedRetried(cause) => {
                text!(language, "live-refused-retried", count = PAUSES.len(), cause = cause.text(language))
            }
            Self::RefusedSame(cause) => text!(language, "live-refused-same", cause = cause.text(language)),
            Self::Withdrawn => text!(language, "live-withdrawn"),
            Self::Thread(detail) => detail.clone(),
            Self::Source(failure) => failure.text(language),
            Self::NoPicture(limit) => text!(language, "live-no-picture", seconds = limit.as_secs()),
        }
    }
}

display_in_english!(State, Failure);

#[derive(Clone, Default, Debug)]
pub struct Stats {
    /// Which viewing they are: a new number with each start or resume.
    pub viewing: u64,
    pub state: State,
    /// File being played, without extension.
    pub name: String,
    pub playback: playback::Stats,
    pub live: live::Stats,
    /// The quality asked for, among the heights in `live`.
    pub quality: Quality,
}

impl Stats {
    /// Whether the viewing waits for its first frame: it did not end, and
    /// the decoder shows nothing yet.
    pub fn waiting(&self) -> bool {
        self.playback.presented_ms.is_none() && !self.state.ended() && self.state != State::Paused
    }
}

/// Where a viewing's thread and the capabilities it runs write.
#[derive(Default)]
pub(super) struct Shared {
    /// How the viewing ended, once it did.
    pub ended: Mutex<Option<State>>,
    pub playback: Mutex<playback::Stats>,
    pub live: Arc<Mutex<live::Stats>>,
}

impl Shared {
    /// Where a viewing paused stands: it plays nothing until resumed.
    pub fn paused() -> Self {
        Self { ended: Mutex::new(Some(State::Paused)), ..Self::default() }
    }

    /// Where the decoder has presented, in ms.
    pub(super) fn presented(&self) -> Option<i64> {
        self.playback.lock().unwrap().presented_ms
    }

    /// The stats of the viewing numbered `viewing`, named `name`.
    pub fn merge(&self, viewing: u64, name: &str, quality: Quality) -> Stats {
        let playback = self.playback.lock().unwrap().clone();
        let state = self.ended.lock().unwrap().clone().unwrap_or(match playback.phase {
            Phase::Opening => State::Starting,
            Phase::Playing => State::Playing,
            Phase::Draining => State::Ending,
        });
        Stats { viewing, state, name: name.into(), playback, live: self.live.lock().unwrap().clone(), quality }
    }
}
