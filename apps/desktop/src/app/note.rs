//! What the status says: a note of what happened to a folder, an event's
//! signals or the viewing asked, else the list's state while it has no
//! channels, as the TV's home screen says it, else the viewing's state.

use mana_core::catalog::update::ListState;
use mana_core::catalog::{Channel, ChannelError};
use mana_core::language::Localized;
use mana_core::text;

use super::App;

/// What the status says, kept as it happened: it reads in the language of
/// each frame.
pub enum Note {
    None,
    FolderLoading,
    FolderFailed(mana_core::source::run::Failure),
    SignalsAsking,
    SignalsNone(mana_core::source::run::Failure),
    Unplayable { channel: Box<Channel>, error: ChannelError },
    NotStarted(mana_core::session::Failure),
}

impl App {
    /// The status line: the note, else the list's state, else the
    /// viewing's.
    pub fn status(&self) -> Option<String> {
        let language = self.language;
        Some(match &self.note {
            Note::FolderLoading => text!(language, "folder-loading"),
            Note::FolderFailed(failure) => text!(language, "folder-unavailable", reason = failure.text(language)),
            Note::SignalsAsking => text!(language, "signals-asking"),
            Note::SignalsNone(failure) => failure.text(language),
            Note::Unplayable { channel, error } => format!("{}: {}", channel.title(language), error.text(language)),
            Note::NotStarted(failure) => failure.text(language),
            Note::None => return self.list_status().or_else(|| Some(self.session.stats()?.state.text(language))),
        })
    }

    /// What the list's state says while it has no channels: on its way,
    /// unavailable or not chosen.
    fn list_status(&self) -> Option<String> {
        let language = self.language;
        match self.updater.state(self.levels.list().rows.len()) {
            ListState::Downloading => Some(text!(language, "home-list-downloading")),
            ListState::Unavailable(reason) => Some(text!(language, "home-list-unavailable", reason = reason.text(language))),
            ListState::NotSet => Some(text!(language, "desktop-list-not-set")),
            ListState::Channels(_) | ListState::Empty => None,
        }
    }
}
