//! Feasibility screens: the channels of the list and the local test clips,
//! and over the video the information panel, the channel list and the quality
//! menu. Not the product UI.

pub mod channel_list;
mod folders;
mod footer;
pub mod gfx;
mod hits;
mod home;
mod info;
mod language;
mod list_updates;
mod loader;
pub mod logos;
mod panel;
mod play;
mod qr;
pub mod quality_menu;
mod search;
pub mod signals_menu;
mod setup;
pub mod text;
mod video;

use std::path::{Path, PathBuf};

use channel_list::ChannelList;
use folders::OpenFolder;
use hits::Hits;
use mana_core::session::info::Panel;
use mana_core::session::quality::Menu;
use gfx::{Color, IMAGE_SLOTS, Renderer};
use language::Languages;
pub use mana_core::look::loader::REDRAW as LOADER_REDRAW;
use logos::Logos;
use mana_core::catalog::folder::Folders;
use mana_core::catalog::update::Updater;
use mana_core::session::{Session, Stats};
use play::Message;
use search::Search;
use mana_core::session::signals;
use setup::Setup;
use text::Text;

use crate::palette;
use crate::platform::DATA_DIR;
use crate::platform::keys::Action;
use crate::settings;

/// Layout is authored for a 1920×1080 surface and scaled to the real one.
const DESIGN_HEIGHT: f32 = 1080.0;

const BACKGROUND: Color = Color::hex(palette::BACKGROUND);
const ROW: Color = Color::hex(palette::ROW);
const FOCUS: Color = Color::hex(palette::FOCUS);
const TEXT: Color = Color::hex(palette::TEXT);
const MUTED: Color = Color::hex(palette::MUTED);
const ERROR: Color = Color::hex(palette::ERROR);
const OK: Color = Color::hex(palette::OK);

pub enum Outcome {
    Continue,
    Exit,
}

pub struct App {
    session: Session,
    /// The language the screens and the phone's page are in.
    languages: Languages,
    clips: Vec<PathBuf>,
    /// The home screen's focused row, among the channels then the clips.
    focus: usize,
    /// The first row shown: the list scrolls only when the focus leaves
    /// the rows shown, so that a row stays under the pointer.
    home_first: usize,
    message: Option<Message>,
    /// The channels, on the home screen and over the video: the list's,
    /// or the events of the folder open.
    channels: ChannelList,
    /// The sources' catalogues, read as their folders open.
    folders: Folders,
    /// The folder whose events are shown, if one is open.
    folder: Option<OpenFolder>,
    /// Downloads the list, at start and when the phone sends a URL; none
    /// with the tests' lists.
    updater: Option<Updater>,
    /// The settings file whose `list` wins over the URL chosen, if any.
    list_file: Option<PathBuf>,
    /// The home screen's «Settings» has the focus instead of a row.
    settings_focused: bool,
    /// The home screen's «Search» has the focus instead of a row.
    search_focused: bool,
    /// The search, while open: over the home screen, found again after
    /// what it played.
    search: Option<Search>,
    /// The settings screen, while open.
    setup: Option<Setup>,
    channels_open: bool,
    logos: Logos,
    /// Open over the video with Right, while it stands over the viewing.
    quality_menu: Option<Menu>,
    /// The signals of the channel chosen last, when its source gives
    /// several: kept while it plays, so that Left opens them again.
    signals: Option<signals::Menu>,
    signals_open: bool,
    /// Over the video, toggled with Up or Down and closed at first: a static
    /// panel left on screen can mark an OLED panel.
    info: Panel,
    /// The rows of the last frame, for the pointer.
    hits: Hits,
}

impl App {
    /// The quality starts as the settings set it, then follows the menu for
    /// every channel. The channels are those of the tests' list, if copied,
    /// else the copy of the list saved, replaced by the list downloaded
    /// once it arrives.
    pub fn new(session: Session) -> Self {
        let loaded = settings::load();
        mana_core::log::set_debug(loaded.debug);
        let languages = Languages::start(loaded.locale);
        session.set_quality(loaded.quality);
        let (list, list_file) = loaded.list.unzip();
        let (channels, updater) = list_updates::channels(list, loaded.tests.ui_test);
        Self {
            session,
            languages,
            clips: home::clips(),
            focus: 0,
            home_first: 0,
            message: None,
            channels,
            folders: Folders::default(),
            folder: None,
            updater,
            list_file,
            settings_focused: false,
            search_focused: false,
            search: None,
            setup: None,
            channels_open: false,
            logos: Logos::new(IMAGE_SLOTS, Path::new(DATA_DIR)),
            quality_menu: None,
            signals: None,
            signals_open: false,
            info: Panel::default(),
            hits: Hits::default(),
        }
    }

