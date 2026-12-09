//! A line of keys: each key as a key cap, then what it does, a wider space
//! between two commands; past its width it wraps between two commands.

use mana_core::language::keys::commands;

use super::gfx::Renderer;
use super::text::Text;
use super::{MUTED, ROW, TEXT};

/// Where a screen's line of keys starts, at its bottom.
const LEFT: f32 = 120.0;
const TOP: f32 = 974.0;
const PX: f32 = 24.0;
const CAP_HEIGHT: f32 = 40.0;
const CAP_PADDING: f32 = 12.0;
const EDGE: f32 = 2.0;
/// Between two keys, between the keys and the action, between two
/// commands, between two lines.
const KEY_GAP: f32 = 8.0;
const ACTION_GAP: f32 = 12.0;
const COMMAND_GAP: f32 = 40.0;
const LINE_GAP: f32 = 8.0;

/// Draws `line`, a line of keys of the catalogs (`[OK] select`), at the
/// bottom of a screen.
pub(super) fn draw(r: &mut Renderer, t: &mut Text, s: f32, line: &str) {
    lay_out(r, t, s, (LEFT * s, TOP * s), f32::INFINITY, line, true);
}

/// Draws `line` from `at`, within `width`.
pub(super) fn draw_within(r: &mut Renderer, t: &mut Text, s: f32, at: (f32, f32), width: f32, line: &str) {
    lay_out(r, t, s, at, width, line, true);
}

/// The height `line` takes within `width`.
pub(super) fn height(r: &mut Renderer, t: &mut Text, s: f32, width: f32, line: &str) -> f32 {
    lay_out(r, t, s, (0.0, 0.0), width, line, false)
}

/// Places the commands of `line` from `(left, top)`, drawing them if
/// `paint`; returns the height of its lines.
fn lay_out(r: &mut Renderer, t: &mut Text, s: f32, (left, top): (f32, f32), width: f32, line: &str, paint: bool) -> f32 {
    let (px, height) = (PX * s, CAP_HEIGHT * s);
    let (mut x, mut y) = (left, top);
    for command in commands(line) {
        // A short key, as an arrow, in a square cap, its label centred.
        let caps: Vec<(f32, f32)> =
            command.keys.iter().map(|key| t.width(r, px, key)).map(|label| (label, (label + 2.0 * CAP_PADDING * s).max(height))).collect();
        let action_x = match caps.len() {
            0 => 0.0,
            n => caps.iter().map(|(_, cap)| cap).sum::<f32>() + (n - 1) as f32 * KEY_GAP * s + ACTION_GAP * s,
        };
        let command_width = action_x + t.width(r, px, &command.action);
        if x > left && x + command_width > left + width {
            (x, y) = (left, y + height + LINE_GAP * s);
        }
        if paint {
            let text_top = y + (height - px * 1.3) / 2.0;
            let mut cap_x = x;
            for (key, (label, cap)) in command.keys.iter().zip(&caps) {
                r.rect(cap_x, y, *cap, height, MUTED.with_alpha(0.35));
                r.rect(cap_x + EDGE * s, y + EDGE * s, cap - 2.0 * EDGE * s, height - 2.0 * EDGE * s, ROW);
                t.draw(r, cap_x + (cap - label) / 2.0, text_top, px, TEXT, key);
                cap_x += cap + KEY_GAP * s;
            }
            t.draw(r, x + action_x, text_top, px, MUTED, &command.action);
        }
        x += command_width + COMMAND_GAP * s;
    }
    y + height - top
}
