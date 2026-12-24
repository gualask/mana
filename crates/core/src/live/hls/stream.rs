//! The bytes of one media playlist, or of a continuous stream, on their way
//! from its downloader thread to the demuxer: a bounded queue cut into
//! sections, whose last pieces the downloader can still replace, and the
//! stop that ends one opening of a source.

use std::collections::VecDeque;
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use super::position::Position;
use crate::live::Interruption;
use crate::playback::Input;

/// How often a thread waiting on the queue or on a delay checks the stop.
pub(super) const POLL: Duration = Duration::from_millis(100);

/// What the downloader queues for the demuxer, which takes it whole: a
/// segment, after its initialization section when it needs one.
pub(super) struct Piece {
    /// The discontinuity sequence number of the section it starts, when it
    /// starts one: that ends the section being read, if any.
    pub(super) section: Option<u64>,
    pub(super) bytes: Vec<u8>,
    /// Where its segment starts, for one of another variant to take its
    /// place; none in a continuous stream.
    pub(super) position: Option<Position>,
}

/// Stops the threads of one opening of a source: when the viewing stops, or
/// when this opening is interrupted and the session drops it.
#[derive(Clone)]
pub struct Stop {
    viewing: Arc<AtomicBool>,
    source: Arc<AtomicBool>,
    /// Why this opening interrupted itself, if it did.
    interruption: Arc<Mutex<Option<Interruption>>>,
    /// Whether a stuck playlist or a refused token ends this opening; while
    /// resolving the source, a refused token is the resolution's error.
    pub(super) retunes: bool,
}

impl Stop {
    /// For an opening of a source, which a stuck playlist or a refused token ends.
    pub fn new(viewing: &Arc<AtomicBool>) -> Self {
        Self {
            viewing: viewing.clone(),
            source: Arc::new(AtomicBool::new(false)),
            interruption: Arc::new(Mutex::new(None)),
            retunes: true,
        }
    }

    /// For resolving a source, which retries network errors until it
    /// succeeds or is stopped, and gives up on a refused token.
    pub fn resolving(viewing: &Arc<AtomicBool>) -> Self {
        Self { retunes: false, ..Self::new(viewing) }
    }

    pub fn set(&self) {
        self.source.store(true, Ordering::Relaxed);
    }

    /// Why this opening stopped itself, if it did. Stopping right away
    /// also unblocks a demuxer waiting on the other stream.
    pub fn interruption(&self) -> Option<Interruption> {
        self.interruption.lock().unwrap().clone()
    }

    /// Records the first interruption and stops the opening.
    pub(super) fn interrupt(&self, interruption: Interruption) {
        self.interruption.lock().unwrap().get_or_insert(interruption);
        self.set();
    }

    pub(super) fn is_set(&self) -> bool {
        self.viewing.load(Ordering::Relaxed) || self.source.load(Ordering::Relaxed)
    }
}

/// A queue of at most `pieces` pieces and, past the first, `bytes` bytes
/// waiting for the demuxer, ended by `stop`: the downloader's side and the
/// demuxer's.
pub(super) fn queue(pieces: usize, bytes: usize, stop: Stop) -> (Sender, HlsStream) {
    let queue = Arc::new(Queue { waiting: Mutex::default(), changed: Condvar::new(), max_pieces: pieces, max_bytes: bytes });
    let stream = HlsStream {
        queue: queue.clone(),
        current: Vec::new(),
        position: 0,
        read_any: false,
        sequence: 0,
        next: None,
        stop: stop.clone(),
    };
    (Sender { queue, stop }, stream)
}

/// What waits for the demuxer, shared by the two sides: once one is gone,
/// the other holds it alone.
struct Queue {
    waiting: Mutex<VecDeque<Piece>>,
    /// Told whenever a piece is queued or taken.
    changed: Condvar,
    max_pieces: usize,
    max_bytes: usize,
}

impl Queue {
    /// Whether `len` more bytes fit beside `waiting`: past the bound in
    /// bytes, only when nothing waits.
    fn has_room(&self, waiting: &VecDeque<Piece>, len: usize) -> bool {
        let bytes: usize = waiting.iter().map(|piece| piece.bytes.len()).sum();
        waiting.len() < self.max_pieces && (bytes == 0 || bytes + len <= self.max_bytes)
    }

    /// Takes the first piece, waiting for one up to `timeout`.
    fn take(&self, timeout: Duration) -> Option<Piece> {
        let mut waiting = self.waiting.lock().unwrap();
        if waiting.is_empty() {
            waiting = self.changed.wait_timeout(waiting, timeout).unwrap().0;
        }
        let piece = waiting.pop_front()?;
        self.changed.notify_all();
        Some(piece)
    }
}

