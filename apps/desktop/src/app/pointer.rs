//! What the mouse does, as the Magic Remote's pointer does on the TV: the
//! row, button, row of the settings or option of a menu it moves over takes
//! the focus, as the arrows give it; a click chooses it, as Enter does; a
//! click on the video opens the list, as Enter does over it, and closes a
//! menu or the list open over it, as Esc does. The focus follows the
//! pointer only as it moves: Rune reports no move when the rows scroll
//! under a pointer at rest, so the arrows keep the focus they give, as on
//! the TV after an arrow key. The settings' rows leave the focus to their
//! field while it has it, so that what is typed goes on going there. Over
//! a full-screen video the pointer hides once it rests, as video players
//! hide it, and shows again as it moves.

use std::time::{Duration, Instant};

use rune::{Key, Tx};

use super::setup::Row;
use super::{App, Focus};

/// How long the pointer rests over a full-screen video before it hides.
const POINTER_HIDES: Duration = Duration::from_secs(5);

impl App {
    /// The pointer moved over row `i` of the level shown: it takes the
    /// focus, unless the signals' menu is open over it.
    pub fn point_row(&mut self, i: usize) {
        if !self.signals_open {
            self.focus = Focus::Rows;
            self.levels.top_mut().focus = i;
        }
    }

    /// The pointer moved over «Search» or «Settings».
    pub fn point_button(&mut self, button: Focus) {
        if !self.signals_open {
            self.focus = button;
        }
    }

    /// The pointer moved over a row of the settings: it takes the focus,
    /// unless the field has it.
    pub fn point_setup(&mut self, row: Row) {
        if !self.setup.address.focused {
            self.setup.point(row);
        }
    }

    /// The pointer moved over option `i` of the quality menu.
    pub fn point_quality(&mut self, i: usize) {
        if let Some(menu) = &mut self.quality_menu {
            menu.set_focus(i);
        }
    }

    /// The pointer moved over signal `i` of the signals' menu.
    pub fn point_signal(&mut self, i: usize) {
        if let Some(menu) = &mut self.signals {
            menu.set_focus(i);
        }
    }

    /// A click on row `i` of the level shown: it takes the focus and is
    /// chosen, as Enter chooses it.
    pub fn press_row(&mut self, i: usize) {
        if !self.close_signals() {
            self.point_row(i);
            self.choose();
        }
    }

    /// A click on «Search» or «Settings» on the home screen.
    pub fn press_button(&mut self, button: Focus) {
        if !self.close_signals() {
            self.point_button(button);
            self.on_home(&Key::Enter);
        }
    }

    /// A click on a row of the settings: unlike the pointer passing over
    /// it, it takes the focus from the field.
    pub fn press_setup(&mut self, row: Row) {
        self.setup.point(row);
        self.on_setup(&Key::Enter);
    }

    /// A click on option `i` of the quality menu.
    pub fn press_quality(&mut self, i: usize) {
        self.point_quality(i);
        self.on_quality(&Key::Enter);
    }

    /// A click on signal `i` of the signals' menu.
    pub fn press_signal(&mut self, i: usize) {
        self.point_signal(i);
        self.on_signals(&Key::Enter);
    }

    /// The pointer moved over the video: it shows again if it was hidden.
    /// While it shows, its moves change nothing the view draws, so they
    /// draw nothing.
    pub fn pointer_moved(&mut self, tx: &mut Tx) {
        let hidden = self.pointer_hidden();
        self.pointer_moved = Instant::now();
        if !hidden {
            tx.live_only();
        }
    }

    /// Whether the pointer hides: over a full-screen video, at rest for a
    /// while. The view sees it go at its next drawing: a video playing
    /// draws it at every look at the threads.
    pub fn pointer_hidden(&self) -> bool {
        self.full_screen.get() && self.pointer_moved.elapsed() >= POINTER_HIDES
    }

    /// A click on the video, outside what shows over it: closes the menu
    /// open, else hides the list, else opens it.
    pub fn press_video(&mut self) {
        if self.quality_menu.take().is_some() || self.close_signals() {
            return;
        }
        if self.list_open {
            self.list_open = false;
        } else {
            self.open_list();
        }
    }

    /// A click outside the signals' menu open over what shows closes it,
    /// as Esc does, and does nothing else; whether it did.
    fn close_signals(&mut self) -> bool {
        std::mem::take(&mut self.signals_open)
    }
}
