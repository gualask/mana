//! Runs a checked source: its catalogue, the candidates of an item, the
//! resolution of a candidate to the media to play, the URL of a media
//! segment rewritten. The network comes from the caller, so the same runs
//! serve the apps and the tests, and the segment's run has none; limits
//! bound every run, whatever the source asks.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::ControlFlow;

use url::Url;

use super::{Catalogue, Flow, Headers, Item, Resolve, Route, Source, Use};
use crate::net::{self, Answer};

mod failure;
mod ops;
mod value;

pub use failure::{Cause, Failure, Outcome};

use value::{Scope, Value};

/// Requests in one run: a catalogue, the candidates of an item or one
/// resolution, its chain included.
pub const MAX_REQUESTS: usize = 16;
/// Candidates routed one after another in one resolution.
pub const MAX_CHAIN: usize = 8;
/// Recipes running inside one another.
pub const MAX_CALL_DEPTH: usize = 4;
/// Entries a list may have.
pub const MAX_ENTRIES: usize = 5000;
/// The largest answer a step reads.
pub const MAX_ANSWER_BYTES: u64 = net::MAX_TEXT_BYTES;

/// A request a step makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// GET or POST.
    pub method: &'static str,
    pub url: Url,
    /// The step's own headers, on top of the client's.
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}

/// A stream an item offers, before it is resolved: `id`, then its other
/// fields, all text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub fields: BTreeMap<String, String>,
}

impl Candidate {
    /// Its `id`, which tells it among its item's, also when they are read
    /// again.
    pub fn id(&self) -> Option<&str> {
        self.fields.get("id").map(String::as_str)
    }

    /// How the candidate at `index` of its item's reads: its label, else its
    /// id, else its number.
    pub fn label(&self, index: usize) -> String {
        let field = |key: &str| self.fields.get(key).filter(|v| !v.is_empty()).cloned();
        field("label").or_else(|| field("id")).unwrap_or_else(|| format!("{}", index + 1))
    }
}

/// The media to play, at the end of a resolution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub url: Url,
    /// For manifests, keys and segments.
    pub headers: Vec<(String, String)>,
}

/// A request answered, as the caller makes it.
type Fetch<'a> = Box<dyn FnMut(&Request) -> Result<Answer, net::Error> + 'a>;

/// Runs the flows of one source for one device.
pub struct Engine<'a> {
    source: &'a Source,
    device: String,
    /// The network; none for the `segment` flow.
    fetch: Option<Fetch<'a>>,
    /// Whether the run must give up: the viewer moved on.
    cancelled: Box<dyn Fn() -> bool + 'a>,
    requests: usize,
    depth: usize,
}

impl<'a> Engine<'a> {
    /// An engine for `source` on the device `device`, with `fetch` for the
    /// requests and `cancelled` checked before every step.
    pub fn new(
        source: &'a Source,
        device: &str,
        fetch: impl FnMut(&Request) -> Result<Answer, net::Error> + 'a,
        cancelled: impl Fn() -> bool + 'a,
    ) -> Self {
        Self::with(source, device, Some(Box::new(fetch)), Box::new(cancelled))
    }

    /// An engine for `source` on `device`, with the network `fetch` if any.
    fn with(source: &'a Source, device: &str, fetch: Option<Fetch<'a>>, cancelled: Box<dyn Fn() -> bool + 'a>) -> Self {
        Self { source, device: device.into(), fetch, cancelled, requests: 0, depth: 0 }
    }

    /// The source's channels or events; none without a catalogue.
    pub fn catalogue(&mut self) -> Result<Vec<Item>, Failure> {
        self.requests = 0;
        let flow = match &self.source.catalogue {
            None => return Ok(Vec::new()),
            Some(Catalogue::Items(items)) => return Ok(items.clone()),
            Some(Catalogue::Steps(flow)) => flow,
        };
        let entries = self.flow("catalogue", flow, self.inputs(None, None))?;
        let fields = entries.into_iter().map(|fields| fields_of(fields, &["id", "title"]));
        fields.map(|fields| fields.map(|fields| Item { fields }).map_err(|detail| Failure::changed("catalogue", detail))).collect()
    }

    /// The streams `item` offers, in the source's order; the item itself
    /// when the source has no `sources`.
    pub fn sources(&mut self, item: &Item) -> Result<Vec<Candidate>, Failure> {
        self.requests = 0;
        let Some(flow) = &self.source.sources else { return Ok(vec![Candidate { fields: item.fields.clone() }]) };
        let entries = self.flow("sources", flow, self.inputs(Some(item), None))?;
        let candidates: Vec<_> = entries
            .into_iter()
            .map(|fields| fields_of(fields, &["id"]).map(|fields| Candidate { fields }).map_err(|detail| Failure::changed("sources", detail)))
            .collect::<Result<_, _>>()?;
        if candidates.is_empty() {
            return Err(Failure { outcome: Outcome::NoSources, at: "sources".into(), cause: Cause::None });
        }
        Ok(candidates)
    }

