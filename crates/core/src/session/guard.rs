//! The one rule over every loop of a viewing: once it has shown no new
//! picture for WITHOUT_PICTURE, since it started or since the last one, it
//! is stopped, whatever keeps it from showing one — every segment refused,
//! a playlist or a network that never answers, openings that fail one after
//! the other. Every loop of a viewing already ends at its stop flag, so
//! setting it ends them all. hls.js and Media3 end playback once a
//! segment's retries are spent; FFmpeg's hls.c skips failing segments for
//! ever. The margin lets a network come back after a short outage. The
//! viewing's thread wakes its guard as it ends (`unpark`), so that the
//! backend is free for the next viewing at once.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::stats::Shared;
use crate::log::log;

pub const WITHOUT_PICTURE: Duration = Duration::from_secs(30);
/// How often the guard looks.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// Watches the pictures `shared` records until `stop` is set, looking
/// again when unparked; sets it once none came for `limit`, and returns
/// whether it did.
pub fn guard(limit: Duration, stop: &AtomicBool, shared: &Shared) -> bool {
    let (mut last, mut since) = (shared.presented(), Instant::now());
    while !stop.load(Ordering::Relaxed) {
        std::thread::park_timeout(LOOK_EVERY);
        let now = shared.presented();
        if now != last {
            (last, since) = (now, Instant::now());
        } else if since.elapsed() >= limit {
            log!("viewing given up: no new picture for {} s", limit.as_secs());
            stop.store(true, Ordering::Relaxed);
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_viewing_without_pictures_is_stopped_at_the_limit() {
        let (stop, shared) = (AtomicBool::new(false), Shared::default());
        let started = Instant::now();
        assert!(guard(Duration::from_millis(300), &stop, &shared));
        assert!(stop.load(Ordering::Relaxed));
        assert!(started.elapsed() >= Duration::from_millis(300));
    }

    #[test]
    fn each_new_picture_starts_the_limit_again() {
        let (stop, shared) = (AtomicBool::new(false), Shared::default());
        let started = Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for at in 1..=5 {
                    std::thread::sleep(Duration::from_millis(150));
                    shared.playback.lock().unwrap().presented_ms = Some(at * 40);
                }
            });
            assert!(guard(Duration::from_millis(500), &stop, &shared));
        });
        // Five pictures 150 ms apart held it past its limit.
        assert!(started.elapsed() >= Duration::from_millis(750 + 500));
    }

    #[test]
    fn a_viewing_stopped_meanwhile_is_not_given_up() {
        let (stop, shared) = (AtomicBool::new(true), Shared::default());
        assert!(!guard(Duration::from_millis(300), &stop, &shared));
    }

    #[test]
    fn a_guard_woken_as_its_viewing_ends_ends_at_once() {
        let (stop, shared) = (AtomicBool::new(false), Shared::default());
        std::thread::scope(|scope| {
            let guard = scope.spawn(|| guard(WITHOUT_PICTURE, &stop, &shared));
            std::thread::sleep(Duration::from_millis(50));
            let ended = Instant::now();
            stop.store(true, Ordering::Relaxed);
            guard.thread().unpark();
            assert!(!guard.join().unwrap());
            assert!(ended.elapsed() < LOOK_EVERY / 2, "{:?}", ended.elapsed());
        });
    }
}