/// The downloader's side of the queue.
pub(super) struct Sender {
    queue: Arc<Queue>,
    stop: Stop,
}

/// The demuxer is gone, or the opening stopped.
#[derive(Debug)]
pub(super) struct Gone;

impl Sender {
    /// Queues `piece` once the queue has room for it: a piece heavier than
    /// the bound in bytes goes alone, when nothing else waits.
    pub(super) fn send(&self, piece: Piece) -> Result<(), Gone> {
        self.send_unless(piece, || false).map(drop)
    }

    /// Queues `piece` as `send` does, or drops it once `unless` comes true
    /// while it waits for room: whether it was queued.
    pub(super) fn send_unless(&self, piece: Piece, unless: impl Fn() -> bool) -> Result<bool, Gone> {
        loop {
            if self.stop.is_set() || Arc::strong_count(&self.queue) == 1 {
                return Err(Gone);
            }
            let mut waiting = self.queue.waiting.lock().unwrap();
            if self.queue.has_room(&waiting, piece.bytes.len()) {
                waiting.push_back(piece);
                self.queue.changed.notify_all();
                return Ok(true);
            }
            drop(self.queue.changed.wait_timeout(waiting, POLL));
            if unless() {
                return Ok(false);
            }
        }
    }

    /// Where each piece that waits for the demuxer starts, the first one
    /// first.
    pub(super) fn waiting(&self) -> Vec<Option<Position>> {
        self.queue.waiting.lock().unwrap().iter().map(|piece| piece.position.clone()).collect()
    }

    /// Puts `piece` in place of the last `count` pieces queued, unless the
    /// demuxer took one of them meanwhile: whether it did.
    pub(super) fn replace(&self, count: usize, piece: Piece) -> bool {
        let mut waiting = self.queue.waiting.lock().unwrap();
        let Some(kept) = waiting.len().checked_sub(count) else { return false };
        waiting.truncate(kept);
        waiting.push_back(piece);
        self.queue.changed.notify_all();
        true
    }
}

/// The demuxer's side of the queue. Reading blocks until a segment arrives;
/// the end of a section, of the stream or of the downloader reads as end of
/// file, and `next_section` tells them apart.
pub struct HlsStream {
    queue: Arc<Queue>,
    current: Vec<u8>,
    position: usize,
    /// Whether any byte was read: a section before that starts the stream.
    read_any: bool,
    /// Discontinuity sequence number of the section being read.
    sequence: u64,
    /// At the end of a section, the piece that starts the next one: reads
    /// stay at end of file until `next_section`, so the old demuxer cannot
    /// read into the new section.
    next: Option<Piece>,
    stop: Stop,
}

impl Input for HlsStream {
    /// False at the end of the stream.
    fn next_section(&mut self) -> bool {
        let Some(next) = self.next.take() else { return false };
        self.start(next);
        true
    }

    /// The playlists of one variant number their discontinuities alike
    /// (RFC 8216 §6.2.2).
    fn discontinuity_sequence(&self) -> u64 {
        self.sequence
    }
}

impl Read for HlsStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if !self.wait_for_bytes()? {
            return Ok(0);
        }
        let count = buf.len().min(self.current.len() - self.position);
        buf[..count].copy_from_slice(&self.current[self.position..self.position + count]);
        self.position += count;
        self.read_any = true;
        Ok(count)
    }
}

impl HlsStream {
    /// Waits until bytes of the section being read are at hand; false at
    /// the end of the section or of the stream.
    fn wait_for_bytes(&mut self) -> std::io::Result<bool> {
        while self.position == self.current.len() {
            if self.next.is_some() {
                return Ok(false);
            }
            if self.stop.is_set() {
                return Err(std::io::Error::other("stopped"));
            }
            // Asked before taking a piece: a downloader gone by then queues
            // no other.
            let ended = Arc::strong_count(&self.queue) == 1;
            match self.queue.take(if ended { Duration::ZERO } else { POLL }) {
                Some(piece) if piece.section.is_some() && self.read_any => self.next = Some(piece),
                Some(piece) => self.start(piece),
                None if ended => return Ok(false),
                None => {}
            }
        }
        Ok(true)
    }

