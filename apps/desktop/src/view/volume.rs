//! The volume's bar, as TVs show it, at the bottom of the window a moment
//! after the volume changes.

use mana_core::text;
use rune::tok;
use rune::{Color, El, Shape, canvas, el, oklch, row, text};

use super::{NAME, beside_list, info};
use crate::app::App;

/// The volume's bar: its length at 100, its thickness, its distance from
/// the bottom, and the room its number takes, so that the panel keeps its
/// width as the level changes.
const BAR_WIDTH: f32 = 260.0;
const BAR_HEIGHT: f32 = 6.0;
const BAR_BOTTOM: f32 = 56.0;
const LEVEL_WIDTH: f32 = 40.0;
const SPEAKER: f32 = 24.0;

/// The volume as TVs show it: a speaker, a bar as long as the level and
/// the level's number; while muted, the speaker crossed, the bar grey and
/// the word instead of the number.
pub(super) fn volume(app: &App) -> El {
    let t = tok::theme(true);
    let (level, muted) = (app.volume.level(), app.volume.muted());
    let color = if muted { t.text_secondary } else { t.text };
    let label = if muted { text!(app.language, "desktop-muted") } else { level.to_string() };
    let label = row().min_w(LEVEL_WIDTH).justify_end().child(text(label).font(NAME).color(color).single_line());
    let panel = row()
        .key("volume")
        .px(18.0)
        .py(12.0)
        .gap(14.0)
        .items_center()
        .radius(12.0)
        .fill(Color::BLACK.alpha(0.6))
        .child(canvas(speaker(muted, color)).w(SPEAKER).h(SPEAKER))
        .child(volume_bar(level, muted))
        .child(label);
    // Centred in what the list over the video leaves of the window, above
    // the information panel while it shows.
    let bottom = if app.info().is_some() { BAR_BOTTOM + info::ROOM } else { BAR_BOTTOM };
    row().pin(Some(beside_list(app)), None, Some(0.0), Some(bottom)).justify_center().child(panel)
}

/// A bar as long as the volume's `level`, grey while `muted`.
fn volume_bar(level: u32, muted: bool) -> El {
    let filled = if muted { oklch(0.45, 0.0, 0.0) } else { oklch(0.72, 0.15, 262.0) };
    el().w(BAR_WIDTH)
        .h(BAR_HEIGHT)
        .radius(BAR_HEIGHT / 2.0)
        .fill(Color::WHITE.alpha(0.2))
        .child(el().w(BAR_WIDTH * level.min(100) as f32 / 100.0).h_full().radius(BAR_HEIGHT / 2.0).fill(filled))
}

/// A speaker in a box of `SPEAKER` points: its body and cone, then two
/// waves, or a cross while muted.
fn speaker(muted: bool, color: Color) -> Shape {
    let shape = Shape::new().fill(vec![[3.0, 9.0], [8.0, 9.0], [13.0, 4.0], [13.0, 20.0], [8.0, 15.0], [3.0, 15.0]], color);
    if muted {
        return shape.stroke(vec![[16.5, 9.0], [22.5, 15.0]], 2.0, color).stroke(vec![[22.5, 9.0], [16.5, 15.0]], 2.0, color);
    }
    let wave = |radius: f32| -> Vec<[f32; 2]> {
        (-4..=4).map(|i| (i as f32 * 0.16).sin_cos()).map(|(sin, cos)| [10.0 + radius * cos, 12.0 + radius * sin]).collect()
    };
    shape.stroke(wave(6.5), 2.0, color).stroke(wave(10.5), 2.0, color)
}
