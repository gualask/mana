//! The signals menu, the same on every screen: the candidates of a channel
//! or event whose source gives several, which the viewer chooses among. An
//! only one plays at once. Mana does not pass to another by itself: when the
//! one chosen fails, the menu opens again with the reason, and asks the
//! source again, as the signals may have changed. It stays with the channel
//! while what it chose plays, to choose another; each app opens it, sends
//! it the keys and draws what it shows.

use std::collections::BTreeMap;
use std::ops::Range;

use super::{Candidates, Failure, State, Stats, chosen_at_once};
use crate::clock;
use crate::language::{Language, Localized};
use crate::source::Selection;
use crate::source::run::{self, Candidate};
use crate::text;

pub struct Menu {
    /// The channel's name, as the viewing is called.
    pub name: String,
    /// The channel's item, without a candidate chosen.
    selection: Selection,
    signals: Signals,
    focus: usize,
    /// The id of the candidate playing, once one was chosen.
    in_use: Option<String>,
    /// Why candidates chosen before failed, by id.
    failed: BTreeMap<String, Failure>,
    /// The source asked again, the signals found still shown meanwhile.
    again: Option<Candidates>,
}

enum Signals {
    Asking(Candidates),
    Found(Vec<Candidate>),
    /// The source gave none, or could not be asked.
    None(run::Failure),
}

/// What changed as the menu followed the source and the viewing.
#[derive(Debug, PartialEq)]
pub enum Change {
    Nothing,
    /// What it shows: the signals came, or came again.
    Shown,
    /// The source gave one signal, chosen: to play at once.
    Play(Selection),
    /// The signal in use failed: the menu opens again with the reason.
    Failed,
}

/// What the menu shows, in a language.
pub struct Shown {
    /// «Signals» and the channel.
    pub title: String,
    /// When the event starts, if it has not yet.
    pub not_started: Option<String>,
    /// In place of the signals: the source asked, or why it gave none.
    pub note: Option<String>,
    pub rows: Vec<Signal>,
    pub focus: usize,
    /// Why the focused signal failed, if it did.
    pub reason: Option<String>,
}

/// A signal: its label, and whether it is in use or failed.
pub struct Signal {
    pub label: String,
    pub mark: Option<String>,
}

impl Menu {
    /// Asks the source of `selection` for its item's candidates.
    pub fn ask(name: String, selection: Selection) -> Self {
        let signals = Signals::Asking(Candidates::ask(&selection));
        Self { name, selection, signals, focus: 0, in_use: None, failed: BTreeMap::new(), again: None }
    }

    /// Follows the source and the viewing of `stats`: takes the source's
    /// answer once it came, choosing an only signal, or the answer asked
    /// again; marks the signal in use once its viewing failed, and asks
    /// the source again.
    pub fn follow(&mut self, stats: Option<&Stats>) -> Change {
        let again = self.take_again();
        if let Signals::Asking(asking) = &self.signals
            && let Some(answer) = asking.poll()
        {
            self.signals = match answer {
                Ok(found) => Signals::Found(found),
                Err(failure) => Signals::None(failure),
            };
            if chosen_at_once(self.candidates()).is_some() {
                return self.choose(0).map_or(Change::Shown, Change::Play);
            }
            return Change::Shown;
        }
        if self.in_use.is_some()
            && let Some(Stats { state: State::Failed(failure), .. }) = stats
        {
            self.fail(failure.clone());
            return Change::Failed;
        }
        if again { Change::Shown } else { Change::Nothing }
    }

    /// The signal in use failed for `failure`: it shows by its row, it is
    /// no longer in use, and the source is asked again.
    fn fail(&mut self, failure: Failure) {
        if let Some(id) = self.in_use.take() {
            self.failed.insert(id, failure);
        }
        if matches!(self.signals, Signals::Found(_)) {
            self.again = Some(Candidates::ask(&self.selection));
        }
    }

    /// The signals asked again, once they came, the focus kept on the same
    /// one if still offered; whether they replaced those shown.
    fn take_again(&mut self) -> bool {
        let Some(answer) = self.again.as_ref().and_then(Candidates::poll) else { return false };
        self.again = None;
        let Ok(found) = answer else { return false };
        let focused = self.candidates().get(self.focus).and_then(Candidate::id).map(str::to_string);
        self.focus = focused.and_then(|id| found.iter().position(|c| c.id() == Some(&id))).unwrap_or(0);
        self.signals = Signals::Found(found);
        true
    }

    /// Whether the source has not answered yet.
    pub fn asking(&self) -> bool {
        matches!(self.signals, Signals::Asking(_))
    }

    /// The candidates found, none while asking.
    fn candidates(&self) -> &[Candidate] {
        match &self.signals {
            Signals::Found(found) => found,
            _ => &[],
        }
    }

    /// Moves the focus by `delta` rows, stopping at either end.
    pub fn step(&mut self, delta: isize) {
        let last = self.candidates().len().saturating_sub(1) as isize;
        self.focus = (self.focus as isize + delta).clamp(0, last) as usize;
    }

    /// Moves the focus to the row `index`, under the pointer.
    pub fn set_focus(&mut self, index: usize) {
        self.focus = index.min(self.candidates().len().saturating_sub(1));
    }

    /// The channel's item with the focused candidate chosen, which the
    /// menu marks as in use from now on; none without signals.
    pub fn choose_focused(&mut self) -> Option<Selection> {
        self.choose(self.focus)
    }

