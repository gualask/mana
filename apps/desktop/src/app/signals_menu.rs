//! The signals' menu of the window, as the core keeps it
//! (`session::signals`) and as on the TV: it opens over what shows when a
//! channel or event's source gives several signals, takes the keys while
//! open, plays the one chosen, and stays with the channel for left.

use mana_core::session::Program;
use mana_core::session::signals::{Change, Menu};
use mana_core::source::Selection;
use rune::Key;

use super::{App, Note};

impl App {
    /// Asks the source for the signals of `selection`, the item of the
    /// channel `name`, in their menu over what shows, as on the TV: what
    /// plays goes on.
    pub(super) fn open_signals(&mut self, name: String, selection: Selection) {
        self.signals = Some(Menu::ask(name, selection));
        self.signals_open = true;
        self.list_open = false;
        self.note = Note::None;
    }

    /// A key in the signals' menu: up and down move, Enter plays the
    /// signal focused, Esc, left and right close it, as on the TV.
    pub(super) fn on_signals(&mut self, key: &Key) -> bool {
        let Some(menu) = &mut self.signals else { return false };
        match key {
            Key::Up => menu.step(-1),
            Key::Down => menu.step(1),
            Key::Enter => match menu.choose_focused() {
                Some(chosen) => self.play_signal(chosen),
                None => self.signals_open = false,
            },
            Key::Escape | Key::Left | Key::Right => self.signals_open = false,
            _ => return false,
        }
        true
    }

    /// Follows the source and the viewing, as on the TV: an only signal
    /// plays at once, and the menu opens again when the signal in use
    /// failed; whether what shows changed.
    pub(super) fn refresh_signals(&mut self) -> bool {
        let stats = self.session.stats();
        let Some(menu) = &mut self.signals else { return false };
        match menu.follow(stats.as_ref()) {
            Change::Nothing => return false,
            Change::Shown => {}
            Change::Play(chosen) => self.play_signal(chosen),
            Change::Failed => self.signals_open = true,
        }
        true
    }

    /// Plays the signal `chosen` of the menu, which stays for left.
    fn play_signal(&mut self, chosen: Selection) {
        let Some(menu) = self.signals.take() else { return };
        self.play(menu.name.clone(), Program::Source(chosen));
        self.signals = Some(menu);
    }
}