    /// Reads `piece` from now on.
    fn start(&mut self, piece: Piece) {
        self.sequence = piece.section.unwrap_or(self.sequence);
        (self.current, self.position) = (piece.bytes, 0);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;

    fn stop() -> Stop {
        Stop::new(&Arc::new(AtomicBool::new(false)))
    }

    fn piece(section: Option<u64>, bytes: &[u8]) -> Piece {
        Piece { section, bytes: bytes.to_vec(), position: None }
    }

    #[test]
    fn stream_reads_each_section_to_its_end() {
        let (sender, mut stream) = queue(4, 1024, stop());
        // The second one starts with its bytes, the first one ahead of them.
        for piece in [piece(Some(7), b""), piece(None, b"ab"), piece(Some(8), b"c"), piece(None, b"d")] {
            sender.send(piece).unwrap();
        }
        drop(sender);
        let mut first = Vec::new();
        stream.read_to_end(&mut first).unwrap();
        assert_eq!(first, b"ab");
        assert_eq!(stream.discontinuity_sequence(), 7);
        assert_eq!(stream.read(&mut [0; 4]).unwrap(), 0); // the old demuxer reads no further
        assert!(stream.next_section());
        assert_eq!(stream.discontinuity_sequence(), 8);
        let mut second = Vec::new();
        stream.read_to_end(&mut second).unwrap();
        assert_eq!(second, b"cd");
        assert!(!stream.next_section()); // the end of the stream
    }

    #[test]
    fn the_last_pieces_give_way_to_another_unless_the_demuxer_took_one() {
        let (sender, mut stream) = queue(4, 1024, stop());
        for piece in [piece(Some(7), b"ab"), piece(None, b"cd"), piece(None, b"ef")] {
            sender.send(piece).unwrap();
        }
        assert_eq!(stream.read(&mut [0; 1]).unwrap(), 1);
        assert!(!sender.replace(3, piece(Some(7), b"AB")), "the first one is being read");
        assert_eq!(sender.waiting().len(), 2);
        assert!(sender.replace(2, piece(Some(7), b"CD")));
        assert_eq!(sender.waiting().len(), 1);
        drop(sender);
        let mut read = Vec::new();
        stream.read_to_end(&mut read).unwrap();
        assert_eq!(read, b"b");
        assert!(stream.next_section());
        read.clear();
        stream.read_to_end(&mut read).unwrap();
        assert_eq!(read, b"CD");
    }

    #[test]
    fn a_piece_waiting_for_room_can_be_given_up() {
        let (sender, stream) = queue(1, 1024, stop());
        sender.send(piece(None, b"ab")).unwrap();
        assert!(!sender.send_unless(piece(None, b"cd"), || true).unwrap());
        assert_eq!(sender.waiting().len(), 1);
        drop(stream);
        assert!(sender.send_unless(piece(None, b"cd"), || true).is_err(), "the demuxer is gone");
    }

    /// Steps of a downloader sending `pieces`, counted as each is queued.
    fn send_counting(sender: Sender, pieces: Vec<&'static [u8]>) -> (Arc<AtomicUsize>, std::thread::JoinHandle<bool>) {
        let sent = Arc::new(AtomicUsize::new(0));
        let counter = sent.clone();
        let thread = std::thread::spawn(move || {
            pieces.into_iter().all(|bytes| {
                let queued = sender.send(piece(None, bytes)).is_ok();
                counter.fetch_add(usize::from(queued), Ordering::SeqCst);
                queued
            })
        });
        (sent, thread)
    }

    fn wait_for(sent: &AtomicUsize, count: usize) {
        while sent.load(Ordering::SeqCst) < count {
            std::thread::yield_now();
        }
    }

    #[test]
    fn bytes_past_the_bound_wait_for_the_demuxer() {
        let (sender, mut stream) = queue(8, 4, stop());
        // Heavier than the bound, it goes alone; the next one waits for it to be taken.
        let (sent, thread) = send_counting(sender, vec![b"abcdef", b"gh"]);
        wait_for(&sent, 1);
        std::thread::sleep(3 * POLL);
        assert_eq!(sent.load(Ordering::SeqCst), 1, "the second piece waits while the first is queued");
        let mut read = Vec::new();
        stream.read_to_end(&mut read).unwrap();
        assert!(thread.join().unwrap());
        assert_eq!(read, b"abcdefgh");
    }

    #[test]
    fn pieces_within_the_bound_queue_together() {
        let (sender, _stream) = queue(8, 4, stop());
        let (sent, thread) = send_counting(sender, vec![b"ab", b"cd"]);
        assert!(thread.join().unwrap());
        assert_eq!(sent.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_waiting_downloader_ends_when_the_demuxer_is_gone() {
        let (sender, stream) = queue(8, 4, stop());
        let (sent, thread) = send_counting(sender, vec![b"abcd", b"ef"]);
        wait_for(&sent, 1);
        drop(stream);
        assert!(!thread.join().unwrap(), "the second piece is not queued");
        assert_eq!(sent.load(Ordering::SeqCst), 1);
    }
}
