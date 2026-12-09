//! The panels over the video: on the left the channel list, and the
//! signals' menu in its place; on the right the quality menu. Where each
//! is, how wide, its title and its rows, in 1080p pixels scaled by `s`.

use mana_core::language::Language;
use mana_core::text;

use super::footer;
use super::gfx::Renderer;
use super::hits::{Hits, Target};
use super::text::Text;
use super::{BACKGROUND, FOCUS, MUTED, TEXT};

const TOP: f32 = 120.0;
const LEFT_X: f32 = 60.0;
/// The panel on the left at its narrowest, for the rows' names.
const LEFT_MIN_WIDTH: f32 = 720.0;
const RIGHT_X: f32 = 1440.0;
const RIGHT_WIDTH: f32 = 420.0;
/// Between a panel's edges and its texts.
const PADDING: f32 = 30.0;
/// From a panel's top to its first row.
const HEADER: f32 = 90.0;
const ROW_HEIGHT: f32 = 64.0;

pub(super) struct Panel {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    s: f32,
}

impl Panel {
    /// The panel on the left, as wide as the channel list's line of keys,
    /// which stays on one line in it, and at least `LEFT_MIN_WIDTH`.
    pub fn left(r: &mut Renderer, t: &mut Text, s: f32, language: Language) -> Self {
        let keys = footer::width(r, t, s, &text!(language, "channels-footer"));
        Self { x: LEFT_X * s, y: TOP * s, w: (LEFT_MIN_WIDTH * s).max(keys + 2.0 * PADDING * s), s }
    }

    /// The panel on the right.
    pub fn right(s: f32) -> Self {
        Self { x: RIGHT_X * s, y: TOP * s, w: RIGHT_WIDTH * s, s }
    }

    /// Its background, translucent, down to `bottom`.
    pub fn draw_back(&self, r: &mut Renderer, bottom: f32) {
        r.rect(self.x, self.y, self.w, bottom - self.y, BACKGROUND.with_alpha(0.85));
    }

    /// Its title, cut before `right`.
    pub fn draw_title(&self, r: &mut Renderer, t: &mut Text, title: &str, right: f32) {
        let px = 32.0 * self.s;
        let title = t.fit(r, px, title, right - self.text_left());
        t.draw(r, self.text_left(), self.y + 24.0 * self.s, px, MUTED, &title);
    }

    /// Where the `n`th row shown starts, counted from zero.
    pub fn row_top(&self, n: usize) -> f32 {
        self.y + (HEADER + n as f32 * ROW_HEIGHT) * self.s
    }

    /// The box of the `n`th row shown, recorded in `hits` as `target`,
    /// filled while `focused`; returns it.
    pub fn draw_row_box(&self, r: &mut Renderer, hits: &mut Hits, n: usize, target: Target, focused: bool) -> (f32, f32, f32, f32) {
        let s = self.s;
        let (x, y, w, h) = (self.x + 16.0 * s, self.row_top(n), self.w - 32.0 * s, (ROW_HEIGHT - 6.0) * s);
        hits.add(x, y, w, h, target);
        if focused {
            r.rect(x, y, w, h, FOCUS);
        }
        (x, y, w, h)
    }

    /// The `n`th row's `label`, then its `mark`, if any, in the text's
    /// colour while `focused`; the label cut to leave room for the mark.
    pub fn draw_row_text(&self, r: &mut Renderer, t: &mut Text, n: usize, label: &str, mark: Option<&str>, focused: bool) {
        let s = self.s;
        let (x, top) = (self.x + 36.0 * s, self.row_top(n));
        let mark_width = mark.map_or(0.0, |mark| t.width(r, 26.0 * s, mark) + 20.0 * s);
        let label = t.fit(r, 32.0 * s, label, self.text_right() - mark_width - x);
        let width = t.draw(r, x, top + 12.0 * s, 32.0 * s, TEXT, &label);
        if let Some(mark) = mark {
            t.draw(r, x + width + 20.0 * s, top + 16.0 * s, 26.0 * s, if focused { TEXT } else { MUTED }, mark);
        }
    }

    /// Where its texts start, at the left.
    pub fn text_left(&self) -> f32 {
        self.x + PADDING * self.s
    }

    /// Where its texts end, at the right.
    pub fn text_right(&self) -> f32 {
        self.x + self.w - PADDING * self.s
    }
}
