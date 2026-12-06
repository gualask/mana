//! The window's state: the home screen while nothing plays, the video
//! with the list over it while something does; the levels of the list
//! (levels.rs) and what the keys do with them (keys.rs); what the threads
//! bring, the list, a folder's events, an event's signals, the logos
//! (logos.rs); the settings screen (setup.rs); the search (search.rs); what
//! plays, through the core's viewing session; and what the status says
//! (note.rs).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use mana_core::catalog::Channel;
use mana_core::catalog::folder::Folders;
use mana_core::catalog::search::Index;
use mana_core::catalog::update::{Outcome, Updater};
use mana_core::language::{Choice, Language};
use mana_core::look;
use mana_core::session::info::{Info, Panel};
use mana_core::session::quality::Menu;
use mana_core::session::{Candidates, Program, Session, chosen_at_once};
use mana_core::source::Selection;
use rune::{NativeSurface, Pixels, Tx};
use url::Url;

mod keys;
mod levels;
mod logos;
mod note;
mod search;
pub mod setup;

pub use levels::{Action, Kind, Level, Levels, Row};
use levels::{rows, signal_row};
use logos::Logos;
pub use note::Note;
use search::Search;
use setup::Setup;

use crate::awake::Awake;
use crate::backend::{self, Volume};

/// How often to look at what the threads brought. The video's pictures wake
/// the window themselves: since anomalyco/rune#1141 was fixed, every picture
/// pushed at 50 fps is drawn without the window asking for frames.
const IDLE: Duration = Duration::from_millis(100);
/// How long the volume's bar shows after the volume changed.
const VOLUME_SHOWN: Duration = Duration::from_secs(2);

/// What has the focus on the home screen: a row, or one of the buttons
/// at the top right, reached with right as on the TV.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Focus {
    Rows,
    Search,
    Settings,
}

pub struct App {
    /// Where the list, its copies and the language chosen are kept.
    data: PathBuf,
    pub surface: NativeSurface,
    /// The background of the screens without a video.
    pub background: Pixels,
    pub language: Language,
    /// The language chosen in the settings.
    pub choice: Choice,
    pub levels: Levels,
    pub focus: Focus,
    /// The list is open over the video.
    pub list_open: bool,
    /// Changes with every change of rows: Rune reads the keys of virtual
    /// rows again only then.
    pub version: usize,
    revealed: Option<String>,
    pub updater: Updater,
    pub setup: Setup,
    /// The text of the last search and what it looks in.
    pub search: Search,
    folders: Folders,
    pub logos: Logos,
    /// The signals asked of an event: its channel and the item asked.
    asking: Option<(Channel, Selection, Candidates)>,
    pub session: Session,
    /// When the information panel shows over the video.
    pub info: Panel,
    /// Open over the video with right, while the live stream offers a choice.
    pub quality_menu: Option<Menu>,
    pub volume: Volume,
    /// When the volume last changed.
    volume_changed: Option<Instant>,
    pub note: Note,
    /// The display kept awake while a video plays.
    awake: Option<Awake>,
}

impl App {
    pub fn new(data: &Path, list: Option<Url>) -> Self {
        let (surface, volume) = (NativeSurface::new(), Volume::default());
        let choice = Choice::load(data);
        let language = setup::resolved(choice);
        // The list given at start is chosen, as the phone chooses it on the
        // TV: once downloaded, it is the one of the next starts too.
        let (saved, mut updater) = Updater::start(data, None);
        if let Some(url) = list {
            updater.change(url);
        }
        let rows = saved.as_deref().map(|channels| rows(channels, levels::LIST, language)).unwrap_or_default();
        Self {
            data: data.to_path_buf(),
            session: Session::new(backend::open(surface.clone(), volume.clone())),
            surface,
            background: background(),
            volume,
            volume_changed: None,
            language,
            choice,
            levels: Levels::new(rows),
            focus: Focus::Rows,
            list_open: false,
            version: 0,
            revealed: None,
            updater,
            setup: Setup::new(),
            search: Search::new(Index::new(Vec::new())),
            folders: Folders::new(data),
            logos: Logos::new(data),
            asking: None,
            info: Panel::default(),
            quality_menu: None,
            note: Note::None,
            awake: None,
        }
    }

