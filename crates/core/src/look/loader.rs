//! The loader both apps show over the video while a viewing waits for its
//! first frame (`Stats::waiting`): dots on a circle at the centre of the
//! screen, lit one after another. The sizes are for a 1080-line screen.

use std::time::Duration;

const DOTS: usize = 12;
/// How long each dot stays the brightest.
const STEP: Duration = Duration::from_millis(80);
/// How often the screen is drawn while the loader turns: twice per step,
/// so that no step is skipped.
pub const REDRAW: Duration = Duration::from_millis(STEP.as_millis() as u64 / 2);
/// The circle's radius and the dots' side.
pub const RADIUS: f32 = 40.0;
pub const DOT: f32 = 10.0;
/// The dimmest dot, at the end of the trail.
const DIMMEST: f32 = 0.15;

/// Each dot's offset from the centre, clockwise from the top, and its
/// opacity, `elapsed` after the viewing started: the brightest the one
/// `elapsed` has reached, the others fading behind it.
pub fn dots(elapsed: Duration) -> impl Iterator<Item = (f32, f32, f32)> {
    let head = (elapsed.as_millis() / STEP.as_millis()) as usize % DOTS;
    (0..DOTS).map(move |i| {
        let angle = i as f32 / DOTS as f32 * std::f32::consts::TAU;
        let behind = (head + DOTS - i) % DOTS;
        let alpha = 1.0 - (1.0 - DIMMEST) * behind as f32 / (DOTS - 1) as f32;
        (RADIUS * angle.sin(), -RADIUS * angle.cos(), alpha)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_brightest_dot_goes_round_and_the_others_fade_behind_it() {
        let at_start: Vec<_> = dots(Duration::ZERO).collect();
        assert_eq!(at_start.len(), DOTS);
        let (x, y, alpha) = at_start[0];
        assert!(x.abs() < 1e-3 && (y + RADIUS).abs() < 1e-3 && alpha == 1.0);
        assert!((at_start[1].2 - DIMMEST).abs() < 1e-6);
        let later: Vec<_> = dots(STEP * 3).collect();
        assert_eq!(later[3].2, 1.0);
        assert!(later[2].2 > later[1].2 && later[1].2 > later[0].2);
    }
}
