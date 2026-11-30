//! The levels the list goes through, as on the TV: the channels, a
//! folder's events, an event's signals; each a list of rows.

use mana_core::catalog::logos::room_for_logos;
use mana_core::catalog::{Channel, Play};
use mana_core::clock;
use mana_core::language::Language;
use mana_core::source::Selection;
use mana_core::source::run::Candidate;
use mana_core::text;

/// What OK does on a row.
pub enum Action {
    Channel(Channel),
    Signal(Selection),
}

pub struct Row {
    pub key: String,
    pub title: String,
    /// The event's time in local time, if it is one.
    pub time: Option<String>,
    /// Whether the event has started: its time shows as a live stream's.
    pub started: bool,
    pub detail: String,
    pub action: Action,
}

impl Row {
    /// The channel of the row, unless it is a signal.
    pub fn channel(&self) -> Option<&Channel> {
        match &self.action {
            Action::Channel(channel) => Some(channel),
            Action::Signal(_) => None,
        }
    }
}

#[derive(PartialEq)]
pub enum Kind {
    List,
    /// The events of the folder with this name in the list.
    Folder(String),
    /// The signals of the event with this name.
    Signals(String),
}

pub struct Level {
    pub kind: Kind,
    pub title: String,
    pub rows: Vec<Row>,
    pub focus: usize,
}

impl Level {
    /// Whether its rows leave room for a logo (`room_for_logos`).
    pub fn with_logos(&self) -> bool {
        room_for_logos(self.rows.iter().filter_map(Row::channel))
    }
}

/// The levels open, the list first: the list never closes, so there is
/// always a level on top.
pub struct Levels {
    list: Level,
    /// A folder, then an event's signals, opened from the list.
    opened: Vec<Level>,
}

impl Levels {
    /// The list of `rows`, alone.
    pub fn new(rows: Vec<Row>) -> Self {
        Self { list: Level { kind: Kind::List, title: String::new(), rows, focus: 0 }, opened: Vec::new() }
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
        let folder = matches!(channel.play, Ok(Play::Folder(_)));
        let detail = if folder { text!(language, "desktop-folder") } else { channel.group.clone().unwrap_or_default() };
        Row {
            key: format!("{prefix}-{i}"),
            title: channel.title(language).to_string(),
            time: channel.starts_at.map(|at| clock::time(at, now)),
            started: channel.started(now),
            detail,
            action: Action::Channel(channel.clone()),
        }
    };
    channels.iter().enumerate().map(row).collect()
}

pub(super) fn signal_row(i: usize, candidate: Candidate, selection: &Selection) -> Row {
    let title = candidate.label(i);
    let detail = candidate.fields.get("type").cloned().unwrap_or_default();
    let chosen = Selection { candidate: Some(candidate), ..selection.clone() };
    Row { key: format!("s-{i}"), title, time: None, started: false, detail, action: Action::Signal(chosen) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_goes_back_a_level_and_never_past_the_list() {
        let mut levels = Levels::new(Vec::new());
        levels.open(Level { kind: Kind::Folder("f".into()), title: String::new(), rows: Vec::new(), focus: 0 });
        levels.open(Level { kind: Kind::Signals("e".into()), title: String::new(), rows: Vec::new(), focus: 0 });
        assert!(levels.depth() == 3 && levels.top().kind == Kind::Signals("e".into()));
        levels.close();
        assert!(levels.top().kind == Kind::Folder("f".into()));
        levels.close();
        levels.close();
        assert_eq!(levels.depth(), 1);
        assert!(levels.top().kind == Kind::List, "the list stays");
        assert!(levels.iter().map(|l| &l.kind).eq([&Kind::List]));
    }
}