    /// The media `candidate` of `item` leads to, following the next
    /// candidates resolvers give.
    pub fn resolve(&mut self, candidate: &Candidate, item: &Item) -> Result<Resolved, Failure> {
        self.requests = 0;
        let mut candidate = candidate.clone();
        let mut seen = BTreeSet::new();
        for _ in 0..MAX_CHAIN {
            let url = candidate.fields.get("url").cloned().unwrap_or_default();
            if !url.is_empty() && !seen.insert(url.clone()) {
                return Err(Failure { outcome: Outcome::Limit, at: "resolve".into(), cause: Cause::Problem("a candidate leads back to itself".into()) });
            }
            candidate = match self.follow(&candidate, item)? {
                ControlFlow::Break(resolved) => return Ok(resolved),
                ControlFlow::Continue(next) => next,
            };
        }
        Err(Failure { outcome: Outcome::Limit, at: "resolve".into(), cause: Cause::Problem(format!("more than {MAX_CHAIN} candidates")) })
    }

    /// Where `candidate` of `item` leads: to the media, or on to the next
    /// candidate.
    fn follow(&mut self, candidate: &Candidate, item: &Item) -> Result<ControlFlow<Resolved, Candidate>, Failure> {
        let (at, flow) = match &self.source.resolve {
            Resolve::Steps(flow) => ("resolve".to_string(), flow),
            Resolve::Routes(routes) => match &route(routes, candidate)?.to {
                Use::Stream(headers) => return self.direct(candidate, headers.as_ref()).map(ControlFlow::Break),
                Use::Resolver(name) => (format!("resolvers.{name}"), &self.source.resolvers[name]),
            },
        };
        match self.flow_value(&at, flow, self.inputs(Some(item), Some(candidate)))? {
            Value::Stream(resolved) => Ok(ControlFlow::Break(resolved)),
            Value::Next(fields) => Ok(ControlFlow::Continue(Candidate { fields })),
            other => Err(Failure::changed(&at, format!("ends on {}", other.name()))),
        }
    }

    /// A route's `use = "stream"`: the candidate's URL is the media.
    fn direct(&mut self, candidate: &Candidate, headers: Option<&Headers>) -> Result<Resolved, Failure> {
        let at = "resolve.routes";
        let url = candidate.fields.get("url").ok_or_else(|| Failure::changed(at, "candidate without `url`".into()))?;
        let url = value::url(url).map_err(|detail| Failure::changed(at, detail))?;
        let inputs = BTreeMap::new();
        let steps = BTreeMap::new();
        let scope = Scope { inputs: &inputs, steps: &steps, entry: None };
        let headers = self.headers(headers, &scope).map_err(|detail| Failure::changed(at, detail))?;
        Ok(Resolved { url, headers })
    }

    fn inputs(&self, item: Option<&Item>, candidate: Option<&Candidate>) -> BTreeMap<String, Value> {
        let record = |fields: &BTreeMap<String, String>| Value::Record(fields.iter().map(|(k, v)| (k.clone(), Value::Text(v.clone()))).collect());
        let mut inputs = BTreeMap::from([("device".to_string(), Value::Text(self.device.clone()))]);
        if let Some(item) = item {
            inputs.insert("item".into(), record(&item.fields));
        }
        if let Some(candidate) = candidate {
            inputs.insert("candidate".into(), record(&candidate.fields));
        }
        inputs
    }

    /// The entries a catalogue or sources flow ends on.
    fn flow(&mut self, at: &str, flow: &Flow, inputs: BTreeMap<String, Value>) -> Result<Vec<Value>, Failure> {
        let value = self.flow_value(at, flow, inputs)?;
        value.list().map_err(|detail| Failure::changed(at, detail))
    }

    /// What the last step of `flow` gives.
    fn flow_value(&mut self, at: &str, flow: &Flow, inputs: BTreeMap<String, Value>) -> Result<Value, Failure> {
        let mut steps = BTreeMap::new();
        let mut last = None;
        for step in &flow.steps {
            if (self.cancelled)() {
                return Err(Failure { outcome: Outcome::Cancelled, at: at.into(), cause: Cause::None });
            }
            let step_at = format!("{at}.{}", step.id);
            let value = ops::run(self, &step_at, &step.operation, &inputs, &steps)?;
            steps.insert(step.id.clone(), value.clone());
            last = Some(value);
        }
        last.ok_or_else(|| Failure::changed(at, "no steps".into()))
    }

