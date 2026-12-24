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
use crate::live::hls::playlist::MediaPlaylist;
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
        while let Some((segment, count)) = progress.replacement(playlist, fetched_at, sender.waiting()) {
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
            if sender.replace(count, Piece { section, bytes }) {
                log!("hls: segment {} in place of {count} waiting", segment.sequence);
                progress.sent(segment, sender.waiting());
                return;
            }
        }
    }
}
