//! The window's state: the home screen while nothing plays, the video
//! with the list over it while something does; the levels of the list
//! (levels.rs) and what the keys do with them (keys.rs); what the threads
//! bring, the list, a folder's events, an event's signals, the logos
//! (logos.rs); what plays, through the core's viewing session; and what the
//! status says.

use std::path::Path;
use std::time::{Duration, Instant};

use mana_core::catalog::Channel;
use mana_core::catalog::folder::Folders;
use mana_core::catalog::update::{self, Outcome, Updater};
use mana_core::language::{Language, Localized};
use mana_core::look;
use mana_core::session::{Candidates, Program, Session, chosen_at_once};
use mana_core::source::Selection;
use mana_core::text;
use rune::{NativeSurface, Pixels, Tx};
use url::Url;

mod keys;
mod levels;
mod logos;

pub use levels::{Action, Kind, Level, Levels, Row};
use levels::{rows, signal_row};
use logos::Logos;

use crate::awake::Awake;
use crate::backend::{self, Volume};

/// How often to look at what the threads brought. The video's pictures wake
/// the window themselves: since anomalyco/rune#1141 was fixed, every picture
/// pushed at 50 fps is drawn without the window asking for frames.
const IDLE: Duration = Duration::from_millis(100);
/// How long the volume's bar shows after the volume changed.
const VOLUME_SHOWN: Duration = Duration::from_secs(2);

/// What the status says, kept as it happened: it reads in the language of
/// each frame.
pub enum Note {
    None,
    ListDownloading,
    ListUnavailable(update::Failure),
    ListNotSet,
    FolderLoading,
    FolderFailed(mana_core::source::run::Failure),
    SignalsAsking,
    SignalsNone(mana_core::source::run::Failure),
    Unplayable(String, mana_core::catalog::ChannelError),
    NotStarted(mana_core::session::Failure),
}

/// What has the focus on the home screen: a row, or one of the buttons
/// at the top right, reached with right as on the TV.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Focus {
    Rows,
    Search,
    Settings,
}

pub struct App {
    pub surface: NativeSurface,
    /// The background of the screens without a video.
    pub background: Pixels,
    pub language: Language,
    pub levels: Levels,
    pub focus: Focus,
    /// The list is open over the video.
    pub list_open: bool,
    /// Changes with every change of rows: Rune reads the keys of virtual
    /// rows again only then.
    pub version: usize,
    revealed: Option<String>,
    updater: Updater,
    folders: Folders,
    pub logos: Logos,
    asking: Option<(String, Selection, Candidates)>,
    pub session: Session,
    pub volume: Volume,
    /// When the volume last changed.
    volume_changed: Option<Instant>,
    pub note: Note,
    /// The display kept awake while a video plays.
    awake: Option<Awake>,
}

/// What the home screen says first: that no list is chosen, or that the
/// chosen one is on its way while there is no copy of it.
fn first_note(chosen: bool, rows: &[Row]) -> Note {
    match () {
        _ if !chosen => Note::ListNotSet,
        _ if rows.is_empty() => Note::ListDownloading,
        _ => Note::None,
    }
}

impl App {
    pub fn new(data: &Path, list: Option<Url>, language: Language) -> Self {
        let (surface, volume) = (NativeSurface::new(), Volume::default());
        // The list given at start is chosen, as the phone chooses it on the
        // TV: once downloaded, it is the one of the next starts too.
        let (saved, mut updater) = Updater::start(data, None);
        let given = list.map(|url| updater.change(url)).is_some();
        let rows = saved.as_deref().map(|channels| rows(channels, "l", language)).unwrap_or_default();
        let note = first_note(updater.url().is_some() || given, &rows);
        let (picture, background) = (look::background(), Pixels::new());
        background.set(picture.width, picture.height, picture.rgba);
        Self {
            session: Session::new(backend::open(surface.clone(), volume.clone())),
            surface,
            background,
            volume,
            volume_changed: None,
            language,
            levels: Levels::new(rows),
            focus: Focus::Rows,
            list_open: false,
            version: 0,
            revealed: None,
            updater,
            folders: Folders::new(data),
            logos: Logos::new(data),
            asking: None,
            note,
            awake: None,
        }
    }

    /// Whether the home screen shows, nothing playing.
    pub fn home(&self) -> bool {
        !self.session.is_playing()
    }

    /// Whether the rows show: on the home screen, or over the video.
    pub fn rows_shown(&self) -> bool {
        self.home() || self.list_open
    }

    /// Takes what the threads brought and keeps the focused row in view;
    /// whether the window must be drawn again.
    pub fn poll(&mut self, tx: &mut Tx) -> bool {
        let mut changed = self.take_list() | self.take_folders() | self.take_signals() | self.logos.take();
        // The volume's bar goes once its time is up.
        changed |= self.volume_changed.take_if(|at| at.elapsed() >= VOLUME_SHOWN).is_some();
        if self.rows_shown() {
            let top = self.levels.top();
            self.logos.want(&top.rows, top.focus);
        }
        self.keep_awake();
        tx.wake_after(IDLE);
        self.reveal_focus(tx) || changed || self.session.is_playing()
    }

