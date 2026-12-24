//! A quality the viewer asks for, which takes the place of the segments
//! that wait for the demuxer too: up to three, half a minute of a channel,
//! would be watched first otherwise. As with hls.js's `nextLevel`, the
//! segment being read goes on, so that the picture never stops, and the
//! first one after it that can still be replaced in time starts the new
//! variant. hls.js drops its buffer from where it expects the download to
//! be over; here each segment is downloaded before those it replaces are
//! dropped, and one that comes late is tried for the next place.

use std::time::Instant;

use url::Url;

use super::{Downloader, joined};
use crate::live::hls::playlist::{MediaPlaylist, Segment};
use crate::live::hls::position::Position;
use crate::live::hls::progress::Progress;
use crate::live::hls::stream::{Piece, Sender};
use crate::log::log;

impl Downloader {
    /// Whether the viewer asked for another quality, not answered yet.
    pub(super) fn is_asked(&self) -> bool {
        self.ladder.as_ref().is_some_and(|ladder| ladder.lock().unwrap().is_asked())
    }

    /// Leaves `playlist`, fetched at `fetched_at`, for the variant of the
    /// quality the viewer asked for, when it is another one; its URL.
    pub(super) fn answer(&self, playlist: &MediaPlaylist, fetched_at: Instant, progress: &mut Progress) -> Option<Url> {
        let (variant, replaces) = self.ladder.as_ref()?.lock().unwrap().answer(Instant::now())?;
        progress.switch(playlist, fetched_at, replaces);
        Some(variant)
    }

    /// Puts a segment of `playlist`, fetched at `fetched_at`, in place of
    /// those that wait for the demuxer, when the switch to it asked so. One
    /// that fails is not tried again: what waits is watched as it is, and
    /// `playlist` goes on after it.
    pub(super) fn replace_waiting(&mut self, playlist: &MediaPlaylist, fetched_at: Instant, progress: &mut Progress, sender: &Sender) {
        if !std::mem::take(&mut progress.replaces) {
            return;
        }
        while let Some((segment, count)) = first_place(&sender.waiting(), playlist, fetched_at) {
            let (section, init) = progress.opening(segment);
            let url = self.url_of(segment);
            let downloaded = self.fetch_init(init).and_then(|init| Ok(joined(init, self.fetch(segment, &url)?)));
            let bytes = match downloaded {
                Ok(bytes) => bytes,
                Err(error) => {
                    log!("hls: segment {} not put in place of those waiting: {}", segment.sequence, error.cause());
                    return;
                }
            };
            let position = Some(Position::of(playlist, segment.sequence, fetched_at));
            if sender.replace(count, Piece { section, bytes, position }) {
                log!("hls: segment {} in place of {count} waiting", segment.sequence);
                progress.sent(segment);
                return;
            }
        }
    }
}

/// The segment of `playlist`, fetched at `fetched_at`, that can take the
/// place of the first pieces `waiting`, and how many it replaces: from the
/// first one it has a segment for to the last.
fn first_place<'a>(waiting: &[Option<Position>], playlist: &'a MediaPlaylist, fetched_at: Instant) -> Option<(&'a Segment, usize)> {
    let counts = (1..=waiting.len()).rev();
    waiting.iter().zip(counts).find_map(|(position, count)| Some((position.as_ref()?.replacement(playlist, fetched_at)?, count)))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::live::hls::progress::tests::numbered;

    /// Where the last `count` segments of `playlist`, fetched `at`, start,
    /// as they wait for the demuxer.
    fn waiting(playlist: &MediaPlaylist, count: usize, at: Instant) -> Vec<Option<Position>> {
        let last = &playlist.segments[playlist.segments.len() - count..];
        last.iter().map(|segment| Some(Position::of(playlist, segment.sequence, at))).collect()
    }

    #[test]
    fn a_variant_takes_the_place_of_the_segments_that_wait_from_the_first_it_can() {
        let at = Instant::now();
        let place = |waiting: &[Option<Position>], new: &MediaPlaylist| first_place(waiting, new, at).map(|(segment, count)| (segment.sequence, count));
        // 103, 104 and 105 wait, until the demuxer takes them.
        let old = waiting(&numbered(100, 6, 2.0, ""), 3, at);
        let new = numbered(500, 6, 2.0, "");
        assert_eq!(place(&old, &new), Some((503, 3)));
        assert_eq!(place(&old[1..], &new), Some((504, 2)));
        assert_eq!(place(&[], &new), None);
        // The new variant no longer lists the first.
        assert_eq!(place(&old, &numbered(504, 2, 2.0, "")), Some((504, 2)));
        // It does not list the last yet, as the dates tell.
        let dated = |first, count| numbered(first, count, 2.0, "#EXT-X-PROGRAM-DATE-TIME:2026-11-21T10:00:00Z\n");
        let old = waiting(&dated(100, 6), 2, at);
        assert_eq!(place(&old, &dated(500, 5)), Some((504, 2)));
        assert_eq!(place(&old[1..], &dated(500, 5)), None);
    }

    #[test]
    fn what_waits_gives_way_also_when_it_comes_from_two_variants() {
        // 104, the last one then, waits, and so does 15, a segment later:
        // the bandwidth changed the variant, and each numbers its own way.
        let at = Instant::now();
        let later = at + Duration::from_secs(2);
        let waiting = [waiting(&numbered(100, 5, 2.0, ""), 1, at), waiting(&numbered(10, 6, 2.0, ""), 1, later)].concat();
        let new = numbered(500, 7, 2.0, "");
        let (segment, count) = first_place(&waiting, &new, later).unwrap();
        assert_eq!((segment.sequence, count), (505, 2));
    }
}
