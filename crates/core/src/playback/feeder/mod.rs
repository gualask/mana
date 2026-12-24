//! Feeds packets to the decoder at most a fixed lead ahead of what it is
//! playing. Pacing on the displayed position rather than on our own clock
//! absorbs any clock rate difference; our own only carries it from one
//! position the decoder tells to the next, also over a hole in the stream.
//! While data is missing the decoder is paused before it runs dry: left
//! playing, its clock runs on through the gap and it then races through the
//! data that comes after.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::demux::Formats;
use super::silence::Silence;
use super::timeline::{Timeline, Track, Unwrap};
use super::{Backend, BackendError, Error, OpenBackend, Phase, Stats};
use crate::log::{debug, log};

mod opening;
mod presentation;

pub use opening::{Ended, play};

/// How far ahead of the decoder's clock data is fed, in µs: both tracks
/// have it, whatever their order in the stream.
const LEAD_US: i64 = 1_500_000;
/// How far past the lead one track goes, in µs, while the other's data for
/// the same time comes later in the stream: as long as MPEG-TS lets HEVC
/// data wait for its decoding.
const MAX_SKEW_US: i64 = 10_000_000;
/// How far ahead of what it presents a backend is fed at most: the room it
/// needs for each track, as data it refuses for STUCK_AFTER ends playback.
pub const FED_AHEAD: Duration = Duration::from_micros((LEAD_US + MAX_SKEW_US) as u64);
const RETRY_SLEEP: Duration = Duration::from_millis(5);
const MAX_WAIT_SLICE: Duration = Duration::from_millis(20);
/// A decoder that refuses data for this long is treated as stuck.
const STUCK_AFTER: Duration = Duration::from_secs(3);
/// Displayed position unchanged this long, while data comes, means the
/// decoder is stuck.
const FROZEN_AFTER: Duration = Duration::from_secs(15);
/// At the end of a file, how long to let queued data play out.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(5);
const REPORT_EVERY: Duration = Duration::from_secs(1);
/// Audio missing for longer than this many frames is filled with silence.
const MAX_AUDIO_GAP_FRAMES: i64 = 4;

struct Feeder<'a> {
    backend: Box<dyn Backend>,
    stop: &'a AtomicBool,
    stats: &'a Mutex<Stats>,
    /// Wall clock of the first fed packet; paces feeding until the decoder
    /// reports a displayed frame.
    started: Option<Instant>,
    /// Last displayed position (µs) and when it last changed.
    presented: Option<(i64, Instant)>,
    stalled: bool,
    /// Undoes the MPEG-TS clock wrap, per track.
    clocks: [Unwrap; 2],
    timeline: Timeline,
    last_report: Instant,
    /// Whether the decoder has an audio track to feed.
    audio: bool,
    /// A silent frame in the format of the stream's audio.
    silence: Option<Silence>,
    /// Timeline position where the audio fed so far ends: its start, before
    /// any.
    audio_end_us: i64,
    /// The latest presentation time of the video handed to the decoder
    /// (µs), on the scale of the displayed position, the last frame's: the
    /// pictures ahead of the displayed one end there, and so does a file.
    /// The timeline's position reached is the feeding's, in decode order,
    /// short of it by the pictures held back to reorder them.
    video_handed_us: i64,
    /// Where the current stretch of silence started.
    silent_since_us: Option<i64>,
    /// When data last went to the decoder.
    last_push: Option<Instant>,
    /// Since when the decoder is paused for lack of data.
    paused: Option<Instant>,
    /// Data ran short and the decoder refused to pause: it stood still.
    ran_dry: bool,
}

impl<'a> Feeder<'a> {
    /// Loads a decoder for `formats`, with a timeline starting afresh.
    fn start(open: &OpenBackend, stop: &'a AtomicBool, stats: &'a Mutex<Stats>, formats: Formats) -> Result<Self, Error> {
        show_formats(stats, formats);
        let mut backend = open().map_err(Error::NoDecoder)?;
        let load_started = Instant::now();
        backend.load(&formats)?;
        log!("decoder loaded in {} ms", load_started.elapsed().as_millis());
        let feeder = Feeder {
            backend,
            stop,
            stats,
            started: None,
            presented: None,
            stalled: false,
            clocks: Default::default(),
            timeline: Timeline::default(),
            last_report: Instant::now(),
            audio: formats.audio.is_some(),
            silence: None,
            audio_end_us: 0,
            video_handed_us: 0,
            silent_since_us: None,
            last_push: None,
            paused: None,
            ran_dry: false,
        };
        feeder.set_phase(Phase::Playing);
        Ok(feeder)
    }

    /// Feeds one access unit with its source timestamps, then, with
    /// `silence`, the silence missing up to it. Access units arrive in
    /// decode order: paced on DTS, stamped with PTS; one without either is
    /// skipped. Returns false when playback must stop.
    fn feed_video(
        &mut self,
        data: &[u8],
        section: u64,
        dts: Option<i64>,
        pts: Option<i64>,
        silence: bool,
    ) -> Result<bool, Error> {
        let Some(schedule) = dts.or(pts) else { return Ok(true) };
        let schedule = self.place(Track::Video, schedule, section).max(0);
        let pts_us = pts.map_or(schedule, |pts| self.place(Track::Video, pts, section));
        self.timeline.reach(schedule);
        if !self.push(Track::Video, schedule, pts_us, |b, ns| b.feed_video(data, ns))? {
            return Ok(false);
        }
        self.video_handed_us = self.video_handed_us.max(pts_us);
        if silence { self.fill_silence(self.timeline.reached()) } else { Ok(true) }
    }

