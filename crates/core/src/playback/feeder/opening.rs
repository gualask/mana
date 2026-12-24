//! Plays one opening of a source: what the reader hands over goes to the
//! feeder, a section that needs another decoder loads one, and a live
//! source starved too long asks to be opened again.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::{Feeder, MAX_WAIT_SLICE, show_formats};
use crate::log::log;
use crate::playback::demux::{Formats, Packet};
use crate::playback::reader::{Demuxed, Reader};
use crate::playback::{Error, OpenBackend, Phase, Stats};

/// Nothing to feed for this long: a live source is opened again from the
/// live edge, as a TV tunes in again after losing the signal, rather than
/// going on as far behind the live edge as the gap lasted.
const RETUNE_AFTER: Duration = Duration::from_secs(10);
/// Added to the audio's presentation times only, to correct lip sync, in
/// µs.
const AUDIO_OFFSET_US: i64 = 0;

/// How playing one opening of a source ended.
pub enum Ended {
    /// Stopped, or the end of the source.
    Done,
    /// A live source starved for RETUNE_AFTER, now with data again.
    Retune(Duration),
}

/// Plays what `reader` reads until the end, a stop or, live, a retune.
pub fn play(reader: &Reader, live: bool, open: &OpenBackend, stop: &AtomicBool, stats: &Mutex<Stats>) -> Result<Ended, Error> {
    let (first, description) = &reader.formats;
    log!("source: {description}");
    let mut playing = Playing::start(Load { open, stop, stats }, *first, reader.without_audio)?;
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(Ended::Done);
        }
        let Some(next) = reader.next(MAX_WAIT_SLICE)? else {
            playing.feeder.pause_if_running_dry();
            continue;
        };
        if let Some(idle) = starved(&playing.feeder, live) {
            return Ok(Ended::Retune(idle));
        }
        let ended = match next {
            Demuxed::Packet(packet) => playing.packet(packet)?,
            Demuxed::Section { formats, without_audio } => {
                playing = playing.section(formats, without_audio)?;
                None
            }
            Demuxed::Looped => playing.looped(),
            Demuxed::Failed(error) => return Err(Error::Demuxer(error)),
        };
        if let Some(ended) = ended {
            return Ok(ended);
        }
    }
}

/// How long a live source has had nothing to feed, once past RETUNE_AFTER.
fn starved(feeder: &Feeder, live: bool) -> Option<Duration> {
    feeder.last_push.map(|last| last.elapsed()).filter(|idle| live && *idle > RETUNE_AFTER)
}

/// What loading a decoder needs.
struct Load<'a> {
    open: &'a OpenBackend,
    stop: &'a AtomicBool,
    stats: &'a Mutex<Stats>,
}

/// The decoder of the opening, the formats it is loaded for and whether
/// the section lacks the audio it has: loaded again for a section that
/// needs another one.
struct Playing<'a> {
    load: Load<'a>,
    feeder: Feeder<'a>,
    formats: Formats,
    without_audio: bool,
    /// The audio read before the first video packet, where the timeline
    /// starts; None from then on.
    before_video: Option<Vec<Packet>>,
}

impl<'a> Playing<'a> {
    fn start(load: Load<'a>, formats: Formats, without_audio: bool) -> Result<Self, Error> {
        let feeder = Feeder::start(load.open, load.stop, load.stats, formats)?;
        Ok(Self { load, feeder, formats, without_audio, before_video: Some(Vec::new()) })
    }

    /// Feeds `packet`; how the opening ended, when it did. The first video
    /// packet goes first, so that the timeline starts there and not at a
    /// sound of seconds later, which a stream may carry before it.
    fn packet(&mut self, packet: Packet) -> Result<Option<Ended>, Error> {
        let waiting = match (&packet, &mut self.before_video) {
            (Packet::Audio { .. }, Some(waiting)) => {
                waiting.push(packet);
                return Ok(None);
            }
            (Packet::Video { .. }, waiting) => waiting.take().unwrap_or_default(),
            _ => Vec::new(),
        };
        for packet in std::iter::once(packet).chain(waiting) {
            if !self.feed(packet)? {
                return Ok(Some(Ended::Done));
            }
        }
        Ok(None)
    }

