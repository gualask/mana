//! What the status says: a note of what happened to the viewing asked,
//! else the open folder's status (`Folders::status`), else the list's
//! state while it has no channels, as the TV's home screen says it. What
//! plays and its state are the information panel's (session::info).

use mana_core::catalog::update::ListState;
use mana_core::catalog::{Channel, ChannelError};
use mana_core::language::Localized;
use mana_core::text;

use super::App;

/// What the status says, kept as it happened: it reads in the language of
/// each frame.
pub enum Note {
    None,
    Unplayable { channel: Box<Channel>, error: ChannelError },
    NotStarted(mana_core::session::Failure),
}

impl App {
    /// The status line of the screens without a video: the note, else the
    /// status of the folder on top, else the list's state.
    pub fn status(&self) -> Option<String> {
        if self.levels.top().folder().is_some() {
            return self.note_text().or_else(|| self.folder_status());
        }
        self.note_text().or_else(|| self.list_status())
    }

    /// What the note over the video says: the note, else the status of the
    /// folder on top while the list shows, as on the TV.
    pub fn status_over_video(&self) -> Option<String> {
        self.note_text().or_else(|| self.list_open.then(|| self.folder_status()).flatten())
    }

    /// The note, in the language of the frame.
    fn note_text(&self) -> Option<String> {
        let language = self.language;
        match &self.note {
            Note::Unplayable { channel, error } => Some(format!("{}: {}", channel.title(language), error.text(language))),
            Note::NotStarted(failure) => Some(failure.text(language)),
            Note::None => None,
        }
    }

    /// What the folder on top says (`Folders::status`), if one is.
    fn folder_status(&self) -> Option<String> {
        let level = self.levels.top();
        self.folders.status(&level.folder()?.name, level.rows.is_empty(), self.language)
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
