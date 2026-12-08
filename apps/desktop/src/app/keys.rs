//! What the keys do, as the remote does on the TV. On the home screen the
//! arrows move among the rows and, with right and left, to «Search» and
//! «Settings» and back; Enter chooses (a folder opens, a channel plays, a
//! channel or event whose source gives several signals opens their menu);
//! Esc goes back a level; Enter on «Search» opens the search, whose field passes these
//! keys on (search.rs), and on «Settings» the settings (setup.rs, which
//! takes the keys while they are open). Over a video Enter opens the list,
//! where left and right move by a page, and up and down show and hide the
//! information while it is closed, right opens the quality menu and left
//! the signals' menu again; in a menu up and down move, Enter plays what
//! is focused, and Esc, left and right close it, as on the TV. Esc goes
//! back a level, then hides the list, then stops the video; full screen,
//! it leaves full screen in place of stopping the video or of doing
//! nothing. Page Up and Page Down move by a page
//! wherever the rows show. Text typed goes to the text field on screen,
//! which takes the focus back; without one, Space pauses and resumes what
//! plays, + and − change the volume, M mutes it, F enters and leaves full
//! screen.

use mana_core::catalog::{Channel, Folder, Play};
use mana_core::playback::Settings;
use mana_core::session::Program;
use mana_core::session::quality::Menu;
use rune::{Key, KeyEvent, TextEdit, Tx};

use super::levels::rows;
use super::setup;
use crate::backend::Volume;
use super::{App, Focus, Kind, Level, Note};

/// Rows moved by Left and Right.
const PAGE: isize = 10;

