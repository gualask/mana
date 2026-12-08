//! The settings screen, as the TV's: the channel list's URL and state, a
//! field where a new URL is typed or pasted in place of the TV's page for
//! the phone, «Update list» to download the list in use again and
//! «Language» to choose the language, kept in the data directory. Up and
//! down move among the field and the rows; Enter takes the URL typed,
//! updates the list or changes the language, as right and left do there;
//! Esc goes back to the home screen.

use mana_core::catalog::update::{self, ListState, Ticket, Update, UrlError, list_url};
use mana_core::language::{self, Choice, Language, Localized};
use mana_core::text;
use rune::{Key, TextEdit};
use url::Url;

use super::App;

/// What has the focus on the settings screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Row {
    Address,
    Refresh,
    Language,
}

impl Row {
    /// The rows from the top down.
    const ORDER: [Self; 3] = [Self::Address, Self::Refresh, Self::Language];

    fn index(self) -> usize {
        Self::ORDER.iter().position(|&row| row == self).unwrap_or(0)
    }

    /// The row above; the first stays.
    fn up(self) -> Self {
        Self::ORDER[self.index().saturating_sub(1)]
    }

    /// The row below; the last stays.
    fn down(self) -> Self {
        Self::ORDER[(self.index() + 1).min(Self::ORDER.len() - 1)]
    }
}

/// What the screen says of the last download asked, kept as it happened:
/// it reads in the language of each frame.
pub enum Notice {
    /// What the download came to.
    List(update::Notice),
    /// The text typed is not a list's URL.
    Refused(UrlError),
    /// «Update list» without a URL.
    NoAddress,
}

impl Notice {
    /// Whether the list was taken.
    pub fn taken(&self) -> bool {
        matches!(self, Self::List(notice) if notice.taken())
    }
}

impl Localized for Notice {
    fn text(&self, language: Language) -> String {
        match self {
            Self::List(update::Notice::Downloading) => text!(language, "notice-downloading"),
            Self::List(update::Notice::Saved(count)) => text!(language, "notice-saved", count = count),
            Self::List(update::Notice::Loaded(count)) => text!(language, "desktop-notice-loaded", count = count),
            Self::List(update::Notice::Failed(failure)) => text!(language, "desktop-notice-not-saved", reason = failure.text(language)),
            Self::Refused(error) => text!(language, "desktop-notice-not-saved", reason = error.text(language)),
            Self::NoAddress => text!(language, "desktop-notice-no-address"),
        }
    }
}

pub struct Setup {
    pub open: bool,
    /// The field of the URL, with the one in use when the screen opens.
    pub address: TextEdit,
    pub row: Row,
    /// The download asked from the screen, while it has not ended.
    waiting: Option<Ticket>,
    pub notice: Option<Notice>,
}

impl Setup {
    pub fn new() -> Self {
        Self { open: false, address: TextEdit::default(), row: Row::Refresh, waiting: None, notice: None }
    }

    /// Whether a download asked from the screen has not ended.
    pub fn busy(&self) -> bool {
        self.waiting.is_some()
    }

    /// Gives the focus to `row`: the field takes the keys while it has it.
    pub(super) fn point(&mut self, row: Row) {
        self.row = row;
        self.address.focused = row == Row::Address;
    }

    fn wait(&mut self, ticket: Ticket) {
        self.waiting = Some(ticket);
        self.notice = Some(Notice::List(update::Notice::Downloading));
    }

    /// Says what came of the download waited for, when `update` is it.
    pub(super) fn outcome(&mut self, update: &Update) {
        if self.waiting != Some(update.ticket) {
            return;
        }
        self.waiting = None;
        self.notice = Some(Notice::List(update::Notice::of(&update.outcome)));
    }
}

/// The language `choice` gives: the system's with Automatic, as the TV's
/// on the TV.
pub(super) fn resolved(choice: Choice) -> Language {
    language::resolve(choice, Some(&Language::environment_locale())).0
}

