//! A line of keys, as the TV's (its `footer.rs`): each key as a key cap,
//! then what it does. It wraps between two commands, never inside one;
//! `width` says how wide it is on one line.

use mana_core::language::keys::{Command, commands};
use rune::tok;
use rune::{Color, El, row, text};

use super::DETAIL;

/// Between a cap's edges and its label.
const CAP_PADDING: f32 = 6.0;
/// Between two keys, between the keys and the action, between two
/// commands, between two lines.
const KEY_GAP: f32 = 4.0;
const ACTION_GAP: f32 = 8.0;
const COMMAND_GAP: f32 = 20.0;
const LINE_GAP: f32 = 8.0;

/// The line of `line`, a line of keys of the catalogs (`[Esc] close`).
pub(super) fn keys(line: &str) -> El {
    let t = tok::theme(true);
    let mut keys = row().w_full().flex_wrap().gaps(LINE_GAP, COMMAND_GAP);
    for command in commands(line) {
        let mut caps = row().gap(KEY_GAP);
        for key in command.keys {
            let cap = row().px(CAP_PADDING).py(1.0).radius(5.0).fill(Color::WHITE.alpha(0.08)).border(1.0, Color::WHITE.alpha(0.14));
            caps = caps.child(cap.child(text(key).font(DETAIL).color(t.text)));
        }
        let action = text(command.action).font(DETAIL).color(t.text_secondary);
        keys = keys.child(row().gap(ACTION_GAP).items_center().child(caps).child(action));
    }
    keys
}

/// The width `line` takes on one line, as `keys` lays it out: a border
/// takes no room.
pub(super) fn width(line: &str) -> f32 {
    let commands = commands(line);
    let gaps = commands.len().saturating_sub(1) as f32 * COMMAND_GAP;
    commands.iter().map(command_width).sum::<f32>() + gaps
}

/// The width of `command`: its caps, then its action.
fn command_width(command: &Command) -> f32 {
    let caps: f32 = command.keys.iter().map(|key| text_width(key) + 2.0 * CAP_PADDING).sum();
    let between = command.keys.len().saturating_sub(1) as f32 * KEY_GAP;
    caps + between + ACTION_GAP + text_width(&command.action)
}

fn text_width(text: &str) -> f32 {
    rune::text::measure(text, &[], DETAIL, None).0
}
