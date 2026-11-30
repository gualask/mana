//! Why a list, or one of its channels, cannot be used: the messages name
//! the keys of the format.

use super::key;
use crate::language::{Language, Localized, display_in_english};
use crate::source;
use crate::text;

/// Why a list was refused as a whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Not TOML: the line, when the parser gives one, and what it says.
    NotToml { line: Option<usize>, message: String },
    /// The Italian keys of the first versions, `canali` at the root.
    ItalianKeys,
}

impl Localized for Error {
    fn text(&self, language: Language) -> String {
        match self {
            Self::NotToml { line: Some(line), message } => text!(language, "list-not-toml-at-line", line = line, message = message),
            Self::NotToml { line: None, message } => text!(language, "list-not-toml", message = message),
            Self::ItalianKeys => {
                text!(language, "list-italian-keys", channels = key::CHANNELS, italian = key::ITALIAN_CHANNELS)
            }
        }
    }
}

/// Why a channel cannot be played.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChannelError {
    /// The list gives no stream for it, as an M3U entry without a URL or a
    /// made-up channel.
    NoStream,
    NoName,
    /// A field that is not a text.
    NotText(String),
    /// A `url` that does not parse, as the url crate says.
    BadUrl(String),
    BothUrlAndSource,
    NeitherUrlNorSource,
    /// A source the list does not define.
    UnknownSource(String),
    /// A source that does not keep the contract, as its checks say.
    BrokenSource { name: String, error: source::Error },
    /// Headers on a channel with a source: they are the source's to give.
    HeaderWithSource,
    /// A header that is not a text.
    HeaderNotText(String),
    HeaderNotTable,
}

impl Localized for ChannelError {
    fn text(&self, language: Language) -> String {
        match self {
            Self::NoStream => text!(language, "channel-no-stream"),
            Self::NoName => text!(language, "channel-no-name", key = key::NAME),
            Self::NotText(key) => text!(language, "channel-not-text", key = key),
            Self::BadUrl(detail) => text!(language, "channel-bad-url", key = key::URL, detail = detail),
            Self::BothUrlAndSource => text!(language, "channel-url-and-source", url = key::URL, source = key::SOURCE),
            Self::NeitherUrlNorSource => text!(language, "channel-no-url-or-source", url = key::URL, source = key::SOURCE),
            Self::UnknownSource(name) => text!(language, "channel-unknown-source", name = name),
            Self::BrokenSource { name, error } => text!(language, "channel-source", name = name, problem = error.text(language)),
            Self::HeaderWithSource => text!(language, "channel-header-with-source", key = key::HEADER),
            Self::HeaderNotText(name) => text!(language, "channel-header-not-text", name = name),
            Self::HeaderNotTable => text!(language, "channel-header-not-table", key = key::HEADER),
        }
    }
}

display_in_english!(Error, ChannelError);