impl App {
    /// Opens the settings on «Update list», the field holding the URL in use.
    pub(super) fn open_setup(&mut self) {
        let url = self.updater.url().map(Url::as_str).unwrap_or_default();
        self.setup = Setup { open: true, address: TextEdit::new(url), ..Setup::new() };
    }

    /// A key on the settings screen; whether it did anything.
    pub(super) fn on_setup(&mut self, key: &Key) -> bool {
        let row = self.setup.row;
        match (key, row) {
            (Key::Escape, _) => self.setup = Setup::new(),
            (Key::Up, _) => self.setup.point(row.up()),
            (Key::Down, _) => self.setup.point(row.down()),
            (Key::Enter, Row::Address) => self.take_address(),
            (Key::Enter, Row::Refresh) => self.refresh_list(),
            (Key::Enter | Key::Right, Row::Language) => self.choose_language(self.choice.next()),
            (Key::Left, Row::Language) => self.choose_language(self.choice.previous()),
            _ => return false,
        }
        true
    }

    /// A key of the focused field, before its editor: up, down and Esc do
    /// what they do on the screen, the others edit.
    pub fn on_address_key(&mut self, key: &Key) -> bool {
        if !matches!(key, Key::Up | Key::Down | Key::Escape) {
            return false;
        }
        // The field may have taken the focus from the pointer.
        self.setup.row = Row::Address;
        self.on_setup(key)
    }

    /// Enter in the field: downloads the list at the URL typed, which is
    /// the one chosen from then on if it is a list, as the phone's page
    /// does on the TV; nothing while a download asked here runs.
    pub fn take_address(&mut self) {
        if self.setup.busy() {
            return;
        }
        match list_url(&self.setup.address.text) {
            Ok(url) => {
                let ticket = self.updater.change(url);
                self.setup.wait(ticket);
            }
            Err(error) => self.setup.notice = Some(Notice::Refused(error)),
        }
    }

    /// «Update list»: downloads the list in use again, unless a download
    /// asked here runs.
    fn refresh_list(&mut self) {
        if self.setup.busy() {
            return;
        }
        match self.updater.refresh() {
            Some(ticket) => self.setup.wait(ticket),
            None => self.setup.notice = Some(Notice::NoAddress),
        }
    }

    /// Keeps the viewer's `choice` and draws the screens in its language
    /// at once, the rows too.
    fn choose_language(&mut self, choice: Choice) {
        self.choice = choice;
        choice.save(&self.data);
        self.language = resolved(choice);
        for level in self.levels.iter_mut() {
            level.relabel(self.language);
        }
        self.version += 1;
    }

    /// The list's state, as the settings screen says it.
    pub fn list_summary(&self) -> String {
        let language = self.language;
        match self.updater.state(self.levels.list().rows.len()) {
            ListState::Channels(count) => text!(language, "settings-channels", count = count),
            ListState::Downloading => text!(language, "settings-list-downloading"),
            ListState::Unavailable(reason) => text!(language, "settings-list-unavailable", reason = reason.text(language)),
            ListState::NotSet | ListState::Empty => text!(language, "settings-no-channels"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn up_and_down_stop_at_the_field_and_at_the_language() {
        assert_eq!(Row::Refresh.up(), Row::Address);
        assert_eq!(Row::Address.up(), Row::Address);
        assert_eq!(Row::Refresh.down(), Row::Language);
        assert_eq!(Row::Language.down(), Row::Language);
    }

    #[test]
    fn only_a_list_on_its_way_or_taken_reads_as_taken() {
        assert!(Notice::List(update::Notice::Saved(3)).taken());
        assert!(!Notice::List(update::Notice::Failed(update::Failure::NotUtf8)).taken());
        assert!(!Notice::NoAddress.taken() && !Notice::Refused(UrlError::Empty).taken());
    }
}
