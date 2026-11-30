//! What the recipes a source calls must not do: call themselves, through
//! others or not, or, from the `segment` flow, make a request.

use std::collections::{BTreeMap, BTreeSet};

use crate::source::{Error, Flow, Operation, Source};

/// Recipes calling themselves, directly or through others, would never end.
pub(super) fn check_calls(source: &Source) -> Result<(), Error> {
    let calls = |flow: &Flow| -> Vec<String> {
        flow.steps.iter().filter_map(|step| step.operation.recipe().map(str::to_string)).collect()
    };
    let graph: BTreeMap<&str, Vec<String>> = source.recipes.iter().map(|(name, recipe)| (name.as_str(), calls(&recipe.flow))).collect();
    match graph.keys().find(|start| reaches_itself(&graph, start)) {
        Some(start) => Err(Error::CallCycle { recipe: start.to_string() }),
        None => Ok(()),
    }
}

/// Whether the recipe `start`, through the calls of `graph`, calls itself.
fn reaches_itself(graph: &BTreeMap<&str, Vec<String>>, start: &str) -> bool {
    let mut stack: Vec<&str> = graph[start].iter().map(String::as_str).collect();
    let mut seen = BTreeSet::new();
    while let Some(name) = stack.pop() {
        if name == start {
            return true;
        }
        if seen.insert(name) {
            stack.extend(graph.get(name).into_iter().flatten().map(String::as_str));
        }
    }
    false
}

/// A flow without requests, nor any in the recipes it calls, each looked
/// at once: the `segment` flow runs for every segment, without the
/// network. The recipes exist and do not call themselves, checked before.
pub(super) fn check_offline<'a>(source: &'a Source, at: &str, flow: &'a Flow, seen: &mut BTreeSet<&'a str>) -> Result<(), Error> {
    for step in &flow.steps {
        if let Operation::Http { .. } = step.operation {
            return Err(Error::SegmentNetwork { at: format!("{at}.{}", step.id) });
        }
        if let Some(recipe) = step.operation.recipe()
            && seen.insert(recipe)
        {
            check_offline(source, &format!("recipes.{recipe}"), &source.recipes[recipe].flow, seen)?;
        }
    }
    Ok(())
}
