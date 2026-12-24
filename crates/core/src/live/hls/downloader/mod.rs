//! Following one playlist on its own thread: reloads, the segments not sent
//! yet with their sections and initialization sections, the switches to
//! another variant as the bandwidth changes or the viewer asks (asked.rs),
//! the stuck playlist that asks for the opening to be opened again, and the
//! retries every download of a source goes through.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use url::Url;

use super::download::Patience;
use super::ladder::Ladder;
use super::playlist::{MediaPlaylist, Segment, text};
use super::position::Position;
use super::progress::{Progress, reload_wait, stuck};
use super::segment::{self, Segments};
use super::stop::{POLL, Stop};
use super::stream::{Gone, Piece, Sender};
use crate::live::Interruption;
use crate::live::playable::SegmentUrl;
use crate::log::log;
use crate::net::{self, Client};
pub(super) use failure::Failure;

mod asked;
mod failure;
mod retry;

/// Attempts on one segment before it is skipped; playlists are retried for
/// as long as playback lasts, as a TV keeps trying a lost channel, until
/// the viewing's guard gives it up (session/guard.rs).
const SEGMENT_PATIENCE: Patience = Patience { attempts: 3, within: Duration::MAX };

/// A media playlist and when its download started.
pub(super) struct Fetched {
    pub(super) playlist: MediaPlaylist,
    pub(super) at: Instant,
}

pub(super) struct Downloader {
    client: Client,
    segments: Segments,
    /// What the log calls its failures: `hls`, `ts` or the source.
    label: &'static str,
    /// The variants to switch between, when following a master playlist's
    /// video.
    ladder: Option<Arc<Mutex<Ladder>>>,
    /// Where to download each media segment, when not where it is listed.
    segment_url: Option<SegmentUrl>,
}

impl Downloader {
    pub(super) fn new(client: Client, label: &'static str) -> Self {
        Self { client, segments: Segments::default(), label, ladder: None, segment_url: None }
    }

    /// Follows the variant `ladder` chooses, measuring its segments.
    pub(super) fn switching(self, ladder: Arc<Mutex<Ladder>>) -> Self {
        Self { ladder: Some(ladder), ..self }
    }

    /// Downloads each media segment where `segment_url` says.
    pub(super) fn rewriting(self, segment_url: SegmentUrl) -> Self {
        Self { segment_url: Some(segment_url), ..self }
    }

    /// Follows `playlist_url`, starting from its `first` download when
    /// there is one, or, switching, the variant the ladder chooses: the new
    /// variant's playlist goes on from the same point in time (Progress).
    pub(super) fn run(
        &mut self,
        playlist_url: &Url,
        mut first: Option<Fetched>,
        sender: &Sender,
        stop: &Stop,
    ) -> Result<(), Failure> {
        let mut progress = Progress::new();
        let mut playlist_url = playlist_url.clone();
        let mut previous: Option<Fetched> = None;
        loop {
            let Some((fetched, switched)) = self.next_playlist(&playlist_url, first.take(), stop)? else { return Ok(()) };
            if let Some(last) = previous.take() && switched.is_some() {
                progress.switch(&last.playlist, last.at, false);
            }
            if let Some(next) = switched {
                playlist_url = next;
            }
            let Fetched { playlist, at: fetched_at } = &fetched;
            let Some(sent) = self.send_new(playlist, *fetched_at, &mut progress, sender, stop)? else { return Ok(()) };
            if let Some(variant) = sent.switch {
                playlist_url = variant;
                continue;
            }
            if !sent.cut && !self.should_reload(playlist, *fetched_at, sent.added, &progress, stop) {
                return Ok(());
            }
            previous = Some(fetched);
        }
    }

    /// Return the playlist and its new URL if retries switched variants.
    fn next_playlist(&mut self, url: &Url, first: Option<Fetched>, stop: &Stop) -> Result<Option<(Fetched, Option<Url>)>, Failure> {
        if let Some(fetched) = first {
            return Ok(Some((fetched, None)));
        }
        let mut failures = 0;
        let mut switched = None;
        let fetched = self.retry(stop, None, |d| {
            let at = Instant::now();
            if failures > 0 && let Some(ladder) = &d.ladder
                && let Some(next) = ladder.lock().unwrap().retry_playlist(failures, at)
            {
                switched = (next != *url).then_some(next);
                failures = 0;
            }
            failures += 1;
            d.media_playlist(switched.as_ref().unwrap_or(url)).map(|playlist| Fetched { playlist, at })
        })?;
        Ok(fetched.map(|playlist| (playlist, switched)))
    }

    /// Sends the segments of `playlist`, fetched at `fetched_at`, not sent
    /// yet, up to a switch to another variant; the quality the viewer asked
    /// for comes first, and cuts it short when asked for meanwhile. None
    /// once the demuxer is gone or the opening stopped.
    fn send_new(
        &mut self,
        playlist: &MediaPlaylist,
        fetched_at: Instant,
        progress: &mut Progress,
        sender: &Sender,
        stop: &Stop,
    ) -> Result<Option<Batch>, Failure> {
        if self.is_asked() && let Some(variant) = self.answer(playlist, fetched_at, progress) {
            return Ok(Some(Batch { switch: Some(variant), ..Batch::default() }));
        }
        self.replace_waiting(playlist, fetched_at, progress, sender);
        let from = progress.start(playlist, fetched_at);
        let mut batch = Batch::default();
        for segment in playlist.segments.iter().filter(|s| s.sequence >= from) {
            if self.is_asked() {
                batch.cut = true;
                break;
            }
            if let Some(variant) = self.ladder.as_ref().and_then(|ladder| ladder.lock().unwrap().choose(Instant::now())) {
                progress.switch(playlist, fetched_at, false);
                batch.switch = Some(variant);
                break;
            }
            let position = Position::of(playlist, segment.sequence, fetched_at);
            match self.send(segment, position, progress, sender, stop)? {
                Sent::Segment => batch.added = true,
                Sent::Skipped => {}
                Sent::Cut => {
                    batch.cut = true;
                    break;
                }
                Sent::Gone => return Ok(None),
            }
        }
        if batch.added {
            progress.progressed = Instant::now();
        }
        Ok(Some(batch))
    }

