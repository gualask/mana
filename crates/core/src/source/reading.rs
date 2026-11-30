//! Reading a source file, in the data model TOML and JSON share, into
//! `Source`: each table with the keys it allows, each error with its place.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::template::is_name;
use super::{Catalogue, Error, Flow, Headers, Item, Operation, Recipe, Resolve, Route, Source, Step, Template, Use, When};

pub(super) fn read(value: &Value) -> Result<Source, Error> {
    let top = ["id", "name", "headers", "catalogue", "sources", "resolve", "resolvers", "recipes", "segment"];
    let fields = Fields::new("source", value, &top)?;
    let id = fields.required_text("id")?;
    if !is_name(&id) {
        return Err(fields.invalid("id", "letters, digits, `-` and `_` only"));
    }
    let mut headers = BTreeMap::new();
    for (name, set) in fields.table("headers")?.into_iter().flatten() {
        let at = format!("headers.{name}");
        let set = set.as_object().ok_or_else(|| Error::invalid(&at, name, "not a table"))?;
        let values = set.iter().map(|(key, value)| match value {
            Value::String(text) => Ok((key.clone(), text.clone())),
            _ => Err(Error::invalid(&at, key, "not a text")),
        });
        headers.insert(name.clone(), values.collect::<Result<_, _>>()?);
    }
    let catalogue = fields.get("catalogue").map(catalogue).transpose()?;
    let sources = fields.get("sources").map(|value| flow("sources", value, &[])).transpose()?;
    let resolve = match fields.get("resolve") {
        Some(value) => resolve(value)?,
        None => return Err(Error::MissingField { at: "source".into(), field: "resolve".into() }),
    };
    let mut resolvers = BTreeMap::new();
    for (name, value) in fields.table("resolvers")?.into_iter().flatten() {
        resolvers.insert(name.clone(), flow(&format!("resolvers.{name}"), value, &[])?);
    }
    let mut recipes = BTreeMap::new();
    for (name, value) in fields.table("recipes")?.into_iter().flatten() {
        let at = format!("recipes.{name}");
        let inputs = Fields::new(&at, value, &["inputs", "steps"])?.texts("inputs")?;
        recipes.insert(name.clone(), Recipe { inputs, flow: flow(&at, value, &["inputs"])? });
    }
    let segment = fields.get("segment").map(|value| flow("segment", value, &[])).transpose()?;
    let source = Source { id, name: fields.required_text("name")?, headers, catalogue, sources, resolve, resolvers, recipes, segment };
    Ok(source)
}

fn catalogue(value: &Value) -> Result<Catalogue, Error> {
    let fields = Fields::new("catalogue", value, &["items", "steps"])?;
    match (fields.get("items"), fields.get("steps")) {
        (Some(items), None) => {
            let items = items.as_array().ok_or_else(|| fields.invalid("items", "not a list"))?;
            items.iter().enumerate().map(|(n, value)| item(&format!("catalogue.items.{n}"), value)).collect::<Result<_, _>>().map(Catalogue::Items)
        }
        (None, Some(_)) => flow("catalogue", value, &["items"]).map(Catalogue::Steps),
        _ => Err(Error::OneOf { at: "catalogue".into(), choices: "`items`, `steps`".into() }),
    }
}

fn item(at: &str, value: &Value) -> Result<Item, Error> {
    let table = value.as_object().ok_or_else(|| Error::invalid(at, "", "not a table"))?;
    let mut fields = BTreeMap::new();
    for (key, value) in table {
        let Value::String(text) = value else { return Err(Error::invalid(at, key, "not a text")) };
        fields.insert(key.clone(), text.clone());
    }
    for required in ["id", "title"] {
        if !fields.contains_key(required) {
            return Err(Error::MissingField { at: at.into(), field: required.into() });
        }
    }
    Ok(Item { fields })
}

fn resolve(value: &Value) -> Result<Resolve, Error> {
    let fields = Fields::new("resolve", value, &["steps", "routes"])?;
    match (fields.get("steps"), fields.get("routes")) {
        (Some(_), None) => flow("resolve", value, &["routes"]).map(Resolve::Steps),
        (None, Some(routes)) => {
            let routes = routes.as_array().ok_or_else(|| fields.invalid("routes", "not a list"))?;
            routes.iter().enumerate().map(|(n, value)| route(&format!("resolve.routes.{n}"), value)).collect::<Result<_, _>>().map(Resolve::Routes)
        }
        _ => Err(Error::OneOf { at: "resolve".into(), choices: "`steps`, `routes`".into() }),
    }
}

fn route(at: &str, value: &Value) -> Result<Route, Error> {
    let fields = Fields::new(at, value, &["when", "use", "headers"])?;
    let when_at = format!("{at}.when");
    let when = match fields.get("when") {
        Some(value) => {
            let when = Fields::new(&when_at, value, &["type", "host", "path"])?;
            When { kind: when.text("type")?, host: when.text("host")?, path: when.text("path")? }
        }
        None => When::default(),
    };
    let to = match fields.required_text("use")?.as_str() {
        "stream" => Use::Stream(fields.headers("headers")?),
        name => {
            if fields.get("headers").is_some() {
                return Err(fields.invalid("headers", "only a route with `use = \"stream\"` gives headers"));
            }
            Use::Resolver(name.to_string())
        }
    };
    Ok(Route { when, to })
}

