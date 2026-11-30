//! Why a run gave no result, as an outcome of docs/architecture.md, with
//! the flow and the step it stopped at.

use crate::language::{Language, Localized, display_in_english};
use crate::net;
use crate::text;

/// Why a run gave no result, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub outcome: Outcome,
    /// The flow and the step: `resolvers.envelope.key`.
    pub at: String,
    pub cause: Cause,
}

/// The outcomes of docs/architecture.md a run can end on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    NetworkError,
    /// 401, 403 or 410: the server refused, the cause may be unknown.
    AccessDenied,
    RateLimited,
    /// The answers no longer fit the source: a field missing, a pattern
    /// without a match, a decryption that does not authenticate.
    SourceChanged,
    UnsupportedHost,
    NoSources,
    /// A limit of the engine reached.
    Limit,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cause {
    None,
    Network(net::Error),
    /// What went wrong, in English: technical, as the libraries say.
    Problem(String),
}

impl Failure {
    pub(super) fn changed(at: &str, detail: String) -> Self {
        Self { outcome: Outcome::SourceChanged, at: at.into(), cause: Cause::Problem(detail) }
    }

    pub(super) fn limit(at: &str, detail: String) -> Self {
        Self { outcome: Outcome::Limit, at: at.into(), cause: Cause::Problem(detail) }
    }

    pub(super) fn network(at: &str, error: net::Error) -> Self {
        let outcome = match error.status() {
            Some(401 | 403 | 410) => Outcome::AccessDenied,
            Some(429) => Outcome::RateLimited,
            _ => Outcome::NetworkError,
        };
        Self { outcome, at: at.into(), cause: Cause::Network(error) }
    }
}

impl Localized for Failure {
    fn text(&self, language: Language) -> String {
        let at = &self.at;
        let outcome = match self.outcome {
            Outcome::NetworkError => text!(language, "source-network-error", at = at),
            Outcome::AccessDenied => text!(language, "source-access-denied", at = at),
            Outcome::RateLimited => text!(language, "source-rate-limited", at = at),
            Outcome::SourceChanged => text!(language, "source-changed", at = at),
            Outcome::UnsupportedHost => text!(language, "source-unsupported-host", at = at),
            Outcome::NoSources => text!(language, "source-no-sources", at = at),
            Outcome::Limit => text!(language, "source-limit", at = at),
            Outcome::Cancelled => text!(language, "source-cancelled", at = at),
        };
        match &self.cause {
            Cause::None => outcome,
            Cause::Network(error) => format!("{outcome}: {}", error.text(language)),
            Cause::Problem(detail) => format!("{outcome}: {detail}"),
        }
    }
}

display_in_english!(Failure);