    /// Sends one segment, which starts at `position`, with what goes ahead
    /// of it.
    fn send(&mut self, segment: &Segment, position: Position, progress: &mut Progress, sender: &Sender, stop: &Stop) -> Result<Sent, Failure> {
        let (section, init) = progress.opening(segment);
        let Some(init) = self.retry(stop, None, |d| d.fetch_init(init))? else { return Ok(Sent::Gone) };
        let started = Instant::now();
        // Once per segment: its retries go to the same URL.
        let url = self.url_of(segment);
        let data = match self.retry(stop, Some(SEGMENT_PATIENCE), |d| d.fetch(segment, &url)) {
            Ok(Some(data)) => data,
            Ok(None) => return Ok(Sent::Gone),
            // Even one this client cannot read: the next may be fine.
            Err(error) => {
                log!("hls: segment {} skipped: {}", segment.sequence, error.cause());
                progress.skip(segment);
                return Ok(Sent::Skipped);
            }
        };
        // The opening waits for the whole first segment: what a slow start
        // spends, on a slow network, goes there.
        if !progress.sent_segment {
            log!("{}: first segment, {} KB in {} ms", self.label, data.len() / 1024, started.elapsed().as_millis());
        }
        let piece = Piece { section, bytes: joined(init, data), position: Some(position) };
        match sender.send_unless(piece, || self.is_asked()) {
            Ok(true) => {}
            Ok(false) => return Ok(Sent::Cut),
            Err(Gone) => return Ok(Sent::Gone),
        }
        progress.sent(segment);
        Ok(Sent::Segment)
    }

    pub(super) fn client(&self) -> &Client {
        &self.client
    }
}

impl Downloader {
    fn media_playlist(&mut self, url: &Url) -> Result<MediaPlaylist, Failure> {
        let (served, body) = self.client.get_with_final_url(url, net::MAX_TEXT_BYTES)?;
        Ok(MediaPlaylist::parse(&text(body)?, &served)?)
    }

    /// The initialization section at `init`; nothing when there is none.
    fn fetch_init(&self, init: Option<&Url>) -> Result<Vec<u8>, Failure> {
        Ok(init.map(|init| self.client.get(init, segment::MAX_BYTES)).transpose()?.unwrap_or_default())
    }

    /// Where to download `segment`.
    fn url_of(&self, segment: &Segment) -> Url {
        self.segment_url.as_ref().and_then(|rewrite| rewrite.rewrite(&segment.url)).unwrap_or_else(|| segment.url.clone())
    }

    /// Downloads one segment from `url`, measuring the bandwidth for the
    /// ladder.
    fn fetch(&mut self, segment: &Segment, url: &Url) -> Result<Vec<u8>, Failure> {
        let started = Instant::now();
        let data = self.segments.fetch(&self.client, segment, url)?;
        if let Some(ladder) = &self.ladder {
            ladder.lock().unwrap().measure(data.len(), started.elapsed());
        }
        Ok(data)
    }

    fn should_reload(&self, playlist: &MediaPlaylist, at: Instant, added: bool, progress: &Progress, stop: &Stop) -> bool {
        if playlist.ended {
            return false;
        }
        if !added && stop.retunes && let Some(reason) = stuck(playlist, progress.progressed.elapsed(), progress.next) {
            stop.interrupt(Interruption::Stuck(reason));
            return false;
        }
        self.wait_unless_stopped(stop, at, reload_wait(playlist, added))
    }

    /// Waits until `wait` has passed since `since`, or the viewer asks for
    /// another quality; false when stopped first.
    fn wait_unless_stopped(&self, stop: &Stop, since: Instant, wait: Duration) -> bool {
        while since.elapsed() < wait && !self.is_asked() {
            if stop.is_set() {
                return false;
            }
            std::thread::sleep(POLL);
        }
        true
    }
}

/// `data` after its initialization section, if any.
fn joined(init: Vec<u8>, data: Vec<u8>) -> Vec<u8> {
    if init.is_empty() { data } else { [init, data].concat() }
}

/// What one pass over a playlist did.
#[derive(Default)]
struct Batch {
    /// Whether a new segment was sent.
    added: bool,
    /// The variant to go on with, chosen before the next segment.
    switch: Option<Url>,
    /// Whether the viewer asked for another quality before its end: the
    /// playlist is loaded again at once, to switch from a fresh one.
    cut: bool,
}

/// How sending one segment ended.
enum Sent {
    Segment,
    /// It could not be read, and the next one follows.
    Skipped,
    /// The viewer asked for another quality while it waited for room.
    Cut,
    /// The demuxer is gone or the opening stopped.
    Gone,
}
