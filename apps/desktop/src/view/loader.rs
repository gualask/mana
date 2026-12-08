//! The loader at the centre of the window while a viewing waits for its
//! first frame, as the core shapes it (`look::loader`) and as on the TV.

use mana_core::look::loader::{self, DOT, RADIUS};
use rune::tok;
use rune::{El, el};

use crate::app::App;

/// The core's sizes are for a 1080-line screen, the window's for a
/// 720-line one, as the rest of the view.
const SCALE: f32 = 720.0 / 1080.0;

/// The dots on their circle, each at its opacity.
pub(super) fn loader(app: &App) -> El {
    let (color, side, centre) = (tok::theme(true).text, DOT * SCALE, (RADIUS + DOT) * SCALE);
    let mut circle = el().w(2.0 * centre).h(2.0 * centre);
    for (x, y, alpha) in loader::dots(app.info.watched()) {
        let dot = el().absolute(centre + x * SCALE - side / 2.0, centre + y * SCALE - side / 2.0).w(side).h(side);
        circle = circle.child(dot.fill(color.alpha(alpha)));
    }
    el().key("loader").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().child(circle)
}
