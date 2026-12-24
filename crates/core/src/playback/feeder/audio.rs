//! The audio: each frame after silence for any gap before it, and none of a
//! time already fed.

use super::Feeder;
use crate::log::debug;
use crate::playback::Error;
use crate::playback::silence::Silence;
use crate::playback::timeline::Track;

/// Audio missing for longer than this many frames is filled with silence.
const MAX_AUDIO_GAP_FRAMES: i64 = 4;

impl Feeder<'_> {
    /// Feeds one ADTS (or other) audio frame, after silence for any gap
    /// before it, also from the start of the video: the decoder beeps when
    /// its audio runs out. A frame of a time already fed, or from before that
    /// start, is dropped: it would sound late, and hold back what follows.
    pub(super) fn feed_audio(&mut self, data: &[u8], section: u64, source_us: i64) -> Result<bool, Error> {
        let at = self.place(Track::Audio, source_us, section);
        if !self.silence.as_ref().is_some_and(|s| s.matches(data)) {
            self.silence = Silence::matching(data);
        }
        let ends = at + self.silence.as_ref().map_or(0, Silence::duration_us);
        if at < self.audio_end_us && ends <= self.audio_end_us {
            return Ok(true);
        }
        if !self.fill_silence(at)? {
            return Ok(false);
        }
        if let Some(since) = self.silent_since_us.take() {
            debug!("audio back after {} ms of silence", (at - since) / 1000);
        }
        self.timeline.reach(at);
        if !self.push(Track::Audio, at, at, |b, ns| b.feed_audio(data, ns))? {
            return Ok(false);
        }
        self.audio_end_us = ends;
        Ok(true)
    }

    /// Feeds silent frames from the end of the audio fed so far up to
    /// `until_us`, when more than a few frames are missing.
    pub(super) fn fill_silence(&mut self, until_us: i64) -> Result<bool, Error> {
        let Some(silence) = self.silence.as_ref() else { return Ok(true) };
        let (frame, step, mut at) = (silence.frame().to_vec(), silence.duration_us(), self.audio_end_us);
        if until_us - at <= MAX_AUDIO_GAP_FRAMES * step {
            return Ok(true);
        }
        if self.silent_since_us.is_none() {
            debug!("audio missing from {} ms on: silence in its place", at / 1000);
            self.silent_since_us = Some(at);
        }
        while at + step <= until_us {
            if !self.push(Track::Audio, at, at, |b, ns| b.feed_audio(&frame, ns))? {
                return Ok(false);
            }
            at += step;
            self.audio_end_us = at;
        }
        Ok(true)
    }
}
