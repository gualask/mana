//! `list.map`: the entries of a list that pass its filters, each mapped to
//! its fields or to what a recipe gives for it.

use std::collections::BTreeMap;

use serde_json::Value as Json;

use super::record;
use crate::log::debug;
use crate::source::run::value::{Scope, Value};
use crate::source::run::{Engine, Failure, MAX_ENTRIES, Outcome};
use crate::source::{Mapping, Template};

/// `list.map`'s `where`, `present` and `except`.
type Filters<'a> = (&'a BTreeMap<String, Template>, &'a [String], &'a [(Template, Template)]);

/// `list.map`: each entry of `list` that passes `filter`, has the fields
/// `present` and is not one `except` names, mapped; an entry of another
/// shape left out.
pub(super) fn run(
    engine: &mut Engine,
    at: &str,
    scope: &Scope,
    list: &Template,
    map: &Mapping,
    (filter, present, except): Filters,
) -> Result<Value, Failure> {
    let changed = |detail: String| Failure::changed(at, detail);
    let entries = scope.fill(list).and_then(|v| v.list()).map_err(changed)?;
    if entries.len() > MAX_ENTRIES {
        return Err(Failure::limit(at, format!("a list of {} entries, at most {MAX_ENTRIES}", entries.len())));
    }
    let (mut mapped, mut skipped) = (Vec::new(), Vec::new());
    for entry in &entries {
        let scope = Scope { inputs: scope.inputs, steps: scope.steps, entry: Some(entry) };
        if !keep(entry, filter, &scope).map_err(changed)? || !present.iter().all(|field| has(entry, field)) || excepted(except, &scope).map_err(changed)? {
            continue;
        }
        match map_entry(engine, at, map, &scope) {
            Ok(value) => mapped.push(value),
            // An entry of another shape is left out, as an M3U reader leaves out a
            // broken line: one odd event must not take the catalogue with it.
            Err(failure) if failure.outcome == Outcome::SourceChanged => skipped.push(failure),
            Err(failure) => return Err(failure),
        }
    }
    mapped_unless_all_left_out(at, mapped, &skipped)
}

/// What `list.map` makes of the entry `scope` holds: its `item`, or what
/// its recipe gives.
fn map_entry(engine: &mut Engine, at: &str, map: &Mapping, scope: &Scope) -> Result<Value, Failure> {
    let changed = |detail: String| Failure::changed(at, detail);
    match map {
        Mapping::Fields(fields) => record(fields, scope).map(Value::Record).map_err(changed),
        Mapping::Call { recipe, input } => {
            let given = input.iter().map(|(k, t)| Ok((k.clone(), scope.fill(t)?))).collect::<Result<_, String>>();
            given.map_err(changed).and_then(|given| engine.call(at, recipe, given))
        }
    }
}

/// The entries `list.map` made, when it made any or left none out; else
/// why the first one was left out.
fn mapped_unless_all_left_out(at: &str, mapped: Vec<Value>, skipped: &[Failure]) -> Result<Value, Failure> {
    let Some(first) = skipped.first() else { return Ok(Value::List(mapped)) };
    if mapped.is_empty() {
        return Err(first.clone());
    }
    debug!("{at}: {} of {} entries left out, the first: {first}", skipped.len(), skipped.len() + mapped.len());
    Ok(Value::List(mapped))
}

/// Whether `entry` has `field`, not empty: a text, a list or an object
/// with something in it, or any other value.
fn has(entry: &Value, field: &str) -> bool {
    match entry.get(field) {
        Ok(Value::Text(text)) => !text.is_empty(),
        Ok(Value::List(list)) => !list.is_empty(),
        Ok(Value::Json(Json::Null)) | Err(_) => false,
        Ok(Value::Json(Json::String(text))) => !text.is_empty(),
        Ok(Value::Json(Json::Array(list))) => !list.is_empty(),
        Ok(Value::Json(Json::Object(map))) => !map.is_empty(),
        Ok(_) => true,
    }
}

/// Whether `entry`'s fields equal those `filter` gives.
fn keep(entry: &Value, filter: &BTreeMap<String, Template>, scope: &Scope) -> Result<bool, String> {
    for (field, template) in filter {
        if !equal(entry.get(field), template, scope)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether `except` names the entry `scope` holds: each of its paths
/// (`{item.…}`) reads a value equal to the template. An entry without the
/// value is not named: an event without a state is kept.
fn excepted(except: &[(Template, Template)], scope: &Scope) -> Result<bool, String> {
    if except.is_empty() {
        return Ok(false);
    }
    for (path, template) in except {
        if !equal(scope.fill(path), template, scope)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether `value`, when there is one, reads as the text `template` gives.
fn equal(value: Result<Value, String>, template: &Template, scope: &Scope) -> Result<bool, String> {
    Ok(value.ok().and_then(|value| value.text().ok()) == Some(scope.text(template)?))
}