    /// Feeds one ADTS (or other) audio frame, after silence for any gap
    /// before it, also from the start of the video: the decoder beeps when
    /// its audio runs out. A frame of a time already fed, or from before that
    /// start, is dropped: it would sound late, and hold back what follows.
    fn feed_audio(&mut self, data: &[u8], section: u64, source_us: i64) -> Result<bool, Error> {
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
    fn fill_silence(&mut self, until_us: i64) -> Result<bool, Error> {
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

    /// At the end of a file: lets the queued data play out.
    fn drain(&mut self) {
        if let Err(error) = self.resume() {
            log!("{error}");
            return;
        }
        self.backend.finish();
        let draining = Instant::now();
        while !self.presented_all() && draining.elapsed() < DRAIN_TIMEOUT
            && !self.stop.load(Ordering::Relaxed)
        {
            std::thread::sleep(MAX_WAIT_SLICE);
        }
    }

    /// Whether the decoder presented all the pictures it was handed.
    /// Nothing shown yet is not all: a file shorter than the lead is all
    /// fed before its first picture.
    fn presented_all(&mut self) -> bool {
        self.displayed().is_some_and(|us| us >= self.video_handed_us)
    }

    /// Places a source timestamp on the timeline, unwrapped: negative before
    /// its start, the first packet's time.
    fn place(&mut self, track: Track, source_us: i64, section: u64) -> i64 {
        let source_us = self.clocks[track as usize].apply(source_us);
        self.timeline.place(track, source_us, section).us
    }

    /// Waits for room ahead of the decoder's clock, then hands the data to
    /// the decoder, to present at `pts_us` on the timeline, retrying while
    /// its buffer is full.
    fn push(
        &mut self,
        track: Track,
        schedule: i64,
        pts_us: i64,
        play: impl Fn(&mut dyn Backend, i64) -> Result<bool, BackendError>,
    ) -> Result<bool, Error> {
        if std::mem::take(&mut self.ran_dry) {
            self.restart_frozen_timer();
        }
        if !self.wait_for_room(track, schedule)? {
            return Ok(false);
        }
        let (pts_ns, refused_since) = (pts_us.max(0) * 1000, Instant::now());
        while !play(self.backend.as_mut(), pts_ns)? {
            if self.stop.load(Ordering::Relaxed) {
                return Ok(false);
            }
            if refused_since.elapsed() > STUCK_AFTER {
                return Err(Error::DecoderRefuses(refused_since.elapsed()));
            }
            std::thread::sleep(RETRY_SLEEP);
        }
        self.last_push = Some(Instant::now());
        self.publish();
        Ok(true)
    }

    /// Sleeps until `schedule` is at most the lead ahead of the decoder's
    /// clock, or of the wall clock before the first frame is displayed. A
    /// decoder paused for lack of data resumes once it has the lead. While
    /// the other track is short of the lead its data is still to come, after
    /// this in the stream, and waiting here would hold it back until too late.
    fn wait_for_room(&mut self, track: Track, schedule: i64) -> Result<bool, Error> {
        let started = *self.started.get_or_insert_with(Instant::now);
        loop {
            if self.stop.load(Ordering::Relaxed) {
                return Ok(false);
            }
            let position = self.playing_at().unwrap_or_else(|| started.elapsed().as_micros() as i64);
            // Asked first: the clock of a frozen decoder is taken to run on,
            // and data that comes in real time would never wait.
            if self.paused.is_none() && self.presented.is_some_and(|(_, changed)| changed.elapsed() > FROZEN_AFTER) {
                return Err(Error::DecoderFrozen(FROZEN_AFTER));
            }
            let lead = position + LEAD_US;
            if schedule <= lead {
                return Ok(true);
            }
            if self.paused.is_some() {
                self.resume()?;
                continue;
            }
            if self.end_beside(track).is_some_and(|end| end < lead) && schedule <= lead + MAX_SKEW_US {
                return Ok(true);
            }
            std::thread::sleep(MAX_WAIT_SLICE);
        }
    }

    /// Where the data handed over of the track beside `track` ends on the
    /// timeline (µs); None when the decoder has no other.
    fn end_beside(&self, track: Track) -> Option<i64> {
        match track {
            Track::Video => self.audio.then_some(self.audio_end_us),
            Track::Audio => Some(self.video_handed_us),
        }
    }

    fn publish(&mut self) {
        let mut stats = self.stats.lock().unwrap();
        stats.presented_ms = self.backend.presented_ns().map(|ns| ns / 1_000_000);
        if self.last_report.elapsed() >= REPORT_EVERY {
            self.last_report = Instant::now();
            debug!(
                "position: sent {} ms, presented {:?} ms, buffer low {}",
                self.timeline.reached() / 1000,
                stats.presented_ms,
                self.backend.buffer_low()
            );
        }
    }

    fn set_phase(&self, phase: Phase) {
        self.stats.lock().unwrap().phase = phase;
    }
}

/// Shows `formats` as those playing.
fn show_formats(stats: &Mutex<Stats>, formats: Formats) {
    stats.lock().unwrap().formats = Some(formats);
}

#[cfg(test)]
mod tests;
