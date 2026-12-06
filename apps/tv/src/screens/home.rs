//! The screen the app opens on: the channels of the list, then the local
//! test clips and `.stream` files; its keys, its drawing, and the clips it
//! offers.

use std::path::{Path, PathBuf};

use mana_core::language::{Language, Localized};
use mana_core::session::{Program, STREAM_EXTENSION};
use mana_core::text;

use mana_core::catalog::logos::room_for_logos;
use mana_core::catalog::update;

use super::channel_list::{self, LOGO_SIZE, draw_logo};
use super::gfx::Renderer;
use super::hits::Target;
use super::list_updates::ListState;
use super::text::Text;
use super::{App, BACKGROUND, ERROR, FOCUS, MUTED, Outcome, ROW, TEXT};
use crate::platform::DATA_DIR;
use mana_core::clock;
use crate::platform::keys::Action;

/// Test clips are copied here over SSH (see dev/tv/clips.py).
pub const CLIPS_DIR: &str = "/tmp/mana-clips";
/// Rows shown at once: they end above the message and the help line.
const VISIBLE_ROWS: usize = 6;
/// Local MPEG-TS clips and `.stream` files describing a live HLS stream.
const PLAYABLE_EXTENSIONS: &[&str] = &["ts", STREAM_EXTENSION];

/// The name a clip is shown and played as: its file name without the
/// extension.
pub fn clip_name(path: &Path) -> String {
    path.file_stem().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// The playable files of the tests (CLIPS_DIR) and those saved on the TV
/// (DATA_DIR), sorted by name.
pub fn clips() -> Vec<PathBuf> {
    let mut clips: Vec<PathBuf> = [Path::new(CLIPS_DIR), Path::new(DATA_DIR)].into_iter().flat_map(playable).collect();
    clips.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    clips
}

/// The playable files in `dir`.
fn playable(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|ext| PLAYABLE_EXTENSIONS.iter().any(|e| ext == *e)))
                .collect()
        })
        .unwrap_or_default()
}

impl App {
    /// The rows: the channels, then the clips; a folder's events alone.
    fn rows(&self) -> usize {
        self.channels.len() + self.clips_shown().len()
    }

    pub(super) fn handle_home(&mut self, action: Action) -> Outcome {
        match action {
            // The rows stay where they are while a button has the focus:
            // right goes from the rows to «Search», then to «Settings».
            Action::Up | Action::Down if self.settings_focused || self.search_focused => {}
            Action::Up => self.focus = self.focus.saturating_sub(1),
            Action::Down => self.focus = (self.focus + 1).min(self.rows().saturating_sub(1)),
            Action::Right if self.settings_focused => {}
            Action::Right if self.search_focused => (self.search_focused, self.settings_focused) = (false, true),
            Action::Right => self.search_focused = true,
            Action::Left if self.settings_focused => (self.search_focused, self.settings_focused) = (true, false),
            Action::Left => self.search_focused = false,
            Action::Select if self.settings_focused => self.open_setup(),
            Action::Select if self.search_focused => self.open_search(),
            Action::Select => self.play_focused(),
            Action::Back if self.folder.is_some() => self.close_folder(),
            Action::Back => return Outcome::Exit,
        }
        Outcome::Continue
    }

    /// Plays the focused row: a channel, or a clip. Without rows, looks for
    /// clips again.
    pub(super) fn play_focused(&mut self) {
        let channels = self.channels.len();
        if self.focus < channels {
            self.play_channel(self.focus);
            return;
        }
        let Some(path) = self.clips_shown().get(self.focus - channels).cloned() else {
            self.clips = clips();
            return;
        };
        self.start(clip_name(&path), Program::Path(path));
    }

    /// What the home screen says about the list, while it has no channels,
    /// or about the folder open.
    fn list_status(&self, language: Language) -> Option<String> {
        if self.folder.is_some() {
            return self.folder_status(language);
        }
        match self.list_state() {
            ListState::List(update::ListState::Downloading) => Some(text!(language, "home-list-downloading")),
            ListState::List(update::ListState::Unavailable(reason)) => Some(text!(language, "home-list-unavailable", reason = reason.text(language))),
            ListState::List(update::ListState::NotSet) => Some(text!(language, "home-list-not-set")),
            ListState::Tests(_) | ListState::List(update::ListState::Channels(_) | update::ListState::Empty) => None,
        }
    }

    /// Scrolls the rows shown just enough to show the focus.
    fn scroll_to_focus(&mut self) {
        if self.focus < self.home_first {
            self.home_first = self.focus;
        } else if self.focus >= self.home_first + VISIBLE_ROWS {
            self.home_first = self.focus + 1 - VISIBLE_ROWS;
        }
        self.home_first = self.home_first.min(self.rows().saturating_sub(VISIBLE_ROWS));
    }