    /// The channel's item with the candidate at `index` chosen, which the
    /// menu marks as in use from now on.
    fn choose(&mut self, index: usize) -> Option<Selection> {
        let candidate = self.candidates().get(index)?.clone();
        self.in_use = candidate.id().map(str::to_string);
        self.focus = index;
        Some(Selection { candidate: Some(candidate), ..self.selection.clone() })
    }

    /// What the menu shows in `language`.
    pub fn shown(&self, language: Language) -> Shown {
        let now = clock::now();
        let not_started = self.selection.item.starts_at().filter(|&at| at > now);
        let note = match &self.signals {
            Signals::Asking(_) => Some(text!(language, "signals-asking")),
            Signals::None(failure) => Some(failure.text(language)),
            Signals::Found(_) => None,
        };
        let candidates = self.candidates();
        let rows = candidates.iter().enumerate().map(|(i, candidate)| Signal { label: candidate.label(i), mark: self.mark(candidate, language) });
        let focused = candidates.get(self.focus).and_then(Candidate::id).and_then(|id| self.failed.get(id));
        Shown {
            title: format!("{} · {}", text!(language, "signals-title"), self.name),
            not_started: not_started.map(|at| text!(language, "signals-not-started", time = clock::time(at, now))),
            note,
            rows: rows.collect(),
            focus: self.focus,
            reason: focused.map(|failure| failure.text(language)),
        }
    }

    /// «In use» or «failed» by the signal `candidate`, when it is.
    fn mark(&self, candidate: &Candidate, language: Language) -> Option<String> {
        let id = candidate.id()?;
        if self.in_use.as_deref() == Some(id) {
            Some(text!(language, "signals-in-use"))
        } else {
            self.failed.contains_key(id).then(|| text!(language, "signals-failed"))
        }
    }
}

impl Shown {
    /// The rows shown when `rows` fit: from the first, until the focus has
    /// to scroll them.
    pub fn window(&self, rows: usize) -> Range<usize> {
        let first = self.focus.saturating_sub(rows.saturating_sub(1));
        first..self.rows.len().min(first + rows)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::source::{Item, Source};

    use super::*;

    fn candidate(fields: &[(&str, &str)]) -> Candidate {
        Candidate { fields: fields.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect() }
    }

    /// A menu with `found` signals, as the source answered.
    fn menu(found: Vec<Candidate>) -> Menu {
        let text = "id = \"e\"\nname = \"E\"\n[[resolve.steps]]\nid = \"s\"\nop = \"stream\"\nurl = \"https://a.invalid/x.m3u8\"\n";
        let source = Arc::new(Source::from_toml(text).unwrap());
        let selection = Selection { source, item: Item { fields: BTreeMap::new() }, device: String::new(), candidate: None };
        Menu {
            name: "Event".into(),
            selection,
            signals: Signals::Found(found),
            focus: 0,
            in_use: None,
            failed: BTreeMap::new(),
            again: None,
        }
    }

    fn three() -> Menu {
        menu(vec![candidate(&[("id", "a"), ("label", "Main")]), candidate(&[("id", "b")]), candidate(&[("label", "")])])
    }

    fn failed() -> Stats {
        Stats { state: State::Failed(Failure::Thread("gone".into())), ..Stats::default() }
    }

    #[test]
    fn a_signal_reads_as_its_label_else_its_id_else_its_number() {
        let shown = three().shown(Language::English);
        let labels: Vec<&str> = shown.rows.iter().map(|row| row.label.as_str()).collect();
        assert_eq!(labels, ["Main", "b", "3"]);
        assert_eq!(shown.title, "Signals · Event");
        assert!(shown.note.is_none() && shown.not_started.is_none());
    }

    #[test]
    fn the_focus_stops_at_either_end_and_the_rows_scroll_to_it() {
        let mut menu = three();
        menu.step(-1);
        assert_eq!(menu.focus, 0);
        assert_eq!(menu.shown(Language::English).window(2), 0..2);
        menu.step(5);
        assert_eq!(menu.focus, 2);
        assert_eq!(menu.shown(Language::English).window(2), 1..3);
        assert_eq!(menu.shown(Language::English).window(12), 0..3);
        menu.set_focus(9);
        assert_eq!(menu.focus, 2);
    }

    #[test]
    fn a_signal_chosen_is_in_use_until_its_viewing_fails() {
        let mut menu = three();
        assert_eq!(menu.follow(Some(&failed())), Change::Nothing, "nothing chosen, nothing failed");
        menu.step(1);
        let chosen = menu.choose_focused().unwrap();
        assert_eq!(chosen.candidate.unwrap().fields["id"], "b");
        assert_eq!(menu.shown(Language::English).rows[1].mark.as_deref(), Some("in use"));
        assert_eq!(menu.follow(None), Change::Nothing);
        assert_eq!(menu.follow(Some(&failed())), Change::Failed);
        assert!(menu.in_use.is_none() && menu.again.is_some(), "the source is asked again");
        let shown = menu.shown(Language::English);
        assert_eq!(shown.rows[1].mark.as_deref(), Some("does not play"));
        assert_eq!(shown.reason.as_deref(), Some("gone"));
        assert_eq!(menu.follow(Some(&failed())), Change::Nothing, "it failed once");
    }

    #[test]
    fn without_signals_nothing_is_chosen() {
        let mut menu = menu(Vec::new());
        assert!(menu.choose_focused().is_none());
        menu.step(1);
        assert_eq!(menu.focus, 0);
    }
}
