//! A line of keys: each key as a key cap, then what it does, a wider space
//! between two commands. It stays on one line: a panel that shows one is
//! as wide as it (`panel`).

use mana_core::language::keys::{Command, commands};

use super::gfx::Renderer;
use super::text::Text;
use super::{MUTED, ROW, TEXT};

/// Where a screen's line of keys starts, at its bottom.
const LEFT: f32 = 120.0;
const TOP: f32 = 974.0;
const PX: f32 = 24.0;
/// The line's height, that of a key cap.
pub(super) const HEIGHT: f32 = 40.0;
const CAP_PADDING: f32 = 12.0;
const EDGE: f32 = 2.0;
/// Between two keys, between the keys and the action, between two
/// commands.
const KEY_GAP: f32 = 8.0;
const ACTION_GAP: f32 = 12.0;
const COMMAND_GAP: f32 = 40.0;

/// Draws `line`, a line of keys of the catalogs (`[OK] select`), at the
/// bottom of a screen.
pub(super) fn draw(r: &mut Renderer, t: &mut Text, s: f32, line: &str) {
    draw_at(r, t, s, (LEFT * s, TOP * s), line);
}

/// Draws `line` from `(x, y)`.
pub(super) fn draw_at(r: &mut Renderer, t: &mut Text, s: f32, (x, y): (f32, f32), line: &str) {
    let mut x = x;
    for command in measure(r, t, s, line) {
        draw_command(r, t, s, &command, (x, y));
        x += command.width + COMMAND_GAP * s;
    }
}

/// The width `line` takes.
pub(super) fn width(r: &mut Renderer, t: &mut Text, s: f32, line: &str) -> f32 {
    let commands = measure(r, t, s, line);
    let gaps = commands.len().saturating_sub(1) as f32 * COMMAND_GAP * s;
    commands.iter().map(|command| command.width).sum::<f32>() + gaps
}

/// A command of a line with its measures.
struct Measured {
    command: Command,
    /// The width of each key's label and of its cap.
    caps: Vec<(f32, f32)>,
    /// Where the action starts, from the command's left.
    action_x: f32,
    width: f32,
}

/// The commands of `line`, measured. A short key, as an arrow, takes a
/// square cap.
fn measure(r: &mut Renderer, t: &mut Text, s: f32, line: &str) -> Vec<Measured> {
    let (px, height) = (PX * s, HEIGHT * s);
    let mut measured = Vec::new();
    for command in commands(line) {
        let caps: Vec<(f32, f32)> =
            command.keys.iter().map(|key| t.width(r, px, key)).map(|label| (label, (label + 2.0 * CAP_PADDING * s).max(height))).collect();
        let action_x = match caps.len() {
            0 => 0.0,
            n => caps.iter().map(|(_, cap)| cap).sum::<f32>() + (n - 1) as f32 * KEY_GAP * s + ACTION_GAP * s,
        };
        let width = action_x + t.width(r, px, &command.action);
        measured.push(Measured { command, caps, action_x, width });
    }
    measured
}

/// Draws `measured` from `(x, y)`: each key in its cap, its label centred,
/// then the action.
fn draw_command(r: &mut Renderer, t: &mut Text, s: f32, measured: &Measured, (x, y): (f32, f32)) {
    let (px, height) = (PX * s, HEIGHT * s);
    let text_top = y + (height - t.line_height(px)) / 2.0;
    let mut cap_x = x;
    for (key, &(label, cap)) in measured.command.keys.iter().zip(&measured.caps) {
        r.rect(cap_x, y, cap, height, MUTED.with_alpha(0.35));
        r.rect(cap_x + EDGE * s, y + EDGE * s, cap - 2.0 * EDGE * s, height - 2.0 * EDGE * s, ROW);
        t.draw(r, cap_x + (cap - label) / 2.0, text_top, px, TEXT, key);
        cap_x += cap + KEY_GAP * s;
    }
    t.draw(r, x + measured.action_x, text_top, px, MUTED, &measured.command.action);
}
