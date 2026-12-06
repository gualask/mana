//! The information panel over the video, as the core says it and decides
//! when it shows (`session::info`), as on the TV: a band across the bottom
//! of what the list leaves of the window.

use mana_core::look;
use mana_core::session::info::{Field, Info};
use rune::tok::{self, TextStyle};
use rune::{Color, El, col, el, row, text};

use super::{HEADING, NAME, beside_list, rgb};
use crate::app::App;

/// The height the band takes at the bottom, its margin included: what
/// shows above it starts there.
pub(super) const ROOM: f32 = 116.0;
/// The band's margin from the window's edges.
const MARGIN: f32 = 20.0;
/// A field's label, small before its value.
const LABEL: TextStyle = TextStyle::new(12.0, 600.0);
/// The most the state takes, as an error can be long: the channel keeps
/// the rest.
const STATE_WIDTH: f32 = 420.0;

/// The channel and, right, its state and the time watched; below, the
/// formats and, right, the quality, each as a small grey label before its
/// value.
pub(super) fn info(app: &App, info: &Info) -> El {
    let band = col().key("info").w_full().px(24.0).py(14.0).gap(10.0).radius(12.0).fill(Color::BLACK.alpha(0.7));
    let band = band.child(top_line(info)).child(bottom_line(info));
    row().pin(Some(beside_list(app) + MARGIN), None, Some(MARGIN), Some(MARGIN)).child(band)
}

/// The channel and, right, its state, red when it ended in an error, and
/// the time watched. The channel takes what the others leave, cut to it.
fn top_line(info: &Info) -> El {
    let t = tok::theme(true);
    let state = if info.failed { rgb(look::RED) } else { t.text_secondary };
    row()
        .w_full()
        .gap(24.0)
        .items_center()
        .child(text(info.name.clone()).font(HEADING).color(t.text).truncate().grow(1.0))
        .child(text(info.state.clone()).font(NAME).color(state).truncate().max_w(STATE_WIDTH))
        .child(text(info.watched.clone()).font(NAME).color(t.text))
}

/// The formats and, right, the quality.
fn bottom_line(info: &Info) -> El {
    let mut line = row().w_full().gap(32.0).items_center();
    for format in &info.formats {
        line = line.child(field(format));
    }
    line = line.child(el().grow(1.0));
    match &info.quality {
        Some(quality) => line.child(field(quality)),
        None => line,
    }
}

/// The field's label, its value and, in grey, what goes with it.
fn field(field: &Field) -> El {
    let t = tok::theme(true);
    let mut line = row().gap(10.0).items_center().child(text(field.label.to_string()).font(LABEL).color(t.text_secondary));
    line = line.child(text(field.value.clone()).font(NAME).color(t.text));
    match &field.aside {
        Some(aside) => line.child(text(aside.clone()).font(NAME).color(t.text_secondary)),
        None => line,
    }
}
