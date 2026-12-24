//! Where following a live playlist stands from one reload to the next, and
//! the rules that follow from it: where to start, what goes ahead of a
//! segment, where another variant goes on, when to reload, when the
//! playlist is stuck.

use std::time::{Duration, Instant};

use url::Url;

use super::playlist::{MediaPlaylist, Segment};
use super::position::Position;
use crate::live::Stall;
use crate::log::{debug, log};

/// A live playlist with nothing new for this many half target durations
/// (3.5 targets, as Media3 waits) is stuck, as is one whose numbering went
/// back (an encoder restarted): the opening asks to be opened again from
/// the live edge.
const STUCK_HALF_TARGETS: u32 = 7;

/// Where following one media playlist stands, from one reload to the next.
pub(super) struct Progress {
    /// The next segment to send, once the first reload chose where to start.
    pub(super) next: Option<u64>,
    /// Where the variant switched from left off, until the first reload of
    /// the new one finds its segment there.
    left: Option<Position>,
    /// Whether the variant switched to takes the place of what waits for
    /// the demuxer too, until its first reload tries.
    pub(super) replaces: bool,
    /// The initialization section (fMP4) last sent ahead of the segments.
    sent_init: Option<Url>,
    pub(super) sent_segment: bool,
    /// The next segment starts a section: another variant is followed, or
    /// the segment that started one was skipped.
    new_section: bool,
    /// When a reload last brought a new segment.
    pub(super) progressed: Instant,
}

impl Progress {
    pub(super) fn new() -> Self {
        Self {
            next: None,
            left: None,
            replaces: false,
            sent_init: None,
            sent_segment: false,
            new_section: false,
            progressed: Instant::now(),
        }
    }

    /// The first segment of `playlist`, fetched at `fetched_at`, to send:
    /// the next one, unless the window moved past it; at the first reload
    /// the live start, or the beginning of an ended playlist; after a
    /// switch, the one where the other variant left off.
    pub(super) fn start(&mut self, playlist: &MediaPlaylist, fetched_at: Instant) -> u64 {
        let first = playlist.media_sequence;
        let mut from = match (self.next, self.left.take()) {
            (Some(next), _) => next,
            (None, Some(left)) => left.nearest(playlist, fetched_at).0,
            (None, None) if playlist.ended => first,
            (None, None) => playlist.live_start(),
        };
        if from < first {
            log!("hls: {} segments behind, jumping to the window", first - from);
            from = first;
        }
        self.next = Some(from);
        from
    }

    /// What goes ahead of `segment`: the number of the section it starts,
    /// when it starts one, with its initialization section, which a section
    /// needs even unchanged, as it is demuxed afresh. The first segment of
    /// another variant starts one too, with the same discontinuity number:
    /// its timestamps go on.
    pub(super) fn opening<'a>(&self, segment: &'a Segment) -> (Option<u64>, Option<&'a Url>) {
        if self.sent_segment && !self.new_section && !segment.discontinuity && !self.is_init_new(segment) {
            return (None, None);
        }
        (Some(segment.discontinuity_sequence), segment.init.as_ref())
    }

    /// Whether `segment` needs another initialization section than the one
    /// sent last.
    fn is_init_new(&self, segment: &Segment) -> bool {
        segment.init.is_some() && segment.init != self.sent_init
    }

    /// Records `segment` as sent: following goes on after it.
    pub(super) fn sent(&mut self, segment: &Segment) {
        if segment.discontinuity {
            debug!("hls: discontinuity at segment {}", segment.sequence);
        }
        if self.is_init_new(segment) {
            if self.sent_init.is_some() {
                log!("hls: new initialization section at segment {}", segment.sequence);
            }
            self.sent_init = segment.init.clone();
        }
        self.sent_segment = true;
        self.new_section = false;
        self.next = Some(segment.sequence + 1);
    }

    /// Goes on after `segment`, which could not be read.
    pub(super) fn skip(&mut self, segment: &Segment) {
        self.new_section |= segment.discontinuity;
        self.next = Some(segment.sequence + 1);
    }

    /// Leaves `playlist`, fetched at `fetched_at`, for another variant,
    /// which goes on from the same point in time; when it `replaces`, it
    /// takes the place of what still waits for the demuxer too.
    pub(super) fn switch(&mut self, playlist: &MediaPlaylist, fetched_at: Instant, replaces: bool) {
        if let Some(next) = self.next.take() {
            self.left = Some(Position::of(playlist, next, fetched_at));
        }
        self.replaces = replaces;
        self.new_section = true;
    }
}

