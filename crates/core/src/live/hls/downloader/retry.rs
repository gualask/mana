//! The retries every download of a source goes through: network failures
//! counted against a patience, a refused token handed to the session.

use std::time::Duration;

use super::failure::Failures;
use super::{Downloader, Failure};
use crate::live::Interruption;
use crate::live::hls::download::Patience;
use crate::live::hls::stream::Stop;

const RETRY_DELAY: Duration = Duration::from_secs(1);

impl Downloader {
    /// Retries `attempt` on failure, up to `attempts` times if given; returns
    /// None when stopped or interrupted.
    pub(in crate::live::hls) fn retry<T>(
        &mut self,
        stop: &Stop,
        patience: Option<Patience>,
        mut attempt: impl FnMut(&mut Self) -> Result<T, Failure>,
    ) -> Result<Option<T>, Failure> {
        let mut failures = Failures::new(patience, self.label);
        loop {
            if stop.is_set() {
                return Ok(None);
            }
            match attempt(self) {
                Ok(value) => {
                    failures.recovered();
                    return Ok(Some(value));
                }
                Err(Failure::Unsupported(error)) => return Err(Failure::Unsupported(error)),
                // A token refused (expired, as RaiPlay's after 24 h): only a
                // new resolution of the source gives new URLs.
                Err(Failure::Refused(error)) if stop.retunes => {
                    stop.interrupt(Interruption::Refused(error));
                    return Ok(None);
                }
                // While resolving, the session decides whether to resolve
                // again.
                Err(Failure::Refused(error)) => return Err(Failure::Refused(error)),
                Err(failure) => {
                    failures.count(failure.cause())?;
                    std::thread::sleep(RETRY_DELAY);
                }
            }
        }
    }
}
