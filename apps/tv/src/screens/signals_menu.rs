//! The signals menu, as the core keeps it (`session::signals`): a
//! translucent panel on the left of the screen with the candidates of a
//! channel or event whose source gives several, which the viewer chooses
//! among with the remote.

use mana_core::language::Language;
use mana_core::session::Program;
use mana_core::session::signals::{Change, Menu};

use super::App;
use super::channel_list;
use super::gfx::Renderer;
use super::hits::{Hits, Target};
use super::text::Text;
use super::{BACKGROUND as PANEL, FOCUS, MUTED, TEXT};

/// Rows shown at once; the list scrolls past them.
const ROWS: usize = 12;

/// Draws the menu: the signals by their label, the one in use and those
/// that failed marked, the reason of the focused one that failed below;
/// `s` scales the 1080p layout. Records the rows in `hits`.
pub fn draw(menu: &Menu, r: &mut Renderer, t: &mut Text, s: f32, hits: &mut Hits, language: Language) {
    let (x, y, w, row) = (60.0 * s, 120.0 * s, channel_list::PANEL_WIDTH * s, 64.0 * s);
    let shown = menu.shown(language);
    let window = shown.window(ROWS);
    let count = window.len().max(1);
    r.rect(x, y, w, (count as f32 * 64.0 + 200.0) * s, PANEL.with_alpha(0.85));
    t.draw(r, x + 30.0 * s, y + 24.0 * s, 32.0 * s, MUTED, &shown.title);
    if let Some(note) = &shown.not_started {
        t.draw(r, x + 30.0 * s, y + 62.0 * s, 22.0 * s, MUTED, note);
    }
    if let Some(note) = &shown.note {
        t.draw(r, x + 36.0 * s, y + 102.0 * s, 28.0 * s, TEXT, note);
        return;
    }
    for i in window.clone() {
        let signal = &shown.rows[i];
        let top = y + 90.0 * s + (i - window.start) as f32 * row;
        let (bx, bw, bh) = (x + 16.0 * s, w - 32.0 * s, row - 6.0 * s);
        hits.add(bx, top, bw, bh, Target::Signal(i));
        if i == shown.focus {
            r.rect(bx, top, bw, bh, FOCUS);
        }
        let colour = if i == shown.focus { TEXT } else { MUTED };
        let width = t.draw(r, x + 36.0 * s, top + 12.0 * s, 32.0 * s, TEXT, &signal.label);
        if let Some(mark) = &signal.mark {
            t.draw(r, x + 56.0 * s + width, top + 16.0 * s, 26.0 * s, colour, mark);
        }
    }
    if let Some(reason) = &shown.reason {
        let top = y + 110.0 * s + count as f32 * row;
        t.draw(r, x + 36.0 * s, top, 24.0 * s, MUTED, reason);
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
