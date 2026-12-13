//! The search, as the TV's: a field where the text is typed, and what it
//! finds as the text grows in the core's index of the list, as a level of
//! rows over those open. Up and down move among the results and Enter
//! plays one, as on a level of the list; an event's signals open in their
//! menu over the search, which stays under what it played; Esc closes it. There is one
//! search, as on the TV: «Search» goes back to it while it is open.

use mana_core::catalog::Channel;
use mana_core::catalog::search::{Index, has_words, result_focus};
use mana_core::text;
use rune::{Key, KeyEvent, TextEdit, Tx};

use super::levels::{self, rows};
use super::{App, Focus, Kind, Level};

pub struct Search {
    /// The text typed.
    pub query: TextEdit,
    /// Rebuilt when the list or a catalogue changes.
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

    /// Opens the search over the levels open, among current channels
    /// and events; while it is open, goes back to it, the levels over it
    /// closed.
    pub(super) fn open_search(&mut self) {
        if self.levels.iter().any(|level| matches!(level.kind, Kind::Search)) {
            while !matches!(self.levels.top().kind, Kind::Search) {
                self.levels.close();
            }
        } else {
            self.search = Search::new(self.search_index());
            self.levels.open(Level { kind: Kind::Search, rows: Vec::new(), focus: 0 });
        }
        self.search.query.focused = true;
        self.focus = Focus::Rows;
        self.version += 1;
    }

    fn search_index(&self) -> Index {
        let list: Vec<Channel> = self.levels.list().channels().cloned().collect();
        Index::of_list(&list, &self.folders)
    }

    /// Keep a search current even under the player or another level.
    pub(super) fn refresh_search(&mut self) {
        if !self.levels.iter().any(|level| matches!(level.kind, Kind::Search)) {
            return;
        }
        self.search.index = self.search_index();
        let found = self.search.index.search(&self.search.query.text);
        if let Some(level) = self.levels.iter_mut().find(|level| matches!(level.kind, Kind::Search)) {
            level.focus = result_focus(&found, level.rows.get(level.focus).map(|row| &row.channel));
            level.rows = rows(&found, levels::SEARCH, self.language);
            self.version += 1;
        }
    }

    /// The text typed changed: the results are what it finds now, the
    /// focus on the first.
    pub fn find(&mut self) {
        if !self.searching() {
            return;
        }
        if self.folders.edit_query(&self.search.query.text, self.levels.list().channels()) {
            self.search.index = self.search_index();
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
            let count = text!(self.language, "search-found", count = self.levels.top().rows.len());
            match self.folders.search_status(self.language) {
                Some(status) => format!("{count} · {status}"),
                None => count,
            }
        } else {
            text!(self.language, "search-hint")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mana_core::catalog::m3u;

    #[test]
    fn an_open_search_follows_a_list_replacement_without_another_keystroke() {
        let dir = std::env::temp_dir().join(format!("mana-search-{}", std::process::id()));
        let mut app = App::new(&dir, None);
        let channels = |name| m3u::parse(&format!("#EXTINF:-1,Channel {name}\nhttps://a.invalid/video\n"));
        app.show_list(&channels("A"));
        app.open_search();
        app.search.query.text = "Channel".into();
        app.find();
        assert_eq!(app.levels.top().rows[0].title, "Channel A");
        app.show_list(&channels("B"));
        assert_eq!(app.levels.top().rows[0].title, "Channel B");
        app.show_list(&[]);
        assert!(app.levels.top().rows.is_empty());
        assert_eq!(app.search.query.text, "Channel");
    }

    #[test]
    fn search_adds_unopened_events_without_losing_the_channel_or_reloading_on_each_key() {
        use mana_core::catalog::{Play, list::{self, Entry}};
        use std::time::{Duration, Instant};

        let text = r#"
[sources.events]
catalogue = { items = [{ id = "e", title = "Local match" }] }
[[sources.events.resolve.steps]]
id = "stream"
op = "stream"
url = "https://a.invalid/{input.item.id}.m3u8"
[[include]]
source = "events"
"#;
        let list = list::parse(text, || Some("d-1".into())).unwrap();
        let Entry::Folder(folder) = list.entries.into_iter().next().unwrap() else { panic!("no folder") };
        let mut channels = m3u::parse("#EXTINF:-1,Local TV\nhttps://a.invalid/live\n");
        channels.push(Channel { name: Some("Events".into()), logo: None, group: None, starts_at: None, play: Ok(Play::Folder(folder)) });
        let dir = std::env::temp_dir().join(format!("mana-events-{}", std::process::id()));
        let mut app = App::new(&dir, None);
        app.show_list(&channels);
        app.open_search();
        assert!(!app.folders.searching());
        for query in ["L", "Lo", "Local"] {
            app.search.query.text = query.into();
            app.find();
            assert_eq!(app.levels.top().rows.len(), 1);
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while !app.take_folders() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        let level = app.levels.top();
        assert_eq!(level.rows[level.focus].title, "Local TV");
        assert_eq!(level.rows[1].title, "Local match");
        assert_eq!(level.rows[1].detail, "events");
        app.search.query.text.clear();
        app.find();
        assert!(!app.folders.searching());
        app.search.query.text = "match".into();
        app.find();
        assert_eq!(app.levels.top().rows[0].title, "Local match");
        assert!(app.folders.search_status(app.language).is_none());
    }
}
