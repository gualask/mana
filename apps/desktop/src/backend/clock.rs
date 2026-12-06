//! The time the pictures are shown at: the audio's, from the sample the
//! output plays at an instant, as Rune gives no presentation time; without
//! audio, the wall clock from the first picture shown. It runs on from there, the
//! audio's no further than the samples handed to the output, so that it
//! stands while none come; paused, it stands still.

use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Clock(Mutex<Inner>);

#[derive(Default)]
struct Inner {
    /// The stream has audio: its samples move the clock.
    audio: bool,
    /// A position and the instant it is presented at, maybe still to come.
    at: Option<(i64, Instant)>,
    /// With audio, the end of the samples handed to the output.
    until: Option<i64>,
    paused: bool,
}

impl Clock {
    pub fn new(audio: bool) -> Self {
        Self(Mutex::new(Inner { audio, ..Inner::default() }))
    }

    /// The position presented, in nanoseconds; None before the first sample
    /// or picture.
    pub fn now_ns(&self) -> Option<i64> {
        position(&self.0.lock().unwrap(), Instant::now())
    }

    /// The output plays the sample at `pts_ns` at the instant `at`, and has
    /// been handed the samples up to `until_ns`.
    pub fn heard(&self, pts_ns: i64, at: Instant, until_ns: i64) {
        let mut inner = self.0.lock().unwrap();
        inner.at = Some((pts_ns, at));
        inner.until = Some(until_ns);
    }

    /// A picture at `pts_ns` was shown: it starts the wall clock of a stream
    /// without audio.
    pub fn shown(&self, pts_ns: i64) {
        let mut inner = self.0.lock().unwrap();
        if !inner.audio && inner.at.is_none() {
            inner.at = Some((pts_ns, Instant::now()));
        }
    }

    pub fn has_audio(&self) -> bool {
        self.0.lock().unwrap().audio
    }

    /// The audio could not play: the wall clock takes over.
    pub fn without_audio(&self) {
        let mut inner = self.0.lock().unwrap();
        inner.audio = false;
        inner.until = None;
    }

    pub fn is_paused(&self) -> bool {
        self.0.lock().unwrap().paused
    }

    pub fn pause(&self) {
        let mut inner = self.0.lock().unwrap();
        if !inner.paused {
            let now = Instant::now();
            inner.at = position(&inner, now).map(|at| (at, now));
            inner.paused = true;
        }
    }

    pub fn resume(&self) {
        let mut inner = self.0.lock().unwrap();
        inner.paused = false;
        inner.at = inner.at.map(|(at, _)| (at, Instant::now()));
    }
}

/// Where `inner` is at `now`: run on from its last position, the audio's
/// no further than the samples handed to the output.
fn position(inner: &Inner, now: Instant) -> Option<i64> {
    let (at, since) = inner.at?;
    if inner.paused {
        return Some(at);
    }
    let run = match now.checked_duration_since(since) {
        Some(after) => nanos(after),
        None => -nanos(since - now),
    };
    let position = at.saturating_add(run);
    Some(inner.until.map_or(position, |until| position.min(until)))
}

/// `duration` in nanoseconds, as the clock counts.
pub fn nanos(duration: Duration) -> i64 {
    i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX / 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_audio_the_first_picture_starts_a_clock_that_pauses() {
        let clock = Clock::new(false);
        assert_eq!(clock.now_ns(), None);
        clock.shown(5_000_000_000);
        std::thread::sleep(Duration::from_millis(20));
        let running = clock.now_ns().unwrap();
        assert!(running >= 5_020_000_000, "{running}");
        clock.pause();
        let paused = clock.now_ns().unwrap();
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(clock.now_ns(), Some(paused));
        clock.resume();
        std::thread::sleep(Duration::from_millis(10));
        assert!(clock.now_ns().unwrap() >= paused + 10_000_000);
    }

    #[test]
    fn with_audio_it_runs_from_the_sample_heard_up_to_the_last_handed_out() {
        let clock = Clock::new(true);
        clock.shown(1_000);
        assert_eq!(clock.now_ns(), None, "a picture does not start an audio clock");
        // The sample at 1 s is heard 30 ms from now: until then the samples
        // before it play.
        let now = Instant::now();
        clock.heard(1_000_000_000, now + Duration::from_millis(30), 1_050_000_000);
        let inner = clock.0.lock().unwrap();
        assert_eq!(position(&inner, now), Some(970_000_000));
        assert_eq!(position(&inner, now + Duration::from_millis(50)), Some(1_020_000_000));
        // No more samples: it stands at the last.
        assert_eq!(position(&inner, now + Duration::from_secs(1)), Some(1_050_000_000));
    }
}
