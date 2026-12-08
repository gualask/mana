//! The quality menu over the video, as the core keeps it
//! (`session::quality`) and as on the TV: a panel at the top right with
//! «Auto» and the heights offered, the one in use marked.

use mana_core::session::Stats;
use mana_core::session::quality::Menu;
use mana_core::text;
use rune::tok;
use rune::{Color, El, col, el, row, text};

use super::{DETAIL, NAME, ROW_HEIGHT, focus_fill};
use crate::app::App;

const WIDTH: f32 = 280.0;
/// The panel's margin from the window's edges.
const MARGIN: f32 = 24.0;

/// The menu's title, then a row for each option.
pub(super) fn quality(app: &App, menu: &Menu, stats: &Stats) -> El {
    let (options, focus) = menu.options(stats);
    let t = tok::theme(true);
    let title = text(text!(app.language, "quality-title")).font(NAME).color(t.text_secondary);
    let mut panel = col().key("quality").w(WIDTH).px(12.0).pt(16.0).pb(12.0).gap(4.0).radius(12.0).fill(Color::BLACK.alpha(0.7));
    // A click on the panel, not on an option, leaves it open.
    panel = panel.on_background_press(|_: &mut App| {});
    panel = panel.child(el().px(16.0).pb(6.0).child(title));
    for (i, option) in options.into_iter().enumerate() {
        let focused = i == focus;
        let mut line = row().h(ROW_HEIGHT * 0.8).w_full().px(16.0).gap(12.0).items_center().radius(10.0);
        line = line.fill(if focused { focus_fill() } else { Color::TRANSPARENT });
        line = line.child(text(option.label()).font(NAME).color(t.text));
        if option == stats.quality {
            let in_use = if focused { t.text } else { t.text_secondary };
            line = line.child(text(text!(app.language, "quality-in-use")).font(DETAIL).color(in_use));
        }
        let line = line.on_pointer_move(move |app: &mut App, _| app.point_quality(i));
        panel = panel.child(line.on_background_press(move |app: &mut App| app.press_quality(i)));
    }
    row().pin(None, Some(MARGIN), Some(MARGIN), None).child(panel)
}