    /// Feeds one packet; false when playback must stop, as at the end.
    fn feed(&mut self, packet: Packet) -> Result<bool, Error> {
        let audio = self.formats.audio.is_some();
        match packet {
            Packet::Video { data, pts_us, dts_us, section, .. } => {
                // The decoder has an audio track: keep it fed alongside the video.
                let silence = (audio && self.without_audio).then_some(AUDIO_OFFSET_US);
                self.feeder.feed_video(&data, section, dts_us, pts_us, silence)
            }
            Packet::Audio { data, pts_us: Some(pts), section } if audio => {
                self.feeder.feed_audio(&data, section, pts, AUDIO_OFFSET_US)
            }
            Packet::Audio { .. } => Ok(true),
            Packet::Eof => {
                self.feeder.set_phase(Phase::Draining);
                self.feeder.drain();
                Ok(false)
            }
        }
    }

    /// A new section, with its formats when known: a decoder loaded again,
    /// as for a new channel, on a new timeline, when the section needs
    /// another one; else only the screens learn its formats, as a
    /// resolution that changes.
    fn section(mut self, formats: Option<(Formats, String)>, without_audio: bool) -> Result<Self, Error> {
        self.without_audio = without_audio;
        let Some((next, description)) = formats else { return Ok(self) };
        if !self.formats.need_reload_for(&next) {
            show_formats(self.load.stats, next);
            return Ok(self);
        }
        let reloading = Instant::now();
        let Self { load, feeder, formats, .. } = self;
        // The TV plays one pipeline at a time: this one goes before the
        // next one loads.
        drop(feeder);
        let playing = Self::start(load, Formats { audio: next.audio.or(formats.audio), ..next }, without_audio)?;
        log!("decoder reloaded for {description} in {} ms", reloading.elapsed().as_millis());
        Ok(playing)
    }

    /// A local file started again from its beginning.
    fn looped(&mut self) -> Option<Ended> {
        let offset_us = self.feeder.timeline.continue_after_loop();
        log!("restarted from the beginning, offset {} ms", offset_us / 1000);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::fake;
    use crate::playback::{AudioCodec, VideoCodec};

    /// An ADTS frame: AAC-LC, 48 kHz, stereo, 16 bytes long.
    const ADTS: [u8; 16] = [0xFF, 0xF1, 0x4C, 0x80, 0x02, 0x1F, 0xFC, 0, 0, 0, 0, 0, 0, 0, 0, 0];

    #[test]
    fn the_timeline_starts_at_the_first_video_packet_also_when_audio_comes_before_it() {
        let (open, fed) = fake::open();
        let (stop, stats) = (AtomicBool::new(false), Mutex::new(Stats::default()));
        let formats = Formats { video: VideoCodec::H264, width: 1280, height: 720, audio: Some(AudioCodec::Aac) };
        let mut playing = Playing::start(Load { open: &open, stop: &stop, stats: &stats }, formats, false).unwrap();
        let audio = |pts| Packet::Audio { data: ADTS.to_vec(), pts_us: Some(pts), section: 0 };
        let video = |pts| Packet::Video { data: b"au".to_vec(), pts_us: Some(pts), dts_us: Some(pts), keyframe: true, section: 0 };
        // Joined where the stream carries the audio a second before the
        // video of its time.
        for packet in [audio(11_000_000), audio(11_021_333), video(10_000_000), video(10_040_000)] {
            assert!(playing.packet(packet).unwrap().is_none());
        }
        let fed = fed.lock().unwrap();
        assert_eq!(fed.video, [0, 40_000_000]);
        // Silence up to the sound, then the two frames that waited.
        assert_eq!(fed.audio.first(), Some(&0));
        assert_eq!(fed.audio[fed.audio.len() - 2..], [1_000_000_000, 1_021_333_000]);
    }
}
