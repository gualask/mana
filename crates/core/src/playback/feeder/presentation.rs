//! What the decoder displays: its position, stalls and freezes, and the
//! pause while data is missing.

use std::time::{Duration, Instant};

use super::Feeder;
use crate::playback::Error;
use crate::log::log;

/// While no data arrives, the decoder is paused once it has less than this
/// ahead of the displayed frame (µs); it resumes with the full lead.
const PAUSE_BELOW_US: i64 = 500_000;
/// Displayed position unchanged this long counts as a stall.
const STALL_AFTER: Duration = Duration::from_secs(1);

impl Feeder<'_> {
    /// Called while no data arrives: pauses the decoder before it runs dry.
    pub(super) fn pause_if_running_dry(&mut self) {
        if self.paused.is_some() || self.ran_dry {
            return;
        }
        let Some(position) = self.displayed() else { return };
        let ahead = self.video_handed_us - position;
        if ahead >= PAUSE_BELOW_US {
            return;
        }
        if self.backend.pause() {
            log!("data running low: pipeline paused at {} ms with {} ms ahead", position / 1000, ahead / 1000);
            self.paused = Some(Instant::now());
        } else {
            log!("data running low: pause refused");
            self.ran_dry = true;
        }
    }

    /// Resumes a decoder paused for lack of data.
    pub(super) fn resume(&mut self) -> Result<(), Error> {
        let Some(paused) = self.paused.take() else { return Ok(()) };
        if !self.backend.resume() {
            return Err(Error::DecoderWontResume);
        }
        log!("pipeline resumed after {} ms paused", paused.elapsed().as_millis());
        self.restart_frozen_timer();
        Ok(())
    }

    /// The decoder stood still for lack of data, not stuck: its freeze
    /// counts from now.
    pub(super) fn restart_frozen_timer(&mut self) {
        if let Some((position, _)) = self.presented {
            self.presented = Some((position, Instant::now()));
        }
    }

    /// Where the decoder's clock is on the timeline (µs): past the displayed
    /// position by the time since it changed. The clock runs on through a
    /// hole in the stream, a segment skipped, while the position stays:
    /// waiting for it to move would hold back the very data that moves it.
    /// That it stays short of the last frame handed over means nothing: the
    /// decoder holds back the pictures it may have to reorder, and the TV
    /// tells its position five times a second.
    pub(super) fn playing_at(&mut self) -> Option<i64> {
        let position = self.displayed()?;
        let since = self.presented.filter(|_| self.paused.is_none()).map_or(Duration::ZERO, |(_, changed)| changed.elapsed());
        Some(position + since.as_micros() as i64)
    }

    /// Displayed position on the timeline (µs), tracking stalls.
    pub(super) fn displayed(&mut self) -> Option<i64> {
        let now = self.backend.presented_ns()? / 1000;
        match self.presented {
            Some((last, changed)) if last == now => {
                if !self.stalled && changed.elapsed() > STALL_AFTER {
                    self.stalled = true;
                    log!("presentation still at {} ms", now / 1000);
                }
            }
            _ => {
                if self.stalled {
                    let stopped = self.presented.map_or(0, |(_, changed)| changed.elapsed().as_millis());
                    log!("presentation resumed after {stopped} ms");
                    self.stalled = false;
                }
                self.presented = Some((now, Instant::now()));
            }
        }
        Some(now)
    }
}
