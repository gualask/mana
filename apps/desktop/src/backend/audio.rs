//! The audio: each frame decoded at once, as stereo at the output's rate,
//! queued with its timestamp, and taken by the system's output (cpal) on a
//! thread of its own, which tells the clock when the system will play the
//! samples it takes (their latency, the device's included), at the
//! window's volume. Paused, or with nothing queued, the output plays
//! silence and the clock stands.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use mana_core::playback::AudioCodec;
use mana_core::playback::ffmpeg::decoder::Decoder;

use super::clock::Clock;

/// Audio queued beyond this many seconds is refused until the output takes
/// it: past the 11.5 s the feeder goes ahead at most.
const MAX_QUEUED_S: u32 = 12;
/// The volume's steps, in percent.
const VOLUME_STEP: i32 = 10;

/// The output's volume, which the window sets and the audio of every
/// viewing reads: a percentage, and whether it is muted.
#[derive(Clone)]
pub struct Volume(Arc<(AtomicU32, AtomicBool)>);

impl Default for Volume {
    fn default() -> Self {
        Self(Arc::new((AtomicU32::new(100), AtomicBool::new(false))))
    }
}

impl Volume {
    /// Raises it a step, or lowers it with `up` false, and unmutes it.
    pub fn step(&self, up: bool) {
        let by = if up { VOLUME_STEP } else { -VOLUME_STEP };
        let level = (self.level() as i32 + by).clamp(0, 100) as u32;
        self.0.0.store(level, Ordering::Relaxed);
        self.0.1.store(false, Ordering::Relaxed);
    }

    pub fn toggle_mute(&self) {
        self.0.1.fetch_xor(true, Ordering::Relaxed);
    }

    pub fn level(&self) -> u32 {
        self.0.0.load(Ordering::Relaxed)
    }

    pub fn muted(&self) -> bool {
        self.0.1.load(Ordering::Relaxed)
    }

    /// What the samples are multiplied by: the level cubed, as mpv's volume
    /// goes, so that each step sounds about as large.
    fn gain(&self) -> f32 {
        if self.muted() { 0.0 } else { (self.level() as f32 / 100.0).powi(3) }
    }
}

pub struct Audio {
    decoder: Decoder,
    queue: Arc<Mutex<Queue>>,
    rate: u32,
    /// Plays while it lives.
    _stream: cpal::Stream,
}

#[derive(Default)]
struct Queue {
    /// Stereo samples with the timestamp of their first, and how many of
    /// them were played.
    chunks: VecDeque<(i64, Vec<f32>, usize)>,
    /// Stereo frames queued.
    frames: usize,
    paused: bool,
}

impl Audio {
    /// Opens the system's default output for `codec`, at `volume`.
    pub fn open(codec: AudioCodec, clock: Arc<Clock>, volume: Volume) -> Result<Self, String> {
        let decoder = Decoder::audio(codec)?;
        let device = cpal::default_host().default_output_device().ok_or("no audio output")?;
        let supported = device.default_output_config().map_err(|e| e.to_string())?;
        if supported.sample_format() != cpal::SampleFormat::F32 {
            return Err(format!("audio output in {}: only f32 is played", supported.sample_format()));
        }
        let config: cpal::StreamConfig = supported.config();
        let (rate, channels) = (config.sample_rate, usize::from(config.channels));
        let queue = Arc::new(Mutex::new(Queue::default()));
        let taken = queue.clone();
        let stream = device
            .build_output_stream(
                config,
                move |out: &mut [f32], info: &cpal::OutputCallbackInfo| {
                    let stamp = info.timestamp();
                    let heard_at = Instant::now() + stamp.playback.saturating_duration_since(stamp.callback);
                    play(&taken, &clock, out, (channels, rate), heard_at, volume.gain())
                },
                |error| mana_core::log::log!("audio output: {error}"),
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self { decoder, queue, rate, _stream: stream })
    }

    /// Decodes one frame into the queue; false when the queue is full and
    /// the frame must come again.
    pub fn feed(&mut self, data: &[u8], pts_ns: i64) -> Result<bool, String> {
        if self.queue.lock().unwrap().frames > (MAX_QUEUED_S * self.rate) as usize {
            return Ok(false);
        }
        while !self.decoder.send(data, pts_ns)? {
            self.take()?;
        }
        self.take()?;
        Ok(true)
    }

    fn take(&mut self) -> Result<(), String> {
        while let Some(sound) = self.decoder.sound(self.rate)? {
            let mut queue = self.queue.lock().unwrap();
            queue.frames += sound.samples.len() / 2;
            queue.chunks.push_back((sound.pts_ns, sound.samples, 0));
        }
        Ok(())
    }

    pub fn set_paused(&self, paused: bool) {
        self.queue.lock().unwrap().paused = paused;
    }
}

