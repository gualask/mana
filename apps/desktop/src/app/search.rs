//! The search, as the TV's: a field where the text is typed, and what it
//! finds as the text grows in the core's index of the list, as a level of
//! rows over those open. Up and down move among the results and Enter
//! plays one, as on a level of the list; an event's signals open in their
//! menu over the search, which stays under what it played; Esc closes it. There is one
//! search, as on the TV: «Search» goes back to it while it is open.

use mana_core::catalog::Channel;
use mana_core::catalog::search::{Index, has_words};
use mana_core::text;
use rune::{Key, KeyEvent, TextEdit, Tx};

use super::levels::{self, rows};
use super::{App, Focus, Kind, Level};

pub struct Search {
    /// The text typed.
    pub query: TextEdit,
    /// What it looks in, read as it opens.
    index: Index,
}

impl Search {
    /// A search in `index`, its field taking the keys.
    pub fn new(index: Index) -> Self {
        let mut query = TextEdit::default();
        query.focused = true;
        Self { query, index }
    }
}

impl App {
    /// Whether the search shows: its level on top of the home screen.
    pub fn searching(&self) -> bool {
        self.home() && matches!(self.levels.top().kind, Kind::Search)
    }

    /// Opens the search over the levels open, in the list and its folders'
    /// saved copies; while it is open, goes back to it, the levels over it
    /// closed.
    pub(super) fn open_search(&mut self) {
        if self.levels.iter().any(|level| matches!(level.kind, Kind::Search)) {
            while !matches!(self.levels.top().kind, Kind::Search) {
                self.levels.close();
            }
        } else {
            let list: Vec<Channel> = self.levels.list().channels().cloned().collect();
            self.search = Search::new(Index::of_list(&list, &self.folders));
            self.levels.open(Level { kind: Kind::Search, rows: Vec::new(), focus: 0 });
        }
        self.search.query.focused = true;
        self.focus = Focus::Rows;
        self.version += 1;
    }

    /// The text typed changed: the results are what it finds now, the
    /// focus on the first.
    pub fn find(&mut self) {
        if !self.searching() {
            return;
        }
        let found = self.search.index.search(&self.search.query.text);
        *self.levels.top_mut() = Level { kind: Kind::Search, rows: rows(&found, levels::SEARCH, self.language), focus: 0 };
        self.version += 1;
    }

    /// A key of the field, before its editor: those that move among the
    /// results, play one or close the search do it, the others edit.
    pub fn on_search_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        matches!(event.key, Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Enter | Key::Escape) && self.on_key(event, tx)
    }

    /// Above the results: how many were found, or what to type.
    pub fn search_header(&self) -> String {
        if has_words(&self.search.query.text) {
            text!(self.language, "search-found", count = self.levels.top().rows.len())
        } else {
            text!(self.language, "search-hint")
        }
    }
}
