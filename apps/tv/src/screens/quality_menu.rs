//! The quality menu over the playing video, as the core keeps it
//! (`session::quality`): a translucent panel on the right of the screen,
//! chosen with the remote.

use mana_core::language::Language;
use mana_core::session::Stats;
use mana_core::session::quality::Menu;
use mana_core::text;

use super::gfx::Renderer;
use super::hits::{Hits, Target};
use super::panel::Panel;
use super::text::Text;

/// Draws `menu` with the options the viewing of `stats` offers, marking the
/// one in use; `s` scales the 1080p layout to the surface. Records the
/// options in `hits`.
pub fn draw(menu: &Menu, r: &mut Renderer, t: &mut Text, s: f32, stats: &Stats, hits: &mut Hits, language: Language) {
    let (options, focus) = menu.options(stats);
    let panel = Panel::right(s);
    panel.draw_back(r, panel.row_top(options.len()) + 30.0 * s);
    panel.draw_title(r, t, &text!(language, "quality-title"), panel.text_right());
    let in_use = text!(language, "quality-in-use");
    for (i, &option) in options.iter().enumerate() {
        panel.draw_row_box(r, hits, i, Target::Quality(i), i == focus);
        let mark = (option == stats.quality).then_some(in_use.as_str());
        panel.draw_row_text(r, t, i, &option.label(), mark, i == focus);
    }
}
