//! Where one variant of a stream goes on from another: each may number its
//! segments its own way (RFC 8216 §4.3.3.2), so what they share is time.

use std::time::Instant;

use super::playlist::{MediaPlaylist, Segment};

/// A point in the time of a stream, the start of a segment, as variants
/// share it: its date, when the playlist has EXT-X-PROGRAM-DATE-TIME; else
/// its distance from the start of an ended playlist, or from the live edge
/// when the playlist was fetched. Its number tells it only within what the
/// distance from the live edge leaves open.
#[derive(Clone)]
pub(super) struct Position {
    sequence: u64,
    date: Option<f64>,
    from_start: f64,
    from_end: f64,
    ended: bool,
    fetched_at: Instant,
}

impl Position {
    /// Where segment `next` of `playlist` starts; the end of the playlist
    /// when `next` comes after it.
    pub(super) fn of(playlist: &MediaPlaylist, next: u64, fetched_at: Instant) -> Self {
        let starts = starts(playlist);
        let at = starts.iter().find(|s| s.sequence >= next).unwrap_or(starts.last().expect("the end is a start"));
        let total = starts.last().map_or(0.0, |s| s.time);
        Self { sequence: at.sequence, date: at.date, from_start: at.time, from_end: total - at.time, ended: playlist.ended, fetched_at }
    }

    /// The segment of `playlist`, fetched at `fetched_at`, that starts
    /// nearest to this point, and how many seconds from it: by date when
    /// both have one, else by distance from the start of two ended
    /// playlists, else from the live edge, which moved on meanwhile. Past
    /// its last segment, the one to come.
    ///
    /// The live edge moves a segment at a time, so its distance is off by
    /// up to one: the nearest start alone would skip a segment published
    /// between the two downloads, or repeat one when the next is almost
    /// due. A segment that near with the same number is the one, as most
    /// variants share their numbering, though none has to.
    pub(super) fn nearest(&self, playlist: &MediaPlaylist, fetched_at: Instant) -> (u64, f64) {
        let starts = starts(playlist);
        let total = starts.last().map_or(0.0, |s| s.time);
        let distance: Box<dyn Fn(&Start) -> f64> = match self.date {
            Some(date) if starts.iter().all(|s| s.date.is_some()) => Box::new(move |s| (s.date.unwrap_or_default() - date).abs()),
            _ if self.ended && playlist.ended => Box::new(|s| (s.time - self.from_start).abs()),
            _ => {
                let since = fetched_at.saturating_duration_since(self.fetched_at).as_secs_f64();
                let time = total - (self.from_end + since);
                let target = playlist.target_duration.as_secs_f64();
                if starts.iter().any(|s| s.sequence == self.sequence && (s.time - time).abs() < target) {
                    return (self.sequence, 0.0);
                }
                Box::new(move |s| (s.time - time).abs())
            }
        };
        let nearest = starts.iter().min_by(|a, b| distance(a).total_cmp(&distance(b))).expect("the end is a start");
        (nearest.sequence, distance(nearest))
    }

    /// The segment of `playlist` that can take the place of the one here:
    /// the `nearest`, unless it is still to come or starts more than half
    /// a target duration away, as the playlist does not reach here then.
    pub(super) fn replacement<'a>(&self, playlist: &'a MediaPlaylist, fetched_at: Instant) -> Option<&'a Segment> {
        let (sequence, away) = self.nearest(playlist, fetched_at);
        let reached = away <= playlist.target_duration.as_secs_f64() / 2.0;
        playlist.segments.iter().find(|s| reached && s.sequence == sequence)
    }
}

/// Where a segment starts, from the start of its playlist.
struct Start {
    sequence: u64,
    time: f64,
    date: Option<f64>,
}

/// Where each segment of `playlist` starts, then where the next one will.
fn starts(playlist: &MediaPlaylist) -> Vec<Start> {
    let mut starts = Vec::with_capacity(playlist.segments.len() + 1);
    let (mut time, mut date, mut sequence) = (0.0, None, playlist.media_sequence);
    for segment in &playlist.segments {
        starts.push(Start { sequence: segment.sequence, time, date: segment.date });
        let duration = segment.duration.as_secs_f64();
        (time, date, sequence) = (time + duration, segment.date.map(|d| d + duration), segment.sequence + 1);
    }
    starts.push(Start { sequence, time, date });
    starts
}