    pub(super) fn draw_home(&mut self, r: &mut Renderer, t: &mut Text, s: f32, surface: (i32, i32), language: Language) {
        r.begin(surface.0, surface.1, BACKGROUND);
        r.background();
        self.logos.upload(r);
        t.draw(r, 120.0 * s, 90.0 * s, 72.0 * s, TEXT, "Mana");
        let subtitle = self.folder_title().map_or_else(|| text!(language, "home-subtitle"), str::to_string);
        t.draw(r, 120.0 * s, 180.0 * s, 32.0 * s, MUTED, &subtitle);
        self.draw_buttons(r, t, s, language);

        if let Some(status) = self.list_status(language) {
            t.draw(r, 120.0 * s, 226.0 * s, 24.0 * s, MUTED, &status);
        } else if self.rows() > VISIBLE_ROWS {
            let (focus, rows) = (self.focus + 1, self.rows());
            t.draw(r, 120.0 * s, 226.0 * s, 24.0 * s, MUTED, &text!(language, "home-position", focus = focus, count = rows));
        }
        if self.rows() == 0 {
            let empty = text!(language, "home-empty", clips = CLIPS_DIR, data = DATA_DIR);
            t.draw(r, 120.0 * s, 280.0 * s, 32.0 * s, MUTED, &empty);
        }
        self.scroll_to_focus();
        self.draw_rows(r, t, s, language);
        if let Some(message) = &self.message {
            t.draw(r, 120.0 * s, 900.0 * s, 28.0 * s, ERROR, &message.text(language));
        }
        let footer = if self.folder.is_some() { text!(language, "home-folder-footer") } else { text!(language, "home-footer") };
        t.draw(r, 120.0 * s, 980.0 * s, 24.0 * s, MUTED, &footer);
    }

    /// «Search» and «Settings», at the top right.
    fn draw_buttons(&mut self, r: &mut Renderer, t: &mut Text, s: f32, language: Language) {
        let buttons = [
            (1100.0, self.search_focused, Target::Search, text!(language, "search")),
            (1460.0, self.settings_focused, Target::Settings, text!(language, "settings")),
        ];
        for (left, focused, target, label) in buttons {
            let (x, y, w, h) = (left * s, 96.0 * s, 340.0 * s, 72.0 * s);
            r.rect(x, y, w, h, if focused { FOCUS } else { ROW });
            self.hits.add(x, y, w, h, target);
            t.draw(r, x + 36.0 * s, y + 16.0 * s, 32.0 * s, TEXT, &label);
        }
    }

    /// The rows shown: a channel with its logo, dimmed when it cannot be
    /// played, or a clip. Asks for the logos of the channels shown.
    fn draw_rows(&mut self, r: &mut Renderer, t: &mut Text, s: f32, language: Language) {
        let channels = self.channels.channels();
        let with_logos = room_for_logos(channels);
        let (first, now) = (self.home_first, clock::now());
        let shown = first..(first + VISIBLE_ROWS).min(self.rows());
        for i in shown.clone() {
            let y = (260.0 + (i - first) as f32 * 96.0) * s;
            let (x, w, h) = (120.0 * s, 900.0 * s, 84.0 * s);
            r.rect(x, y, w, h, if i == self.focus && !self.settings_focused && !self.search_focused { FOCUS } else { ROW });
            self.hits.add(x, y, w, h, Target::Home(i));
            let Some(channel) = channels.get(i) else {
                t.draw(r, 156.0 * s, y + 20.0 * s, 36.0 * s, TEXT, &clip_name(&self.clips[i - channels.len()]));
                continue;
            };
            if with_logos {
                draw_logo(r, t, &mut self.logos, channel, 140.0 * s, y + (84.0 - LOGO_SIZE.1) / 2.0 * s, s, language);
            }
            let text_x = if with_logos { 260.0 * s } else { 156.0 * s };
            let colour = if channel.play.is_ok() { TEXT } else { MUTED };
            let title_x = match channel_list::starts(channel, now) {
                Some(time) => text_x + t.draw(r, text_x, y + 20.0 * s, 36.0 * s, channel_list::time_colour(channel, now), &time) + 20.0 * s,
                None => text_x,
            };
            t.draw(r, title_x, y + 20.0 * s, 36.0 * s, colour, &channel_list::label(channel, language));
        }
        let logos = shown.filter_map(|i| channels.get(i)?.logo.as_deref());
        self.logos.want(logos);
    }
}
