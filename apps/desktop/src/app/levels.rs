//! The levels the list goes through, as on the TV: the channels, a
//! folder's events and what a search found; each a list of rows. A level opened from a row keeps its channel, whose name
//! each frame reads in its language.

use mana_core::catalog::logos::room_for_logos;
use mana_core::catalog::{Channel, Folder, Play};
use mana_core::clock;
use mana_core::language::Language;
use mana_core::text;

/// A channel's row.
pub struct Row {
    pub key: String,
    pub title: String,
    /// The event's time in local time, if it is one.
    pub time: Option<String>,
    /// Whether the event has started: its time shows as a live stream's.
    pub started: bool,
    pub detail: String,
    pub channel: Channel,
}

pub enum Kind {
    List,
    /// The events of a folder of the list: its channel.
    Folder(Box<Channel>),
    /// What the search found (search.rs).
    Search,
}

pub struct Level {
    pub kind: Kind,
    pub rows: Vec<Row>,
    pub focus: usize,
}

impl Level {
    /// The channels of its rows.
    pub fn channels(&self) -> impl Iterator<Item = &Channel> {
        self.rows.iter().map(|row| &row.channel)
    }

    /// Whether its rows leave room for a logo (`room_for_logos`).
    pub fn with_logos(&self) -> bool {
        room_for_logos(self.channels())
    }

    /// The folder whose events it shows, if it is one.
    pub fn folder(&self) -> Option<&Folder> {
        match &self.kind {
            Kind::Folder(channel) => match &channel.play {
                Ok(Play::Folder(folder)) => Some(folder),
                _ => None,
            },
            _ => None,
        }
    }

    /// The key prefix of its rows: the list's, the search's, else the
    /// folder's name.
    fn prefix(&self) -> Option<&str> {
        match &self.kind {
            Kind::List => Some(LIST),
            Kind::Folder(_) => self.folder().map(|folder| folder.name.as_str()),
            Kind::Search => Some(SEARCH),
        }
    }

    /// Its channels' names and details again in `language`. The focus stays.
    pub fn relabel(&mut self, language: Language) {
        let Some(prefix) = self.prefix() else { return };
        let channels: Vec<Channel> = self.channels().cloned().collect();
        let relabelled = rows(&channels, prefix, language);
        self.rows = relabelled;
    }
}

/// The key prefix of the list's rows.
pub(super) const LIST: &str = "l";
/// The key prefix of what the search found.
pub(super) const SEARCH: &str = "q";

/// The levels open, the list first: the list never closes, so there is
/// always a level on top.
pub struct Levels {
    list: Level,
    /// A folder or the search, opened over the list.
    opened: Vec<Level>,
}

impl Levels {
    /// The list of `rows`, alone.
    pub fn new(rows: Vec<Row>) -> Self {
        Self { list: Level { kind: Kind::List, rows, focus: 0 }, opened: Vec::new() }
    }

    pub fn list(&self) -> &Level {
        &self.list
    }

    pub fn list_mut(&mut self) -> &mut Level {
        &mut self.list
    }

    /// The level shown.
    pub fn top(&self) -> &Level {
        self.opened.last().unwrap_or(&self.list)
    }

    pub fn top_mut(&mut self) -> &mut Level {
        self.opened.last_mut().unwrap_or(&mut self.list)
    }

    /// The levels open, the list's included.
    pub fn depth(&self) -> usize {
        1 + self.opened.len()
    }

    pub fn open(&mut self, level: Level) {
        self.opened.push(level);
    }

    /// Closes the level on top, unless it is the list.
    pub fn close(&mut self) {
        self.opened.pop();
    }

    /// The levels open, the list first.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Level> {
        std::iter::once(&self.list).chain(&self.opened)
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Level> {
        std::iter::once(&mut self.list).chain(&mut self.opened)
    }
}

/// The rows of `channels`, keyed with `prefix`.
pub(super) fn rows(channels: &[Channel], prefix: &str, language: Language) -> Vec<Row> {
    let now = clock::now();
    let row = |(i, channel): (usize, &Channel)| {
        let detail = match &channel.play {
            Ok(Play::Folder(_)) => text!(language, "desktop-folder"),
            Ok(Play::Source(item) | Play::Signals(item)) if prefix == SEARCH => item.source.name.clone(),
            _ => channel.group.clone().unwrap_or_default(),
        };
        Row {
            key: format!("{prefix}-{i}"),
            title: channel.title(language).to_string(),
            time: channel.starts_at.map(|at| clock::time(at, now)),
            started: channel.started(now),
            detail,
            channel: channel.clone(),
        }
    };
    channels.iter().enumerate().map(row).collect()
}

#[cfg(test)]
mod tests {
    use mana_core::catalog::m3u;

    use super::*;

    /// A channel of an M3U list named `name`; unnamed when empty.
    fn channel(name: &str) -> Channel {
        m3u::parse(&format!("#EXTINF:-1,{name}\nhttps://a.invalid/one.m3u8\n")).remove(0)
    }

    #[test]
    fn closing_goes_back_a_level_and_never_past_the_list() {
        let mut levels = Levels::new(Vec::new());
        levels.open(Level { kind: Kind::Folder(Box::new(channel("F"))), rows: Vec::new(), focus: 0 });
        levels.open(Level { kind: Kind::Search, rows: Vec::new(), focus: 0 });
        assert!(levels.depth() == 3 && matches!(levels.top().kind, Kind::Search));
        levels.close();
        assert!(matches!(levels.top().kind, Kind::Folder(_)));
        levels.close();
        levels.close();
        assert_eq!(levels.depth(), 1);
        assert!(matches!(levels.top().kind, Kind::List), "the list stays");
    }

    #[test]
    fn a_new_language_renames_the_rows_and_keeps_the_focus() {
        let channels = [channel("One"), channel("")];
        let mut level = Level { kind: Kind::List, rows: rows(&channels, LIST, Language::English), focus: 1 };
        level.relabel(Language::Italian);
        let titles: Vec<&str> = level.rows.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(titles, ["One", "Canale senza nome"]);
        assert_eq!((level.focus, level.rows[1].key.as_str()), (1, "l-1"));
    }
}