/// Fills `out`, of `channels` interleaved at `rate`, from the queue at
/// `gain`: stereo to the first two channels, silence elsewhere and when
/// nothing is queued. The system plays its first frame at `heard_at`.
fn play(queue: &Mutex<Queue>, clock: &Clock, out: &mut [f32], (channels, rate): (usize, u32), heard_at: Instant, gain: f32) {
    out.fill(0.0);
    let discard_before = clock.discard_before(heard_at);
    let mut guard = queue.lock().unwrap();
    let queue = &mut *guard;
    if queue.paused {
        return;
    }
    let frame_ns = 1_000_000_000 / i64::from(rate);
    if let Some(cutoff) = discard_before {
        discard_late(queue, cutoff, frame_ns);
    }
    let played = mix(queue, out, channels, frame_ns, gain);
    // One lock at a time: the video thread reads the clock often.
    drop(guard);
    if let Some((first, end)) = played {
        clock.heard(first, heard_at, end);
    }
}

fn discard_late(queue: &mut Queue, cutoff: i64, frame_ns: i64) {
    while let Some((pts, samples, played)) = queue.chunks.front() {
        if pts.saturating_add((samples.len() / 2) as i64 * frame_ns) > cutoff {
            break;
        }
        queue.frames = queue.frames.saturating_sub(samples.len() / 2 - played);
        queue.chunks.pop_front();
    }
}

fn mix(queue: &mut Queue, out: &mut [f32], channels: usize, frame_ns: i64, gain: f32) -> Option<(i64, i64)> {
    // The first sample's time, and the end of the last.
    let (mut first, mut end) = (None, 0);
    for frame in out.chunks_mut(channels) {
        let Some((pts, samples, played)) = queue.chunks.front_mut() else { break };
        let (left, right) = (samples[*played * 2], samples[*played * 2 + 1]);
        frame[0] = left * gain;
        if channels > 1 {
            frame[1] = right * gain;
        }
        let at = *pts + *played as i64 * frame_ns;
        first.get_or_insert(at);
        end = at + frame_ns;
        *played += 1;
        if *played * 2 >= samples.len() {
            queue.chunks.pop_front();
        }
        queue.frames = queue.frames.saturating_sub(1);
    }
    first.map(|at| (at, end))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn old_audio_after_a_gap_cannot_rewind_video() {
        let clock = Clock::new(true);
        let now = Instant::now();
        clock.heard(0, now, 1_000_000_000);
        let at = now + Duration::from_secs(3);
        let mut queue = Queue::default();
        queue.chunks.push_back((1_000_000_000, vec![0.1, 0.1], 0));
        queue.chunks.push_back((3_000_000_000, vec![0.2, 0.2], 0));
        queue.frames = 2;
        let queue = Mutex::new(queue);
        let mut out = [0.0; 2];
        play(&queue, &clock, &mut out, (2, 1000), at, 1.0);
        assert_eq!(out, [0.2, 0.2]);
        assert_eq!(queue.lock().unwrap().frames, 0);
    }

    #[test]
    fn the_output_takes_stereo_into_its_first_channels_and_moves_the_clock_to_what_it_plays() {
        let clock = Clock::new(true);
        let queue = Mutex::new(Queue::default());
        {
            let mut q = queue.lock().unwrap();
            q.chunks.push_back((1_000_000_000, vec![0.1, 0.2, 0.3, 0.4], 0));
            q.chunks.push_back((1_002_000_000, vec![0.5, 0.6], 0));
            q.frames = 3;
        }
        // Four channels, three frames of them: the first two take the stereo.
        let mut out = [9.0; 12];
        let now = Instant::now();
        play(&queue, &clock, &mut out, (4, 1000), now + Duration::from_millis(20), 1.0);
        assert_eq!(out, [0.1, 0.2, 0.0, 0.0, 0.3, 0.4, 0.0, 0.0, 0.5, 0.6, 0.0, 0.0]);
        assert_eq!(queue.lock().unwrap().frames, 0);
        // The first sample is heard in 20 ms; once all are, the clock stands
        // at the end of the last.
        assert!(clock.now_ns().unwrap() < 1_000_000_000);
        std::thread::sleep(Duration::from_millis(40));
        assert_eq!(clock.now_ns(), Some(1_003_000_000));
        // Nothing left, or paused: silence, and the clock stands.
        play(&queue, &clock, &mut out, (4, 1000), Instant::now(), 1.0);
        assert!(out.iter().all(|s| *s == 0.0));
        assert_eq!(clock.now_ns(), Some(1_003_000_000));
    }

    #[test]
    fn the_volume_scales_the_samples_and_muting_silences_them() {
        let volume = Volume::default();
        volume.step(false);
        volume.step(false);
        assert_eq!(volume.level(), 80);
        let clock = Clock::new(true);
        let queue = Mutex::new(Queue::default());
        queue.lock().unwrap().chunks.push_back((0, vec![1.0, -1.0, 1.0, -1.0], 0));
        let mut out = [0.0; 2];
        play(&queue, &clock, &mut out, (2, 1000), Instant::now(), volume.gain());
        assert!((out[0] - 0.512).abs() < 1e-6 && (out[1] + 0.512).abs() < 1e-6, "{out:?}");
        volume.toggle_mute();
        play(&queue, &clock, &mut out, (2, 1000), Instant::now(), volume.gain());
        assert_eq!(out, [0.0, 0.0]);
        // A step unmutes, and the level stays within 0 and 100.
        (0..12).for_each(|_| volume.step(true));
        assert_eq!((volume.level(), volume.muted()), (100, false));
    }
}
