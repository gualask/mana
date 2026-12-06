//! How long a picture pushed to Rune's surface takes to reach the screen,
//! measured on the frames Rune reports presented (Metal's `presentedTime`
//! on macOS): Rune draws the surface's latest picture on its next frame,
//! which waits behind those queued for the display. The video pushes each
//! picture that much before its sound is heard, as players release a
//! picture for the refresh that shows it. Where the system reports no
//! presentation, the delay stays zero.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rune::NativeSurface;

/// Pictures pushed, and frames drawn, remembered until presented: about a
/// second, well beyond the frames queued for the display.
const KEPT: usize = 64;
/// The delay is the median of this many measures.
const MEASURES: usize = 31;

#[derive(Clone)]
pub struct Screen(Arc<Mutex<Inner>>);

struct Inner {
    surface: NativeSurface,
    /// The id of the last picture pushed, counted over every viewing so
    /// that a viewing's pictures are not taken for an earlier one's.
    last_id: u64,
    /// When each picture was pushed, by its frame id.
    pushed: VecDeque<(u64, Instant)>,
    /// The frame id of the picture each frame drawn showed first, by the
    /// frame's sequence number.
    drawn: VecDeque<(u64, u64)>,
    /// The last picture drawn, so that a frame drawing it again is not
    /// taken for its first.
    last_drawn: Option<u64>,
    measures: VecDeque<Duration>,
    delay: Duration,
}

impl Screen {
    pub fn new(surface: NativeSurface) -> Self {
        let inner = Inner {
            surface,
            last_id: 0,
            pushed: VecDeque::new(),
            drawn: VecDeque::new(),
            last_drawn: None,
            measures: VecDeque::new(),
            delay: Duration::ZERO,
        };
        Self(Arc::new(Mutex::new(inner)))
    }

    /// How long a picture pushed now takes to show.
    pub fn delay(&self) -> Duration {
        self.0.lock().unwrap().delay
    }

    /// The id of the next picture to push.
    pub fn next_id(&self) -> u64 {
        let mut inner = self.0.lock().unwrap();
        inner.last_id += 1;
        inner.last_id
    }

    /// The picture `frame_id` was pushed to the surface.
    pub fn pushed(&self, frame_id: u64) {
        keep(&mut self.0.lock().unwrap().pushed, (frame_id, Instant::now()));
    }

    /// Rune drew the frame `seq`, with the surface's latest picture.
    pub fn drawn(&self, seq: u64) {
        let mut inner = self.0.lock().unwrap();
        let Some(frame_id) = inner.surface.timing().map(|timing| timing.frame_id) else { return };
        if inner.last_drawn != Some(frame_id) {
            inner.last_drawn = Some(frame_id);
            keep(&mut inner.drawn, (seq, frame_id));
        }
    }

    /// The frame `seq` reached the screen `at`, or was skipped: the delay
    /// of the picture it showed first.
    pub fn presented(&self, seq: u64, at: Option<Instant>) {
        let mut inner = self.0.lock().unwrap();
        let Some(index) = inner.drawn.iter().position(|&(drawn, _)| drawn == seq) else { return };
        let (_, frame_id) = inner.drawn.remove(index).unwrap_or_default();
        let pushed = inner.pushed.iter().find(|&&(id, _)| id == frame_id).map(|&(_, at)| at);
        if let (Some(pushed), Some(at)) = (pushed, at) {
            let inner = &mut *inner;
            keep(&mut inner.measures, at.saturating_duration_since(pushed));
            inner.delay = median(&inner.measures);
        }
    }
}

/// Appends `value`, forgetting the oldest beyond what is kept.
fn keep<T>(values: &mut VecDeque<T>, value: T) {
    if values.len() == KEPT {
        values.pop_front();
    }
    values.push_back(value);
}

/// The median of the last measures: a frame the system was late with does
/// not move it.
fn median(measures: &VecDeque<Duration>) -> Duration {
    let mut last: Vec<Duration> = measures.iter().rev().take(MEASURES).copied().collect();
    last.sort();
    last.get(last.len() / 2).copied().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_delay_is_the_median_of_the_last_measures() {
        let ms = Duration::from_millis;
        let mut measures: VecDeque<Duration> = [ms(900), ms(50), ms(48), ms(49), ms(10)].into();
        assert_eq!(median(&measures), ms(49), "one late frame and one early do not move it");
        for _ in 0..MEASURES {
            keep(&mut measures, ms(16));
        }
        assert_eq!(median(&measures), ms(16), "only the last measures count");
        assert_eq!(median(&VecDeque::new()), Duration::ZERO);
    }

    #[test]
    fn the_ids_go_on_from_one_viewing_to_the_next() {
        let screen = Screen::new(NativeSurface::new());
        let first = screen.next_id();
        // A new viewing, with the same screen: its pictures get new ids.
        assert_eq!(screen.clone().next_id(), first + 1);
    }

    #[test]
    fn a_picture_is_measured_by_the_first_frame_that_drew_it() {
        let screen = Screen::new(NativeSurface::new());
        let pushed = Instant::now();
        {
            let mut inner = screen.0.lock().unwrap();
            inner.pushed.push_back((7, pushed));
            inner.drawn.push_back((40, 7));
        }
        // A frame never drawn, and one skipped, measure nothing.
        screen.presented(39, Some(pushed + Duration::from_millis(5)));
        assert_eq!(screen.delay(), Duration::ZERO);
        screen.presented(40, Some(pushed + Duration::from_millis(48)));
        assert_eq!(screen.delay(), Duration::from_millis(48));
        assert!(screen.0.lock().unwrap().drawn.is_empty(), "a frame presented is forgotten");
    }
}
