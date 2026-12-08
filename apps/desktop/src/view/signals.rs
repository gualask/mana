//! The signals' menu, as the core keeps it (`session::signals`) and as on
//! the TV: a panel at the top left with the signals of a channel or event
//! by their label, the one in use and those that failed marked, the
//! reason of the focused one that failed below.

use mana_core::language::Language;
use mana_core::session::signals::{Menu, Signal};
use rune::tok;
use rune::{Color, El, col, el, row, text};

use super::{DETAIL, NAME, ROW_HEIGHT, focus_fill};
use crate::app::App;

const WIDTH: f32 = 440.0;
/// The panel's margin from the window's edges.
const MARGIN: f32 = 24.0;
/// Rows shown at once; they scroll past them.
const ROWS: usize = 8;

/// The menu's title, the event's start if it is to come, then the signals
/// or what stands in their place.
pub(super) fn signals(menu: &Menu, language: Language) -> El {
    let shown = menu.shown(language);
    let t = tok::theme(true);
    let mut panel = col().key("signals").w(WIDTH).px(12.0).pt(16.0).pb(12.0).gap(4.0).radius(12.0).fill(Color::BLACK.alpha(0.7));
    // A click on the panel, not on a signal, leaves it open.
    panel = panel.on_background_press(|_: &mut App| {});
    let mut heading = col().px(16.0).pb(6.0).gap(4.0).child(text(shown.title.clone()).font(NAME).color(t.text_secondary).truncate());
    if let Some(start) = &shown.not_started {
        heading = heading.child(text(start.clone()).font(DETAIL).color(t.text_secondary).wrap());
    }
    panel = panel.child(heading);
    if let Some(note) = &shown.note {
        return place(panel.child(el().px(16.0).py(8.0).child(text(note.clone()).font(NAME).color(t.text).wrap())));
    }
    for i in shown.window(ROWS) {
        panel = panel.child(signal_row(i, &shown.rows[i], i == shown.focus));
    }
    if let Some(reason) = &shown.reason {
        panel = panel.child(el().px(16.0).pt(6.0).child(text(reason.clone()).font(DETAIL).color(t.text_secondary).wrap()));
    }
    place(panel)
}

/// Signal `i` by its label, with its mark, filled while `focused`; the
/// pointer focuses it and a click plays it.
fn signal_row(i: usize, signal: &Signal, focused: bool) -> El {
    let t = tok::theme(true);
    let mut line = row().h(ROW_HEIGHT * 0.8).w_full().px(16.0).gap(12.0).items_center().radius(10.0);
    line = line.fill(if focused { focus_fill() } else { Color::TRANSPARENT });
    line = line.child(text(signal.label.clone()).font(NAME).color(t.text).truncate());
    if let Some(mark) = &signal.mark {
        let colour = if focused { t.text } else { t.text_secondary };
        line = line.child(text(mark.clone()).font(DETAIL).color(colour));
    }
    let line = line.on_pointer_move(move |app: &mut App, _| app.point_signal(i));
    line.on_background_press(move |app: &mut App| app.press_signal(i))
}

/// The panel at the top left of the window.
fn place(panel: El) -> El {
    row().pin(Some(MARGIN), Some(MARGIN), None, None).child(panel)
}
