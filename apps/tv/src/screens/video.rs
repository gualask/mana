//! Over the video: the keys of the channel list, the quality menu and the
//! video itself, and the drawing of the panel and the menu.

use mana_core::catalog::Play;
use mana_core::language::Language;
use mana_core::log::log;
use mana_core::session::quality::Menu;

use super::gfx::Renderer;
use super::text::Text;
use super::{App, channel_list, info, loader, quality_menu};
use crate::platform::keys::Action;

impl App {
    pub(super) fn handle_channels(&mut self, action: Action) {
        match action {
            Action::Up => self.channels.step(-1),
            Action::Down => self.channels.step(1),
            Action::Left => self.channels.step(-channel_list::PAGE),
            Action::Right => self.channels.step(channel_list::PAGE),
            Action::Select => self.select_channel(),
            // Up a level, as on the home screen, then the list hides.
            Action::Back if self.folder.is_some() => self.close_folder(),
            Action::Back => self.channels_open = false,
        }
    }

    fn select_channel(&mut self) {
        // A folder opens in the list, which stays open.
        let folder = matches!(self.channels.focused().map(|c| &c.play), Some(Ok(Play::Folder(_))));
        match self.play_focused_channel() {
            Ok(()) => self.channels_open = folder,
            Err(reason) => self.channels.notice(reason),
        }
    }

    pub(super) fn handle_signals(&mut self, action: Action) {
        let Some(menu) = &mut self.signals else {
            self.signals_open = false;
            return;
        };
        match action {
            Action::Up => menu.step(-1),
            Action::Down => menu.step(1),
            Action::Select => self.play_signal(),
            Action::Back | Action::Left | Action::Right => self.signals_open = false,
        }
    }

    pub(super) fn handle_quality_menu(&mut self, action: Action) {
        let (Some(menu), Some(stats)) = (&mut self.quality_menu, self.session.stats()) else { return };
        match action {
            Action::Up => menu.step(&stats, -1),
            Action::Down => menu.step(&stats, 1),
            Action::Select => {
                self.session.set_quality(menu.focused(&stats));
                self.quality_menu = None;
            }
            Action::Back | Action::Left | Action::Right => self.quality_menu = None,
        }
    }

    pub(super) fn handle_video(&mut self, action: Action) {
        match action {
            Action::Back => self.stop_playback(),
            Action::Select => {
                self.channels_open = true;
            }
            Action::Up | Action::Down => self.info.toggle(),
            Action::Right => self.open_quality_menu(),
            Action::Left => self.signals_open = self.signals.is_some(),
        }
    }

    fn stop_playback(&mut self) {
        self.session.stop();
        log!("playback stopped");
        if self.search.is_some() {
            self.refresh_search();
        } else {
            self.refresh_folder();
        }
    }

    /// Opens the quality menu on the quality in use, when the live stream
    /// offers a choice.
    fn open_quality_menu(&mut self) {
        self.quality_menu = self.session.stats().as_ref().and_then(Menu::open);
    }

    /// Closes the quality menu once it no longer stands over the viewing,
    /// as after a pause or a stop.
    pub(super) fn drop_fallen_quality_menu(&mut self) {
        let stats = self.session.stats();
        self.quality_menu.take_if(|menu| !menu.stands(stats.as_ref()));
    }

    /// The loader until the first frame, the panel, when shown, and the
    /// quality menu, when open.
    pub(super) fn draw_over_video(&mut self, r: &mut Renderer, t: &mut Text, s: f32, surface: (i32, i32), language: Language) {
        self.drop_fallen_quality_menu();
        let Some(stats) = self.session.stats() else { return };
        self.info.follow(&stats);
        if stats.waiting() {
            loader::draw(r, s, surface, self.info.watched());
        }
        info::draw(&self.info, r, t, s, &stats, language);
        if let Some(menu) = &self.quality_menu {
            quality_menu::draw(menu, r, t, s, &stats, &mut self.hits, language);
        }
    }
}
