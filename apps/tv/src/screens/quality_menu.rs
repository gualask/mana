//! The quality menu over the playing video, as the core keeps it
//! (`session::quality`): a translucent panel on the right of the screen,
//! chosen with the remote.

use mana_core::language::Language;
use mana_core::session::Stats;
use mana_core::session::quality::Menu;
use mana_core::text;

use super::gfx::Renderer;
use super::hits::{Hits, Target};
use super::text::Text;
use super::{BACKGROUND as PANEL, FOCUS, MUTED, TEXT};

/// Draws `menu` with the options the viewing of `stats` offers, marking the
/// one in use; `s` scales the 1080p layout to the surface. Records the
/// options in `hits`.
pub fn draw(menu: &Menu, r: &mut Renderer, t: &mut Text, s: f32, stats: &Stats, hits: &mut Hits, language: Language) {
    let (options, focus) = menu.options(stats);
    let (x, y, w, row) = (1440.0 * s, 120.0 * s, 420.0 * s, 64.0 * s);
    r.rect(x, y, w, (options.len() as f32 * 64.0 + 120.0) * s, PANEL.with_alpha(0.85));
    t.draw(r, x + 30.0 * s, y + 24.0 * s, 32.0 * s, MUTED, &text!(language, "quality-title"));
    for (i, &option) in options.iter().enumerate() {
        let top = y + 90.0 * s + i as f32 * row;
        // The row's box: the focus colours it, the pointer finds it.
        let (bx, bw, bh) = (x + 16.0 * s, w - 32.0 * s, row - 6.0 * s);
        hits.add(bx, top, bw, bh, Target::Quality(i));
        if i == focus {
            r.rect(bx, top, bw, bh, FOCUS);
        }
        let width = t.draw(r, x + 36.0 * s, top + 12.0 * s, 32.0 * s, TEXT, &option.label());
        let in_use_color = if i == focus { TEXT } else { MUTED };
        if option == stats.quality {
            t.draw(r, x + 56.0 * s + width, top + 16.0 * s, 26.0 * s, in_use_color, &text!(language, "quality-in-use"));
        }
    }
}
