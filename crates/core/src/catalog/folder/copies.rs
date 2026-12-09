//! The copies of the folders' catalogues in the data directory: the items
//! of each source's last answer, as JSON, shown at once when the folder
//! opens again, even after a power-off.

use std::collections::BTreeMap;
use std::path::Path;

use crate::catalog::save;
use crate::source::Item;

/// The end of the name of a catalogue's copy: its items, as JSON.
pub(in crate::catalog) const COPY: &str = ".catalogue.json";

/// The items of the copy of the folder `name`'s catalogue in `dir`, if it
/// was ever saved.
pub(super) fn read(dir: &Path, name: &str) -> Option<Vec<Item>> {
    let text = std::fs::read_to_string(dir.join(copy_name(name))).ok()?;
    let fields: Vec<BTreeMap<String, String>> = serde_json::from_str(&text).ok()?;
    Some(fields.into_iter().map(|fields| Item { fields }).collect())
}

/// Saves `items` in `dir` as the copy of the folder `name`'s catalogue.
pub(super) fn write(dir: &Path, name: &str, items: &[Item]) {
    let copy: Vec<_> = items.iter().map(|item| &item.fields).collect();
    save(dir, &copy_name(name), &serde_json::to_string(&copy).unwrap_or_default());
}

/// The file name of the copy of the catalogue of the folder `name`.
pub(in crate::catalog) fn copy_name(name: &str) -> String {
    format!("{name}{COPY}")
}
