//! The folders of the list: a source's catalogue, opened from its row on
//! the home screen or in the list over the video. Its events take the
//! place of the list's channels on both screens until Back on the home
//! screen; the copy shows at once, the source's answer replaces it.

use mana_core::catalog::folder::Update;
use mana_core::catalog::{Channel, Folder, Play};
use mana_core::language::Language;

use super::App;
use super::channel_list::ChannelList;

/// The folder open, and the list it was opened from.
pub(super) struct OpenFolder {
    pub folder: Folder,
    /// The list's channels, shown again when the folder closes.
    list: Vec<Channel>,
}

impl App {
    /// Shows the events of `folder` in place of the list's channels: those
    /// of its copy at once, if any, while its source is asked when the copy
    /// is old.
    pub(super) fn open_folder(&mut self, folder: Folder) {
        let copy = self.folders.open(&folder).unwrap_or_default();
        let list = std::mem::replace(&mut self.channels, ChannelList::folder(&folder.source.name, copy));
        self.folder = Some(OpenFolder { folder, list: list.into_channels() });
        self.focus = 0;
        self.home_first = 0;
    }

    /// Shows the list's channels again, the focus on the folder's row.
    pub(super) fn close_folder(&mut self) {
        let Some(open) = self.folder.take() else { return };
        self.channels = ChannelList::new(open.list);
        self.focus = folder_row(self.channels.channels(), &open.folder.name).unwrap_or(0);
        self.channels.set_focus(self.focus);
        self.home_first = 0;
    }

    /// The list's channels kept while a folder is open, shown again when
    /// it closes; None when no folder is open.
    pub(super) fn list_behind_folder(&mut self) -> Option<&mut Vec<Channel>> {
        self.folder.as_mut().map(|open| &mut open.list)
    }

    /// Refresh the visible folder when returning home.
    pub(super) fn refresh_folder(&mut self) {
        if let Some(open) = &self.folder {
            self.folders.refresh(&open.folder);
        }
    }

    /// Takes the answers of the sources: the open folder's events replace
    /// those shown, the focus kept on the same event; a failure is the
    /// status's (`folder_status`).
    pub(super) fn take_catalogues(&mut self) {
        while let Some(Update { folder, outcome }) = self.folders.poll() {
            if outcome.is_ok() {
                self.refresh_search();
            }
            let Some(open) = &self.folder else { continue };
            if let (true, Ok(channels)) = (open.folder == folder, outcome) {
                self.focus = self.channels.replace(channels, self.focus).unwrap_or(0);
            }
        }
    }

    /// The list's channels, also while a folder shows its events.
    pub(super) fn list_channels<'a>(folder: Option<&'a OpenFolder>, channels: &'a ChannelList) -> &'a [Channel] {
        match folder {
            Some(open) => &open.list,
            None => channels.channels(),
        }
    }

    /// The open folder's name, as the list names it.
    pub(super) fn folder_title(&self) -> Option<&str> {
        self.folder.as_ref().map(|open| open.folder.source.name.as_str())
    }

    /// What the screens say about the open folder (`Folders::status`).
    pub(super) fn folder_status(&self, language: Language) -> Option<String> {
        let open = self.folder.as_ref()?;
        self.folders.status(&open.folder, self.channels.len() == 0, language)
    }
}

/// The row of the folder `name` among `channels`.
fn folder_row(channels: &[Channel], name: &str) -> Option<usize> {
    channels.iter().position(|c| matches!(&c.play, Ok(Play::Folder(folder)) if folder.name == name))
}