    /// Runs `recipe` with `inputs`, within the depth allowed.
    fn call(&mut self, at: &str, recipe: &str, inputs: BTreeMap<String, Value>) -> Result<Value, Failure> {
        if self.depth >= MAX_CALL_DEPTH {
            return Err(Failure { outcome: Outcome::Limit, at: at.into(), cause: Cause::Problem(format!("recipes {MAX_CALL_DEPTH} deep")) });
        }
        let flow = &self.source.recipes[recipe].flow;
        let mut inputs = inputs;
        inputs.insert("device".into(), Value::Text(self.device.clone()));
        self.depth += 1;
        let result = self.flow_value(&format!("recipes.{recipe}"), flow, inputs);
        self.depth -= 1;
        result
    }

    fn send(&mut self, at: &str, request: Request) -> Result<Answer, Failure> {
        if self.requests >= MAX_REQUESTS {
            return Err(Failure { outcome: Outcome::Limit, at: at.into(), cause: Cause::Problem(format!("more than {MAX_REQUESTS} requests")) });
        }
        let Some(fetch) = &mut self.fetch else { return Err(Failure::limit(at, "no network here".into())) };
        self.requests += 1;
        fetch(&request).map_err(|error| Failure::network(at, error))
    }

    /// A header set by name, or a table of templates, as text.
    fn headers(&self, headers: Option<&Headers>, scope: &Scope) -> Result<Vec<(String, String)>, String> {
        match headers {
            None => Ok(Vec::new()),
            Some(Headers::Set(name)) => Ok(self.source.headers[name].iter().map(|(k, v)| (k.clone(), v.clone())).collect()),
            Some(Headers::Table(table)) => table.iter().map(|(name, template)| Ok((name.clone(), scope.text(template)?))).collect(),
        }
    }
}

/// The URL to download the media segment listed at `url` from, as the
/// `segment` flow of `source` gives it, on the device `device`. It runs
/// without the network: validation keeps requests out of the flow, and one
/// would fail here. Fails when the source has no such flow.
pub fn segment(source: &Source, device: &str, url: &Url) -> Result<Url, Failure> {
    let at = "segment";
    let flow = source.segment.as_ref().ok_or_else(|| Failure::changed(at, "no `segment` flow".into()))?;
    let mut engine = Engine::with(source, device, None, Box::new(|| false));
    let inputs = BTreeMap::from([("url".to_string(), Value::Text(url.to_string()))]);
    let text = engine.flow_value(at, flow, inputs)?.text();
    text.and_then(|text| value::url(&text)).map_err(|detail| Failure::changed(at, detail))
}

/// An entry as text fields, with the `required` ones.
fn fields_of(entry: Value, required: &[&str]) -> Result<BTreeMap<String, String>, String> {
    let fields: BTreeMap<String, String> = match entry {
        Value::Record(record) => record.into_iter().map(|(k, v)| v.text().map(|text| (k, text))).collect::<Result<_, _>>()?,
        Value::Json(serde_json::Value::Object(map)) => {
            map.into_iter().filter_map(|(k, v)| Value::Json(v).text().ok().map(|text| (k, text))).collect()
        }
        other => return Err(format!("an entry that is {}", other.name())),
    };
    match required.iter().find(|field| !fields.contains_key(**field)) {
        Some(missing) => Err(format!("an entry without `{missing}`")),
        None => Ok(fields),
    }
}

/// The first of `routes` for `candidate`.
fn route<'r>(routes: &'r [Route], candidate: &Candidate) -> Result<&'r Route, Failure> {
    routes.iter().find(|route| matches(&route.when, candidate)).ok_or_else(|| {
        let url = candidate.fields.get("url").cloned().unwrap_or_default();
        let host = Url::parse(&url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or(url);
        Failure { outcome: Outcome::UnsupportedHost, at: "resolve.routes".into(), cause: Cause::Problem(host) }
    })
}

/// Whether `candidate` has what `when` asks: its `type`, and its URL's
/// host and path, exactly.
fn matches(when: &super::When, candidate: &Candidate) -> bool {
    let url = candidate.fields.get("url").and_then(|url| Url::parse(url).ok());
    let host = url.as_ref().and_then(|url| url.host_str());
    let path = url.as_ref().map(Url::path);
    when.kind.as_ref().is_none_or(|kind| candidate.fields.get("type") == Some(kind))
        && when.host.as_deref().is_none_or(|h| host == Some(h))
        && when.path.as_deref().is_none_or(|p| path == Some(p))
}

#[cfg(test)]
mod tests;
