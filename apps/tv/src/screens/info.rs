//! The information panel over the video, as the core says it and decides
//! when it shows (`session::info`): a band across the bottom.

use mana_core::language::Language;
use mana_core::session::Stats;
use mana_core::session::info::{Field, Info, Panel};

use super::gfx::{Color, Renderer};
use super::text::Text;
use super::{BACKGROUND, ERROR, MUTED, TEXT};

/// The band's edges, in design pixels.
const LEFT: f32 = 72.0;
const RIGHT: f32 = 1848.0;
/// Space between the fields of a line, and after a label.
const GAP: f32 = 40.0;
const LABEL_GAP: f32 = 10.0;
const LABEL_PX: f32 = 19.0;
const VALUE_PX: f32 = 24.0;

/// A band across the bottom, while `panel` shows over the viewing of
/// `stats`: the channel and, right, its state and the time watched; below,
/// the formats and, right, the quality, each as a small grey label before
/// its value.
pub fn draw(panel: &Panel, r: &mut Renderer, t: &mut Text, s: f32, stats: &Stats, language: Language) {
    if !panel.shown(stats) {
        return;
    }
    let info = Info::of(stats, panel.watched(), language);
    let top = 928.0 * s;
    r.rect(40.0 * s, top, 1840.0 * s, 112.0 * s, BACKGROUND.with_alpha(0.8));
    draw_top_line(r, t, s, top, &info);
    draw_bottom_line(r, t, s, top + 68.0 * s, &info);
}

/// The channel and, right, its state and the time watched, on the band's
/// top `top`; the channel's name cut before its state.
fn draw_top_line(r: &mut Renderer, t: &mut Text, s: f32, top: f32, info: &Info) {
    let watched_left = draw_right(r, t, RIGHT * s, top + 22.0 * s, 26.0 * s, TEXT, &info.watched);
    let state_left = draw_right(r, t, watched_left - GAP * s, top + 22.0 * s, 26.0 * s, if info.failed { ERROR } else { MUTED }, &info.state);
    let name = t.fit(r, 38.0 * s, &info.name, state_left - GAP * s - LEFT * s);
    t.draw(r, LEFT * s, top + 14.0 * s, 38.0 * s, TEXT, &name);
}

/// The formats and, right, the quality, on the line at `y`.
fn draw_bottom_line(r: &mut Renderer, t: &mut Text, s: f32, y: f32, info: &Info) {
    let mut x = LEFT * s;
    for field in &info.formats {
        x = draw_field(r, t, field, x, y, s) + GAP * s;
    }
    if let Some(field) = &info.quality {
        let width = pieces(r, t, field, s).1;
        draw_field(r, t, field, RIGHT * s - width, y, s);
    }
}

/// Draws `field` from `x`, on the line starting at `y`; returns where it
/// ends.
fn draw_field(r: &mut Renderer, t: &mut Text, field: &Field, x: f32, y: f32, s: f32) -> f32 {
    let (pieces, width) = pieces(r, t, field, s);
    for (offset, text, px, color) in pieces {
        // A smaller label's top lower, so that it sits on the value's
        // baseline.
        let lower = t.ascent(VALUE_PX * s) - t.ascent(px * s);
        t.draw(r, x + offset, y + lower, px * s, color, text);
    }
    x + width
}

/// The label, the value and the aside of `field`, each with its offset
/// from the field's start, its size and its colour; and the field's width.
fn pieces<'a>(r: &mut Renderer, t: &mut Text, field: &'a Field, s: f32) -> (Vec<(f32, &'a str, f32, Color)>, f32) {
    let mut pieces = vec![(&*field.label, LABEL_PX, MUTED), (field.value.as_str(), VALUE_PX, TEXT)];
    pieces.extend(field.aside.as_deref().map(|aside| (aside, VALUE_PX, MUTED)));
    let (mut placed, mut end) = (Vec::new(), 0.0);
    for (i, (text, px, color)) in pieces.into_iter().enumerate() {
        let offset = if i == 0 { 0.0 } else { end + LABEL_GAP * s };
        end = offset + t.width(r, px * s, text);
        placed.push((offset, text, px, color));
    }
    (placed, end)
}

/// `text` ending at `right`; returns where it starts.
fn draw_right(r: &mut Renderer, t: &mut Text, right: f32, y: f32, px: f32, color: Color, text: &str) -> f32 {
    let start = right - t.width(r, px, text);
    t.draw(r, start, y, px, color, text);
    start
}