impl App {
    /// Does what the key of `event` does; whether it did anything.
    pub fn on_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        self.drop_fallen_quality_menu();
        match &event.key {
            Key::Text(text) => self.on_text(text, tx),
            key if self.setup.open => self.on_setup(key),
            key if self.quality_menu.is_some() => self.on_quality(key),
            key if self.signals_open => self.on_signals(key),
            Key::Escape => self.go_back(tx),
            key if self.searching() => self.in_rows(key),
            key if self.home() => self.on_home(key),
            Key::Enter if !self.list_open => {
                self.open_list();
                true
            }
            Key::Up | Key::Down if !self.list_open => {
                self.info.toggle();
                true
            }
            Key::Right if !self.list_open => self.open_quality(),
            Key::Left if !self.list_open => {
                self.signals_open = self.signals.is_some();
                self.signals_open
            }
            Key::Left if self.list_open => self.step(-PAGE),
            Key::Right if self.list_open => self.step(PAGE),
            key if self.list_open => self.in_rows(key),
            _ => false,
        }
    }

    /// A key on the home screen: right and left go from the rows to the
    /// buttons and back, as on the TV.
    pub(super) fn on_home(&mut self, key: &Key) -> bool {
        self.focus = match (key, self.focus) {
            (Key::Enter, Focus::Search) => {
                self.open_search();
                return true;
            }
            (Key::Enter, Focus::Settings) => {
                self.open_setup();
                return true;
            }
            (Key::Right, Focus::Rows) => Focus::Search,
            (Key::Right, Focus::Search) => Focus::Settings,
            (Key::Left, Focus::Settings) => Focus::Search,
            (Key::Left, Focus::Search) => Focus::Rows,
            (_, Focus::Rows) => return self.in_rows(key),
            _ => return false,
        };
        true
    }

    /// A key among the rows: the arrows up and down move by a row, the
    /// page keys by a page, Enter chooses.
    fn in_rows(&mut self, key: &Key) -> bool {
        match key {
            Key::Up => self.step(-1),
            Key::Down => self.step(1),
            Key::PageUp => self.step(-PAGE),
            Key::PageDown => self.step(PAGE),
            Key::Enter => {
                self.choose();
                true
            }
            _ => false,
        }
    }

    /// Opens the quality menu on the quality in use, when the live stream
    /// offers a choice; whether it did.
    fn open_quality(&mut self) -> bool {
        self.quality_menu = self.session.stats().as_ref().and_then(Menu::open);
        self.quality_menu.is_some()
    }

    /// A key in the quality menu: up and down move, Enter plays the
    /// quality focused, Esc, left and right close it, as on the TV.
    pub(super) fn on_quality(&mut self, key: &Key) -> bool {
        let (Some(menu), Some(stats)) = (&mut self.quality_menu, self.session.stats()) else { return false };
        match key {
            Key::Up => menu.step(&stats, -1),
            Key::Down => menu.step(&stats, 1),
            Key::Enter => {
                self.session.set_quality(menu.focused(&stats));
                self.quality_menu = None;
            }
            Key::Escape | Key::Left | Key::Right => self.quality_menu = None,
            _ => return false,
        }
        true
    }

    /// Shows the list over the video where it was left.
    pub(super) fn open_list(&mut self) {
        self.list_open = true;
        self.refresh_folder();
    }

    /// Esc: goes back a level, else hides the list, else stops the video;
    /// full screen, leaves full screen in place of stopping or of doing
    /// nothing, as video players do; whether it did any.
    fn go_back(&mut self, tx: &mut Tx) -> bool {
        match escape(self.home(), self.list_open, self.levels.depth()) {
            Escape::Stop | Escape::Nothing if self.full_screen.get() => tx.set_full_screen(false),
            Escape::Up => {
                // Closing the search gives the focus back to «Search», as on the TV.
                let search = matches!(self.levels.top().kind, Kind::Search);
                self.levels.close();
                self.version += 1;
                self.focus = if search { Focus::Search } else { Focus::Rows };
            }
            Escape::Hide => self.list_open = false,
            Escape::Stop => {
                self.session.stop();
                self.note = Note::None;
                self.refresh_folder();
            }
            Escape::Nothing => return false,
        }
        true
    }

    /// Text typed outside a field: into the text field on screen, which
    /// takes the focus back, the search finding again; else a command.
    fn on_text(&mut self, text: &str, tx: &mut Tx) -> bool {
        let Some(field) = self.field_shown() else { return self.typed(text, tx) };
        field.focused = true;
        field.insert(text);
        self.find();
        true
    }

    /// The text field on screen: the search's, or the settings' address
    /// while its row has the focus.
    fn field_shown(&mut self) -> Option<&mut TextEdit> {
        if self.searching() {
            Some(&mut self.search.query)
        } else if self.setup.open && self.setup.row == setup::Row::Address {
            Some(&mut self.setup.address)
        } else {
            None
        }
    }

    /// A key that types `text`: Space, +, − and M; whether it was one.
    fn typed(&mut self, text: &str, tx: &mut Tx) -> bool {
        match text {
            "f" | "F" => tx.toggle_full_screen(),
            " " if !self.home() => self.pause_or_resume(),
            "+" | "=" => self.change_volume(|volume| volume.step(true)),
            "-" => self.change_volume(|volume| volume.step(false)),
            "m" | "M" => self.change_volume(Volume::toggle_mute),
            _ => return false,
        }
        true
    }

    fn pause_or_resume(&mut self) {
        if let Err(failure) = self.session.pause_or_resume() {
            self.note = Note::NotStarted(failure);
        }
    }

    /// Moves the focus: the rows keep their keys, so their version stays.
    /// Handled, as every key that reaches it.
    fn step(&mut self, by: isize) -> bool {
        let level = self.levels.top_mut();
        level.focus = level.focus.saturating_add_signed(by).min(level.rows.len().saturating_sub(1));
        true
    }

    /// OK on the focused row: a folder opens, a channel plays, one whose
    /// source gives several signals opens their menu.
    pub(super) fn choose(&mut self) {
        let level = self.levels.top();
        let Some(row) = level.rows.get(level.focus) else { return };
        let (name, channel) = (row.title.clone(), row.channel.clone());
        match channel.play.clone() {
            Err(error) => self.note = Note::Unplayable { channel: Box::new(channel), error },
            Ok(Play::Folder(folder)) => self.open_folder(channel, &folder),
            Ok(Play::Stream(playable)) => self.play(name, Program::Live(playable)),
            Ok(Play::Source(selection)) if selection.source.sources.is_some() => self.open_signals(name, selection),
            Ok(Play::Source(selection)) => self.play(name, Program::Source(selection)),
        }
    }

    /// Opens the `folder` of `channel`, with the events of its copy.
    fn open_folder(&mut self, channel: Channel, folder: &Folder) {
        let copy = self.folders.open(folder);
        let rows = copy.as_deref().map(|channels| rows(channels, &folder.name, self.language)).unwrap_or_default();
        self.note = if rows.is_empty() { Note::FolderLoading } else { Note::None };
        self.levels.open(Level { kind: Kind::Folder(Box::new(channel)), rows, focus: 0 });
        self.version += 1;
    }

    /// Asks the open folder's source again, if its events are old: as the
    /// list opens over the video.
    fn refresh_folder(&mut self) {
        if let Some(folder) = self.levels.iter().rev().find_map(Level::folder) {
            self.folders.refresh(folder);
        }
    }

    /// Plays `program` under `name`: the signals' menu of the channel
    /// before closes.
    pub(super) fn play(&mut self, name: String, program: Program) {
        (self.signals, self.signals_open) = (None, false);
        match self.session.play(name, program, Settings::default()) {
            Ok(()) => {
                self.list_open = false;
                self.note = Note::None;
            }
            Err(failure) => self.note = Note::NotStarted(failure),
        }
    }
}

/// What Esc does.
#[derive(Debug, PartialEq)]
enum Escape {
    /// Goes back a level: search or folder to what was under it.
    Up,
    /// Hides the list over the video.
    Hide,
    /// Stops the video: the home screen shows.
    Stop,
    Nothing,
}

/// Esc on the home screen or over a video, with the list open or not,
/// `depth` levels deep: the rows go back a level, then the list over the
/// video hides, then the video stops, as Back does on the TV.
fn escape(home: bool, list_open: bool, depth: usize) -> Escape {
    match (home, list_open, depth) {
        (true, _, 2..) | (false, true, 2..) => Escape::Up,
        (true, _, _) => Escape::Nothing,
        (false, true, _) => Escape::Hide,
        (false, false, _) => Escape::Stop,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn esc_goes_back_a_level_then_hides_the_list_then_stops_the_video() {
        // Watching an event found in a folder by the search, three levels deep.
        assert_eq!(escape(false, true, 3), Escape::Up);
        assert_eq!(escape(false, true, 2), Escape::Up);
        assert_eq!(escape(false, true, 1), Escape::Hide);
        // The list hidden over the video, wherever it was left.
        assert_eq!(escape(false, false, 3), Escape::Stop);
        assert_eq!(escape(false, false, 1), Escape::Stop);
    }

    #[test]
    fn esc_on_the_home_screen_goes_back_a_level_and_stays_on_the_list() {
        assert_eq!(escape(true, false, 2), Escape::Up);
        assert_eq!(escape(true, false, 1), Escape::Nothing);
    }
}