/// Why `playlist` is stuck, when no reload brought a new segment for `idle`,
/// longer than STUCK_HALF_TARGETS half target durations.
pub(super) fn stuck(playlist: &MediaPlaylist, idle: Duration, next: Option<u64>) -> Option<Stall> {
    if idle <= (playlist.target_duration / 2).saturating_mul(STUCK_HALF_TARGETS) {
        return None;
    }
    let first = playlist.media_sequence;
    let last = playlist.segments.last().map_or(first, |s| s.sequence);
    Some(Stall { idle, last, expected: next.unwrap_or(first) })
}

/// RFC 8216 §6.3.4: reload after the last segment's duration, or half a
/// target duration when nothing was new. The target is an upper bound:
/// waiting that long after shorter segments drains the buffer at every
/// reload. Half a target is the lower one: a segment of zero seconds must
/// not have the playlist reloaded without pause.
pub(super) fn reload_wait(playlist: &MediaPlaylist, added: bool) -> Duration {
    let half = playlist.target_duration / 2;
    let last = playlist.segments.last().map_or(playlist.target_duration, |s| s.duration);
    if added { last.max(half) } else { half }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A live playlist with target duration 2 s and `count` segments of
    /// `duration` s from sequence 10.
    fn playlist(count: u64, duration: f64) -> MediaPlaylist {
        numbered(10, count, duration, "")
    }

    /// `count` segments of `duration` s from sequence `first`, after the
    /// tags in `head`.
    pub(in crate::live::hls) fn numbered(first: u64, count: u64, duration: f64, head: &str) -> MediaPlaylist {
        let mut text = format!("#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXT-X-MEDIA-SEQUENCE:{first}\n{head}");
        for i in 0..count {
            text += &format!("#EXTINF:{duration},\ns{i}.ts\n");
        }
        MediaPlaylist::parse(&text, &Url::parse("http://lab.invalid/media.m3u8").unwrap()).unwrap()
    }

    /// The segment of `to` where following `from` goes on after a switch at
    /// its segment `next`, `later` after `from` was fetched.
    fn switched(from: &MediaPlaylist, next: u64, to: &MediaPlaylist, later: Duration) -> u64 {
        let mut progress = Progress::new();
        let fetched = Instant::now();
        progress.next = Some(next);
        progress.switch(from, fetched, false);
        assert!(progress.new_section && progress.next.is_none());
        progress.start(to, fetched + later)
    }

    #[test]
    fn following_starts_at_the_live_start_then_goes_on_and_catches_up_with_the_window() {
        let window = playlist(6, 2.0);
        let mut progress = Progress::new();
        let now = Instant::now();
        assert_eq!(progress.start(&window, now), window.live_start());
        progress.next = Some(13);
        assert_eq!(progress.start(&window, now), 13);
        // Fallen behind the window: it starts at its first segment.
        progress.next = Some(4);
        assert_eq!(progress.start(&window, now), 10);
        assert_eq!(progress.next, Some(10));
    }

    #[test]
    fn a_switch_goes_on_at_the_same_time_however_the_variants_number_their_segments() {
        let old = numbered(100, 6, 2.0, "");
        // Segment 103 starts 6 s from the live edge: so does 503, and 13.
        assert_eq!(switched(&old, 103, &numbered(500, 6, 2.0, ""), Duration::ZERO), 503);
        assert_eq!(switched(&old, 103, &numbered(10, 6, 2.0, ""), Duration::ZERO), 13);
        // Fetched 2 s later, the new window has a segment more.
        assert_eq!(switched(&old, 103, &numbered(11, 6, 2.0, ""), Duration::from_secs(2)), 13);
        // All sent: the next one to come.
        assert_eq!(switched(&old, 106, &numbered(500, 6, 2.0, ""), Duration::ZERO), 506);
    }

    #[test]
    fn a_switch_neither_skips_nor_repeats_a_segment_published_around_it() {
        // Segment 15 was the last one, 16 is to come.
        let old = playlist(6, 2.0);
        // Published right after the old playlist was fetched: it is there.
        assert_eq!(switched(&old, 16, &numbered(11, 6, 2.0, ""), Duration::from_millis(50)), 16);
        // Almost a segment later, still not published: it is the next one.
        assert_eq!(switched(&old, 16, &playlist(6, 2.0), Duration::from_millis(1950)), 16);
        // A number the variants share by chance, a segment or more away.
        assert_eq!(switched(&old, 13, &numbered(12, 6, 2.0, ""), Duration::ZERO), 15);
    }

    #[test]
    fn a_switch_follows_the_program_date_time_and_the_start_of_ended_playlists() {
        // The new window is shorter and 3 s behind: only the dates tell.
        let old = numbered(100, 6, 2.0, "#EXT-X-PROGRAM-DATE-TIME:2026-11-21T10:00:00Z\n");
        let new = numbered(7, 4, 2.0, "#EXT-X-PROGRAM-DATE-TIME:2026-11-21T10:00:01Z\n");
        // 103 starts at 10:00:06; 9 at 10:00:05, 10 at 10:00:07: the first.
        assert_eq!(switched(&old, 103, &new, Duration::ZERO), 9);
        let ended = |first| numbered(first, 3, 2.0, "#EXT-X-ENDLIST\n");
        assert_eq!(switched(&ended(0), 1, &ended(500), Duration::from_secs(9)), 501);
    }

    #[test]
    fn a_section_starts_with_its_initialization_section_and_outlives_a_skipped_segment() {
        let text = "#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXT-X-MAP:URI=\"a.mp4\"\n#EXTINF:2,\n0.m4s\n#EXTINF:2,\n1.m4s\n\
                    #EXT-X-DISCONTINUITY\n#EXTINF:2,\n2.m4s\n#EXTINF:2,\n3.m4s\n#EXT-X-MAP:URI=\"b.mp4\"\n#EXTINF:2,\n4.m4s\n";
        let playlist = MediaPlaylist::parse(text, &Url::parse("http://lab.invalid/media.m3u8").unwrap()).unwrap();
        let mut progress = Progress::new();
        let opening = |progress: &Progress, i: usize| {
            let (section, init) = progress.opening(&playlist.segments[i]);
            (section, init.map(|url| url.path().to_string()))
        };
        assert_eq!(opening(&progress, 0), (Some(0), Some("/a.mp4".into())));
        progress.skip(&playlist.segments[0]);
        assert_eq!(opening(&progress, 1), (Some(0), Some("/a.mp4".into())), "nothing was sent yet");
        progress.sent(&playlist.segments[1]);
        assert_eq!(opening(&progress, 2), (Some(1), Some("/a.mp4".into())));
        progress.skip(&playlist.segments[2]);
        assert_eq!(opening(&progress, 3), (Some(1), Some("/a.mp4".into())), "the section starts one later");
        progress.sent(&playlist.segments[3]);
        assert_eq!(opening(&progress, 3), (None, None));
        assert_eq!(opening(&progress, 4), (Some(1), Some("/b.mp4".into())));
    }

    #[test]
    fn a_playlist_is_stuck_past_three_and_a_half_target_durations() {
        let window = playlist(6, 2.0);
        assert_eq!(stuck(&window, Duration::from_secs(7), Some(16)), None);
        let reason = stuck(&window, Duration::from_secs(8), Some(16)).unwrap();
        assert_eq!(reason, Stall { idle: Duration::from_secs(8), last: 15, expected: 16 });
        assert_eq!(reason.to_string(), "playlist still for 8 s (last segment 15, expected 16)");
    }

    #[test]
    fn reloads_follow_the_last_segment_or_half_the_target() {
        let short = playlist(6, 1.5);
        assert_eq!(reload_wait(&short, true), Duration::from_secs_f64(1.5));
        assert_eq!(reload_wait(&short, false), Duration::from_secs(1));
        let empty = playlist(6, 0.0);
        assert_eq!(reload_wait(&empty, true), Duration::from_secs(1));
    }
}