/// The `steps` of the flow at `at`; `others` are the other keys its table
/// may have.
fn flow(at: &str, value: &Value, others: &[&str]) -> Result<Flow, Error> {
    let fields = Fields::new(at, value, &[&["steps"], others].concat())?;
    let steps = fields.get("steps").ok_or_else(|| Error::MissingField { at: at.into(), field: "steps".into() })?;
    let steps = steps.as_array().ok_or_else(|| fields.invalid("steps", "not a list"))?;
    if steps.is_empty() {
        return Err(fields.invalid("steps", "no steps"));
    }
    let steps = steps.iter().enumerate().map(|(n, value)| {
        let id = value.get("id").and_then(Value::as_str);
        step(&id.map_or_else(|| format!("{at}.{n}"), |id| format!("{at}.{id}")), value)
    });
    Ok(Flow { steps: steps.collect::<Result<_, _>>()? })
}

fn step(at: &str, value: &Value) -> Result<Step, Error> {
    let table = value.as_object().ok_or_else(|| Error::invalid(at, "", "not a table"))?;
    let text = |key: &str| match table.get(key) {
        Some(Value::String(text)) => Ok(text.clone()),
        Some(_) => Err(Error::invalid(at, key, "not a text")),
        None => Err(Error::MissingField { at: at.into(), field: key.into() }),
    };
    let id = text("id")?;
    if !is_name(&id) || id == "input" || id == "item" {
        return Err(Error::invalid(at, "id", "letters, digits, `-` and `_` only, and neither `input` nor `item`"));
    }
    Ok(Step { operation: Operation::read(at, &text("op")?, value)?, id })
}

/// The keys of a table, read with the place they are at for the errors;
/// a key it does not allow is an error.
pub(super) struct Fields<'a> {
    at: String,
    map: &'a Map<String, Value>,
}

impl<'a> Fields<'a> {
    pub(super) fn new(at: &str, value: &'a Value, allowed: &[&str]) -> Result<Self, Error> {
        let map = value.as_object().ok_or_else(|| Error::invalid(at, "", "not a table"))?;
        if let Some(key) = map.keys().find(|key| !allowed.contains(&key.as_str())) {
            return Err(Error::UnknownField { at: at.into(), field: key.clone() });
        }
        Ok(Self { at: at.into(), map })
    }

    pub(super) fn get(&self, key: &str) -> Option<&'a Value> {
        self.map.get(key)
    }

    pub(super) fn invalid(&self, key: &str, detail: &str) -> Error {
        Error::invalid(&self.at, key, detail)
    }

    pub(super) fn missing(&self, key: &str) -> Error {
        Error::MissingField { at: self.at.clone(), field: key.into() }
    }

    pub(super) fn text(&self, key: &str) -> Result<Option<String>, Error> {
        match self.get(key) {
            None => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.clone())),
            Some(_) => Err(self.invalid(key, "not a text")),
        }
    }

    pub(super) fn required_text(&self, key: &str) -> Result<String, Error> {
        self.text(key)?.ok_or_else(|| self.missing(key))
    }

    pub(super) fn texts(&self, key: &str) -> Result<Vec<String>, Error> {
        let Some(value) = self.get(key) else { return Ok(Vec::new()) };
        let list = value.as_array().ok_or_else(|| self.invalid(key, "not a list"))?;
        list.iter().map(|value| value.as_str().map(str::to_string).ok_or_else(|| self.invalid(key, "not a list of texts"))).collect()
    }

    pub(super) fn bool(&self, key: &str) -> Result<Option<bool>, Error> {
        match self.get(key) {
            None => Ok(None),
            Some(Value::Bool(value)) => Ok(Some(*value)),
            Some(_) => Err(self.invalid(key, "not true or false")),
        }
    }

    pub(super) fn table(&self, key: &str) -> Result<Option<&'a Map<String, Value>>, Error> {
        self.get(key).map(|value| value.as_object().ok_or_else(|| self.invalid(key, "not a table"))).transpose()
    }

    pub(super) fn template(&self, key: &str) -> Result<Option<Template>, Error> {
        self.text(key)?.map(|text| Template::parse(&text).map_err(|detail| self.invalid(key, &detail))).transpose()
    }

    pub(super) fn required_template(&self, key: &str) -> Result<Template, Error> {
        self.template(key)?.ok_or_else(|| self.missing(key))
    }

    /// A table of templates, empty when absent.
    pub(super) fn templates(&self, key: &str) -> Result<BTreeMap<String, Template>, Error> {
        let mut templates = BTreeMap::new();
        for (name, value) in self.table(key)?.into_iter().flatten() {
            let Value::String(text) = value else { return Err(self.invalid(key, &format!("`{name}` is not a text"))) };
            templates.insert(name.clone(), Template::parse(text).map_err(|detail| self.invalid(key, &detail))?);
        }
        Ok(templates)
    }

    /// One of `choices`, by its name in the file.
    pub(super) fn choice<T: Copy>(&self, key: &str, choices: &[(&str, T)]) -> Result<Option<T>, Error> {
        let Some(name) = self.text(key)? else { return Ok(None) };
        let names: Vec<_> = choices.iter().map(|(name, _)| format!("`{name}`")).collect();
        let found = choices.iter().find(|(choice, _)| *choice == name).map(|(_, value)| *value);
        found.map(Some).ok_or_else(|| self.invalid(key, &format!("one of {}", names.join(", "))))
    }

    /// A header set's name, or a table of templates.
    pub(super) fn headers(&self, key: &str) -> Result<Option<Headers>, Error> {
        match self.get(key) {
            None => Ok(None),
            Some(Value::String(name)) => Ok(Some(Headers::Set(name.clone()))),
            Some(Value::Object(_)) => Ok(Some(Headers::Table(self.templates(key)?))),
            Some(_) => Err(self.invalid(key, "neither a header set's name nor a table")),
        }
    }
}