    /// Whether the screens know their language: the first frame waits for
    /// the TV's, for at most `locale::LIMIT`.
    pub fn language_ready(&self) -> bool {
        self.languages.ready()
    }

    /// Whether logos are still arriving for the channels shown: the screen
    /// is redrawn often enough to show them, not at every frame.
    pub fn loading_logos(&self) -> bool {
        (self.channels_open || !self.session.is_playing()) && self.logos.loader.loading()
    }

    pub fn is_playing(&self) -> bool {
        self.session.is_playing()
    }

    /// Whether a viewing waits for its first frame, the loader turning, or
    /// the signals of a channel are on their way.
    pub fn waiting_for_video(&self) -> bool {
        self.session.stats().is_some_and(|stats| stats.waiting()) || self.signals.as_ref().is_some_and(signals::Menu::asking)
    }

    pub fn clips(&self) -> &[PathBuf] {
        &self.clips
    }

    /// The clip focused on the home screen, if a clip is: the clips are
    /// not in a folder.
    pub fn focused_clip(&self) -> Option<usize> {
        self.focus.checked_sub(self.channels.len()).filter(|&i| i < self.clips_shown().len())
    }

    /// The clips the home screen shows: none in a folder.
    fn clips_shown(&self) -> &[PathBuf] {
        if self.folder.is_some() { &[] } else { &self.clips }
    }

    pub fn channels(&self) -> &ChannelList {
        &self.channels
    }

    pub fn channels_open(&self) -> bool {
        self.channels_open
    }

    pub fn logos(&self) -> &Logos {
        &self.logos
    }

    /// The viewing's state and counters, while there is one.
    pub fn stats(&self) -> Option<Stats> {
        self.session.stats()
    }

    /// Whether a viewing stopped is still ending its threads.
    pub fn is_stopping(&self) -> bool {
        self.session.is_stopping()
    }

    /// Before the process ends: stops playback, waiting at most `limit`.
    /// Returns whether playback is done.
    pub fn close(&mut self, limit: std::time::Duration) -> bool {
        self.session.stop_within(limit)
    }

    /// Sends a key to what has it: the channel list or the quality menu
    /// open over the video, the video itself, or the list of clips.
    pub fn handle(&mut self, action: Action) -> Outcome {
        // The screen may change: its rows are known again once drawn.
        self.hits.clear();
        self.drop_fallen_quality_menu();
        if self.signals_open {
            self.handle_signals(action);
            return Outcome::Continue;
        }
        if !self.session.is_playing() {
            if self.setup.is_some() {
                self.handle_setup(action);
                return Outcome::Continue;
            }
            if self.search.is_some() {
                self.handle_search(action);
                return Outcome::Continue;
            }
            return self.handle_home(action);
        }
        if self.channels_open {
            self.handle_channels(action);
        } else if self.quality_menu.is_some() {
            self.handle_quality_menu(action);
        } else {
            self.handle_video(action);
        }
        Outcome::Continue
    }

    /// Draws the frame on a surface of `surface` drawable pixels.
    pub fn draw(&mut self, r: &mut Renderer, t: &mut Text, surface: (i32, i32)) {
        let s = surface.1 as f32 / DESIGN_HEIGHT;
        let language = self.languages.current();
        self.hits.clear();
        if self.session.is_playing() {
            self.draw_playback(r, t, s, surface, language);
        } else if self.setup.is_some() {
            self.draw_setup(r, t, s, surface, language);
        } else if let Some(search) = &self.search {
            r.begin(surface.0, surface.1, BACKGROUND);
            r.background();
            search.draw(r, t, s, &mut self.hits, language, self.folders.search_status(language));
        } else {
            self.draw_home(r, t, s, surface, language);
        }
        if self.signals_open
            && let Some(menu) = &self.signals
        {
            signals_menu::draw(menu, r, t, s, &mut self.hits, language);
        }
        r.finish();
    }

    fn draw_playback(&mut self, r: &mut Renderer, t: &mut Text, s: f32, surface: (i32, i32), language: mana_core::language::Language) {
        r.begin(surface.0, surface.1, Color::TRANSPARENT);
        if self.channels_open {
            self.logos.upload(r);
            self.channels.set_status(self.folder_status(language));
            self.channels.draw(r, t, &mut self.logos, s, &mut self.hits, language);
        } else {
            self.draw_over_video(r, t, s, surface, language);
        }
    }
}
