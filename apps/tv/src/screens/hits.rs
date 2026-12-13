//! The screens' side of the Magic Remote's pointer: where the rows were
//! drawn, recorded as they are drawn so that the pointer finds the row
//! under it (as Stremio Origin's hit areas: the drawing is the only
//! layout), and what pointing at or clicking a row does.

use super::setup::Row;
use super::{App, Outcome};
use crate::platform::keys::Action;

/// What a row on screen stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// A row of the home screen: a channel, then the clips.
    Home(usize),
    /// The home screen's «Search».
    Search,
    /// The home screen's «Settings».
    Settings,
    /// The settings screen's «Update list».
    Refresh,
    /// The settings screen's «Language».
    Language,
    Channel(usize),
    Quality(usize),
    Signal(usize),
    /// A key of the search's keyboard.
    Key(usize),
    /// A result of the search.
    Found(usize),
}

/// The rows of the last frame drawn, in drawable pixels.
#[derive(Default)]
pub struct Hits(Vec<(Area, Target)>);

#[derive(Clone, Copy)]
struct Area {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Hits {
    /// Forgets the rows: the screen changed, or is about to be drawn again.
    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn add(&mut self, x: f32, y: f32, w: f32, h: f32, target: Target) {
        self.0.push((Area { x, y, w, h }, target));
    }

    /// The last row drawn at the pointer. The signals menu owns the
    /// entire screen, including gaps and the time before its rows arrive.
    /// Check the current menu state since it can change between frames.
    fn at(&self, x: f32, y: f32, signals_open: bool) -> Option<Target> {
        self.0
            .iter()
            .rev()
            .find(|(a, _)| x >= a.x && x < a.x + a.w && y >= a.y && y < a.y + a.h)
            .map(|&(_, target)| target)
            .filter(|target| matches!(target, Target::Signal(_)) == signals_open)
    }
}

impl App {
    /// Whether the pointer has nothing to point at: over the video, with no
    /// list or menu open, where a click is OK.
    fn over_video(&self) -> bool {
        self.session.is_playing() && !self.channels_open && self.quality_menu.is_none() && !self.signals_open
    }

    /// The pointer at `(x, y)`, in drawable pixels: the row under it takes
    /// the focus, as it would with the arrow keys.
    pub fn point(&mut self, x: f32, y: f32) {
        let Some(target) = self.hits.at(x, y, self.signals_open) else { return };
        self.focus_target(target);
    }

    fn focus_target(&mut self, target: Target) {
        match target {
            Target::Home(i) => {
                self.focus = i;
                (self.settings_focused, self.search_focused) = (false, false);
            }
            Target::Search => (self.settings_focused, self.search_focused) = (false, true),
            Target::Settings => (self.settings_focused, self.search_focused) = (true, false),
            Target::Refresh => self.point_setup(Row::Refresh),
            Target::Language => self.point_setup(Row::Language),
            Target::Channel(i) => self.channels.point(i),
            Target::Quality(i) => if let Some(menu) = &mut self.quality_menu { menu.set_focus(i) },
            Target::Signal(i) => if let Some(menu) = &mut self.signals { menu.set_focus(i) },
            Target::Key(i) => if let Some(search) = &mut self.search { search.point_key(i) },
            Target::Found(i) => if let Some(search) = &mut self.search { search.point_result(i) },
        }
    }

    /// A click at `(x, y)`: OK on the row under the pointer, or over the
    /// video; nothing elsewhere.
    pub fn click(&mut self, x: f32, y: f32) -> Outcome {
        if self.over_video() {
            return self.handle(Action::Select);
        }
        let Some(target) = self.hits.at(x, y, self.signals_open) else {
            return Outcome::Continue;
        };
        self.focus_target(target);
        self.handle(Action::Select)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_row_under_a_point_and_nothing_between_rows() {
        let mut hits = Hits::default();
        hits.add(100.0, 200.0, 300.0, 60.0, Target::Channel(4));
        hits.add(100.0, 264.0, 300.0, 60.0, Target::Channel(5));
        assert_eq!(hits.at(150.0, 230.0, false), Some(Target::Channel(4)));
        assert_eq!(hits.at(399.0, 264.0, false), Some(Target::Channel(5)));
        assert_eq!(hits.at(150.0, 262.0, false), None);
        assert_eq!(hits.at(400.0, 230.0, false), None);
        hits.clear();
        assert_eq!(hits.at(150.0, 230.0, false), None);
    }

    #[test]
    fn only_signal_rows_can_be_pointed_at_or_clicked_while_the_menu_is_open() {
        for behind in [Target::Home(2), Target::Channel(3), Target::Found(1), Target::Key(4), Target::Quality(0)] {
            let mut hits = Hits::default();
            hits.add(0.0, 0.0, 500.0, 300.0, behind);
            assert_eq!(hits.at(20.0, 110.0, false), Some(behind));
            assert_eq!(hits.at(20.0, 110.0, true), None, "still loading");

            hits.add(10.0, 100.0, 300.0, 60.0, Target::Signal(0));
            hits.add(10.0, 164.0, 300.0, 60.0, Target::Signal(1));
            assert_eq!(hits.at(20.0, 110.0, true), Some(Target::Signal(0)));
            assert_eq!(hits.at(20.0, 170.0, true), Some(Target::Signal(1)));
            assert_eq!(hits.at(20.0, 162.0, true), None, "between rows");
            assert_eq!(hits.at(20.0, 30.0, true), None, "title");
            assert_eq!(hits.at(450.0, 110.0, true), None, "outside the menu");
            assert_eq!(hits.at(20.0, 110.0, false), None, "closed before redraw");
        }
    }
}
