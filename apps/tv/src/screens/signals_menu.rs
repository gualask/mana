//! The signals menu, as the core keeps it (`session::signals`): a
//! translucent panel on the left of the screen with the candidates of a
//! channel or event whose source gives several, which the viewer chooses
//! among with the remote.

use mana_core::language::Language;
use mana_core::session::Program;
use mana_core::session::signals::{Change, Menu};

use super::App;
use super::gfx::Renderer;
use super::hits::{Hits, Target};
use super::panel::Panel;
use super::text::Text;
use super::{MUTED, TEXT};

/// Rows shown at once; the list scrolls past them.
const ROWS: usize = 12;

/// Draws the menu: the signals by their label, the one in use and those
/// that failed marked, the reason of the focused one that failed below;
/// `s` scales the 1080p layout. Records the rows in `hits`.
pub fn draw(menu: &Menu, r: &mut Renderer, t: &mut Text, s: f32, hits: &mut Hits, language: Language) {
    let panel = Panel::left(r, t, s, language);
    let shown = menu.shown(language);
    let window = shown.window(ROWS);
    let count = window.len().max(1);
    panel.draw_back(r, panel.row_top(count) + 110.0 * s);
    panel.draw_title(r, t, &shown.title, panel.text_right());
    if let Some(note) = &shown.not_started {
        t.draw(r, panel.text_left(), panel.y + 62.0 * s, 22.0 * s, MUTED, note);
    }
    if let Some(note) = &shown.note {
        t.draw(r, panel.x + 36.0 * s, panel.y + 102.0 * s, 28.0 * s, TEXT, note);
        return;
    }
    for i in window.clone() {
        let (signal, focused) = (&shown.rows[i], i == shown.focus);
        panel.draw_row_box(r, hits, i - window.start, Target::Signal(i), focused);
        panel.draw_row_text(r, t, i - window.start, &signal.label, signal.mark.as_deref(), focused);
    }
    if let Some(reason) = &shown.reason {
        let reason = t.fit(r, 24.0 * s, reason, panel.text_right() - panel.x - 36.0 * s);
        t.draw(r, panel.x + 36.0 * s, panel.row_top(count) + 20.0 * s, 24.0 * s, MUTED, &reason);
    }
}

impl App {
    /// Plays the focused signal of the menu, which stays for Left.
    pub(super) fn play_signal(&mut self) {
        let Some(chosen) = self.signals.as_mut().and_then(Menu::choose_focused) else {
            self.signals_open = false;
            return;
        };
        self.start_signal(chosen);
    }

    /// Plays the signal `chosen` of the menu, which stays.
    fn start_signal(&mut self, chosen: mana_core::source::Selection) {
        let Some(menu) = self.signals.take() else { return };
        self.start(menu.name.clone(), Program::Source(chosen));
        self.signals = Some(menu);
        self.signals_open = false;
    }

    /// Follows the source and the viewing: an only signal plays at once,
    /// and the menu opens again when the signal in use failed.
    pub(super) fn refresh_signals(&mut self) {
        let stats = self.session.stats();
        let Some(menu) = &mut self.signals else { return };
        match menu.follow(stats.as_ref()) {
            Change::Play(chosen) => self.start_signal(chosen),
            Change::Failed => self.signals_open = true,
            Change::Shown | Change::Nothing => {}
        }
    }
}
