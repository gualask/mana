//! A line of keys, as the TV's (its `footer.rs`): each key as a key cap,
//! then what it does. It wraps between two commands, never inside one.

use mana_core::language::keys::commands;
use rune::tok;
use rune::{Color, El, row, text};

use super::DETAIL;

/// The line of `line`, a line of keys of the catalogs (`[Esc] close`).
pub(super) fn keys(line: &str) -> El {
    let t = tok::theme(true);
    let mut keys = row().w_full().flex_wrap().gaps(8.0, 20.0);
    for command in commands(line) {
        let mut caps = row().gap(4.0);
        for key in command.keys {
            let cap = row().px(6.0).py(1.0).radius(5.0).fill(Color::WHITE.alpha(0.08)).border(1.0, Color::WHITE.alpha(0.14));
            caps = caps.child(cap.child(text(key).font(DETAIL).color(t.text)));
        }
        let action = text(command.action).font(DETAIL).color(t.text_secondary);
        keys = keys.child(row().gap(8.0).items_center().child(caps).child(action));
    }
    keys
}
