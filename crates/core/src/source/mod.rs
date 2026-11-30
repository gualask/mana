//! A source: how a provider's channels or events are listed (`catalogue`),
//! what streams an item offers (`sources`) and how a stream is resolved to
//! the media to play (`resolve`), written as data with the steps of a fixed
//! vocabulary (operation.rs). The contract is in docs/configuration.md.
//!
//! This module reads a source file (reading.rs) and checks it before it can
//! be used (validate.rs); run/ runs its steps. A file is read into the data
//! model TOML and JSON share, so both give the same `Source`.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;

pub mod date;
mod error;
mod operation;
mod reading;
pub mod run;
mod template;
mod validate;

pub use error::{Ending, Error};
pub use operation::{Alphabet, Field, Headers, Kind, Mapping, Method, Mode, Operation};
use reading::{Fields, read};
pub use template::{Part, Reference, Segment, Template};

/// A source file, checked.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub id: String,
    pub name: String,
    /// Named header sets, used by the steps and the streams by name.
    pub headers: BTreeMap<String, BTreeMap<String, String>>,
    pub catalogue: Option<Catalogue>,
    /// From an item to the candidates it offers; without it, the item is
    /// its only candidate.
    pub sources: Option<Flow>,
    pub resolve: Resolve,
    /// Resolvers chosen by the routes of `resolve`.
    pub resolvers: BTreeMap<String, Flow>,
    /// Steps shared by several flows, run with `call`.
    pub recipes: BTreeMap<String, Recipe>,
    /// From the URL of a media segment, as its playlist lists it, to the
    /// URL to download it at; without the network.
    pub segment: Option<Flow>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Catalogue {
    /// Items written in the file.
    Items(Vec<Item>),
    Steps(Flow),
}

/// A channel or an event: `id` and `title`, then the fields the next flows
/// read, all text.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub fields: BTreeMap<String, String>,
}

impl Item {
    /// When the event starts, in seconds since 1970: its `starts_at`, an
    /// instant as the `date` operation gives it; None for a channel, or a
    /// field that is not one.
    pub fn starts_at(&self) -> Option<i64> {
        self.fields.get("starts_at").and_then(|at| date::instant(at))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Resolve {
    Steps(Flow),
    /// Tried in order on the candidate; the first that matches chooses.
    Routes(Vec<Route>),
}

/// Ordered steps; the last one gives the flow's result.
#[derive(Clone, Debug, PartialEq)]
pub struct Flow {
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub id: String,
    pub operation: Operation,
}

/// A flow run with `call`, given the inputs it names.
#[derive(Clone, Debug, PartialEq)]
pub struct Recipe {
    pub inputs: Vec<String>,
    pub flow: Flow,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub when: When,
    pub to: Use,
}

/// What a candidate must have for a route to choose it: its `type` field,
/// and the host and the path of its `url`, compared exactly.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct When {
    pub kind: Option<String>,
    pub host: Option<String>,
    pub path: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Use {
    /// The candidate's `url` is already the media.
    Stream(Option<Headers>),
    Resolver(String),
}

impl Source {
    /// The source a TOML file describes, if it keeps the contract.
    pub fn from_toml(text: &str) -> Result<Self, Error> {
        let value: Value = toml::from_str(text).map_err(|error: toml::de::Error| {
            let line = error.span().map(|span| text.as_bytes()[..span.start.min(text.len())].iter().filter(|&&b| b == b'\n').count() + 1);
            Error::Format { line, message: error.message().trim().to_string() }
        })?;
        Self::from_value(&value)
    }

    /// The source a channel list writes as `[sources.NAME]`, read into the
    /// data model TOML and JSON share: NAME is its `id`, and its `name`
    /// when it gives none.
    pub fn from_list(name: &str, value: &Value) -> Result<Self, Error> {
        let mut table = value.as_object().cloned().ok_or_else(|| Error::invalid(name, "", "not a table"))?;
        table.entry("id").or_insert_with(|| name.into());
        table.entry("name").or_insert_with(|| name.into());
        Self::from_value(&Value::Object(table))
    }

    fn from_value(value: &Value) -> Result<Self, Error> {
        let source = read(value)?;
        validate::check(&source)?;
        Ok(source)
    }
}

/// An item of a source chosen to play: what the session resolves, on the
/// device `device`.
#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    pub source: Arc<Source>,
    pub item: Item,
    pub device: String,
    /// The candidate the viewer chose among the item's several; without
    /// one, the item's first.
    pub candidate: Option<run::Candidate>,
}

#[cfg(test)]
mod tests;
