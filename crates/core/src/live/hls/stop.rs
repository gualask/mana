//! The stop that ends one opening of a source: every thread of it asks for
//! it while it waits.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::live::Interruption;

/// How often a thread waiting on the queue or on a delay checks the stop.
pub(super) const POLL: Duration = Duration::from_millis(100);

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