    /// Keeps the display awake while a video plays, not while it is paused.
    fn keep_awake(&mut self) {
        let playing = self.session.is_playing() && !self.session.is_paused();
        if playing != self.awake.is_some() {
            self.awake = if playing { Awake::hold() } else { None };
        }
    }

    /// Scrolls the focused row into view when the rows show and it moved;
    /// whether it did.
    fn reveal_focus(&mut self, tx: &mut Tx) -> bool {
        let top = self.levels.top();
        let wanted = self.rows_shown().then(|| top.rows.get(top.focus).map(|r| r.key.clone())).flatten();
        if self.revealed == wanted {
            return false;
        }
        if let Some(key) = &wanted {
            tx.scroll_into_view(key.clone());
        }
        self.revealed = wanted;
        true
    }

    fn take_list(&mut self) -> bool {
        let mut changed = false;
        while let Some(update) = self.updater.poll() {
            changed = true;
            match update.outcome {
                Outcome::Channels { channels, .. } => self.show_list(&channels),
                Outcome::Failed(failure) => self.note = Note::ListUnavailable(failure),
            }
        }
        changed
    }

    /// The list's channels, downloaded: the focus stays within them.
    fn show_list(&mut self, channels: &[Channel]) {
        let list = self.levels.list_mut();
        list.rows = rows(channels, "l", self.language);
        list.focus = list.focus.min(list.rows.len().saturating_sub(1));
        self.version += 1;
        if matches!(self.note, Note::ListDownloading | Note::ListUnavailable(_)) {
            self.note = Note::None;
        }
    }

    fn take_folders(&mut self) -> bool {
        let mut changed = false;
        while let Some(update) = self.folders.poll() {
            changed = true;
            // The answer of a folder no longer open is only saved.
            if !self.levels.iter().any(|l| l.kind == Kind::Folder(update.name.clone())) {
                continue;
            }
            match update.outcome {
                Ok(channels) => self.show_folder(&update.name, &channels),
                Err(failure) => self.note = Note::FolderFailed(failure),
            }
            self.version += 1;
        }
        changed
    }

    /// The events of the open folder `name`: the focus stays on the same
    /// event.
    fn show_folder(&mut self, name: &str, channels: &[Channel]) {
        let language = self.language;
        let Some(level) = self.levels.iter_mut().find(|l| l.kind == Kind::Folder(name.to_string())) else { return };
        let focused = level.rows.get(level.focus).map(|r| r.title.clone());
        level.rows = rows(channels, name, language);
        level.focus = focused.and_then(|title| level.rows.iter().position(|r| r.title == title)).unwrap_or(0);
        if matches!(self.note, Note::FolderLoading | Note::FolderFailed(_)) {
            self.note = Note::None;
        }
    }

    fn take_signals(&mut self) -> bool {
        let Some(answer) = self.asking.as_ref().and_then(|(_, _, asking)| asking.poll()) else { return false };
        let (name, selection, _) = self.asking.take().expect("asked");
        match answer {
            Ok(candidates) if chosen_at_once(&candidates).is_some() => {
                let chosen = Selection { candidate: chosen_at_once(&candidates).cloned(), ..selection };
                self.play(name, Program::Source(chosen));
            }
            Ok(candidates) => {
                let rows = candidates.into_iter().enumerate().map(|(i, c)| signal_row(i, c, &selection)).collect();
                let title = format!("{} · {name}", text!(self.language, "signals-title"));
                self.levels.open(Level { kind: Kind::Signals(name), title, rows, focus: 0 });
                self.version += 1;
                self.note = Note::None;
            }
            Err(failure) => self.note = Note::SignalsNone(failure),
        }
        true
    }

    /// Raises or lowers the volume a step, or mutes it or not.
    pub(super) fn change_volume(&mut self, change: impl FnOnce(&Volume)) {
        change(&self.volume);
        self.volume_changed = Some(Instant::now());
    }

    /// Whether the volume changed a moment ago: its bar shows.
    pub fn volume_shown(&self) -> bool {
        self.volume_changed.is_some_and(|at| at.elapsed() < VOLUME_SHOWN)
    }

    /// The status line: the note, else the viewing's state.
    pub fn status(&self) -> Option<String> {
        let language = self.language;
        Some(match &self.note {
            Note::ListDownloading => text!(language, "home-list-downloading"),
            Note::ListUnavailable(reason) => text!(language, "home-list-unavailable", reason = reason.text(language)),
            Note::ListNotSet => text!(language, "desktop-list-not-set"),
            Note::FolderLoading => text!(language, "folder-loading"),
            Note::FolderFailed(failure) => text!(language, "folder-unavailable", reason = failure.text(language)),
            Note::SignalsAsking => text!(language, "signals-asking"),
            Note::SignalsNone(failure) => failure.text(language),
            Note::Unplayable(name, error) => format!("{name}: {}", error.text(language)),
            Note::NotStarted(failure) => failure.text(language),
            Note::None => self.session.stats()?.state.text(language),
        })
    }

    /// What plays, by name.
    pub fn playing(&self) -> Option<String> {
        self.session.stats().map(|stats| stats.name)
    }
}