    /// Whether the home screen shows, nothing playing.
    pub fn home(&self) -> bool {
        !self.session.is_playing()
    }

    /// Whether the rows show: on the home screen, or over the video.
    pub fn rows_shown(&self) -> bool {
        (self.home() && !self.setup.open) || self.list_open
    }

    /// Takes what the threads brought and keeps the focused row in view;
    /// whether the window must be drawn again.
    pub fn poll(&mut self, tx: &mut Tx) -> bool {
        let mut changed = self.take_list() | self.take_folders() | self.take_signals() | self.logos.take();
        // The volume's bar goes once its time is up.
        changed |= self.volume_changed.take_if(|at| at.elapsed() >= VOLUME_SHOWN).is_some();
        if let Some(stats) = self.session.stats() {
            self.info.follow(&stats);
        }
        self.drop_fallen_quality_menu();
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
            self.setup.outcome(&update);
            // A failure leaves the list shown: the updater keeps it for
            // the list's state.
            if let Outcome::Channels { channels, .. } = &update.outcome {
                self.show_list(channels);
            }
        }
        changed
    }

    /// The list's channels, downloaded: the focus stays within them.
    fn show_list(&mut self, channels: &[Channel]) {
        let list = self.levels.list_mut();
        list.rows = rows(channels, levels::LIST, self.language);
        list.focus = list.focus.min(list.rows.len().saturating_sub(1));
        self.version += 1;
    }

    fn take_folders(&mut self) -> bool {
        let mut changed = false;
        while let Some(update) = self.folders.poll() {
            changed = true;
            // The answer of a folder no longer open is only saved.
            if !self.levels.iter().any(|l| l.folder().is_some_and(|folder| folder.name == update.name)) {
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
        let Some(level) = self.levels.iter_mut().find(|l| l.folder().is_some_and(|folder| folder.name == name)) else { return };
        let focused = level.rows.get(level.focus).map(|r| r.title.clone());
        level.rows = rows(channels, name, language);
        level.focus = focused.and_then(|title| level.rows.iter().position(|r| r.title == title)).unwrap_or(0);
        if matches!(self.note, Note::FolderLoading | Note::FolderFailed(_)) {
            self.note = Note::None;
        }
    }

    fn take_signals(&mut self) -> bool {
        let Some(answer) = self.asking.as_ref().and_then(|(_, _, asking)| asking.poll()) else { return false };
        let (event, selection, _) = self.asking.take().expect("asked");
        match answer {
            Ok(candidates) if chosen_at_once(&candidates).is_some() => {
                let chosen = Selection { candidate: chosen_at_once(&candidates).cloned(), ..selection };
                self.play(event.title(self.language).into_owned(), Program::Source(chosen));
            }
            Ok(candidates) => {
                let rows = candidates.into_iter().enumerate().map(|(i, c)| signal_row(i, c, &selection)).collect();
                self.levels.open(Level { kind: Kind::Signals(event), rows, focus: 0 });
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

    /// What the information panel says over the video, while it shows.
    pub fn info(&self) -> Option<Info> {
        let stats = self.session.stats().filter(|stats| !self.home() && self.info.shown(stats))?;
        Some(Info::of(&stats, self.info.watched(), self.language))
    }

    /// Closes the quality menu once it no longer stands over the viewing,
    /// as after a pause or a stop.
    fn drop_fallen_quality_menu(&mut self) {
        let stats = self.session.stats();
        self.quality_menu.take_if(|menu| !menu.stands(stats.as_ref()));
    }
}

/// The background the screens without a video share, in pixels.
fn background() -> Pixels {
    let (picture, pixels) = (look::background(), Pixels::new());
    pixels.set(picture.width, picture.height, picture.rgba);
    pixels
}
