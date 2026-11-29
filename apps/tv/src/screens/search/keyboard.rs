//! The search's on-screen keyboard: the keys, where each one is and what
//! it shows.

use mana_core::language::Language;
use mana_core::text;

/// The keys that type, in the keyboard's order; then space and delete.
pub(super) const LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
pub(super) const SPACE: usize = 36;
pub(super) const DELETE: usize = 37;
pub(super) const COLUMNS: usize = 7;
/// The last row: the last digit, then space and delete, three columns each.
const LAST_ROW: usize = 5;

/// The letter or digit `key` types, if it is one.
pub(super) fn letter(key: usize) -> Option<char> {
    LETTERS.chars().nth(key)
}

/// What `key` shows.
pub(super) fn key_label(key: usize, language: Language) -> String {
    match key {
        SPACE => text!(language, "search-space"),
        DELETE => text!(language, "search-delete"),
        key => letter(key).map(String::from).unwrap_or_default(),
    }
}

/// Where `key` is: its column, its row and how many columns it takes.
pub(super) fn place(key: usize) -> (usize, usize, usize) {
    match key {
        SPACE => (1, LAST_ROW, 3),
        DELETE => (4, LAST_ROW, 3),
        letter => (letter % COLUMNS, letter / COLUMNS, 1),
    }
}

/// The key at `column` and `row`, if there is one.
pub(super) fn key_at(column: isize, row: isize) -> Option<usize> {
    let (column, row) = (usize::try_from(column).ok()?, usize::try_from(row).ok()?);
    match (column, row) {
        (COLUMNS.., _) => None,
        (_, row) if row > LAST_ROW => None,
        (1..=3, LAST_ROW) => Some(SPACE),
        (4.., LAST_ROW) => Some(DELETE),
        (column, row) => Some(row * COLUMNS + column),
    }
}
