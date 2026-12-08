//! The loader over the video while a viewing waits for its first frame,
//! as the core shapes it (`look::loader`).

use std::time::Duration;

use mana_core::look::loader::{self, DOT};

use super::TEXT;
use super::gfx::Renderer;

/// The loader, `elapsed` after the viewing started, on a surface of
/// `surface` drawable pixels.
pub fn draw(r: &mut Renderer, s: f32, surface: (i32, i32), elapsed: Duration) {
    let (cx, cy) = (surface.0 as f32 / 2.0, surface.1 as f32 / 2.0);
    for (x, y, alpha) in loader::dots(elapsed) {
        let side = DOT * s;
        r.rect(cx + x * s - side / 2.0, cy + y * s - side / 2.0, side, side, TEXT.with_alpha(alpha));
    }
}
