//! The search, over the home screen's background as on the TV: its field,
//! how many results were found or what to type, and the results as rows
//! of the list.

use mana_core::text;
use rune::tok;
use rune::{El, KeyEvent, TextEdit, Tx, col, text, text_input};

use super::{DETAIL, HOME_ROWS_WIDTH, NAME, TITLE, framed, with_rows};
use crate::app::App;

pub(super) fn search(app: &App) -> El {
    let t = tok::theme(true);
    let input = text_input(&app.search.query, NAME)
        .key("query")
        .label(text!(app.language, "search-title"))
        .single_line()
        .w_full()
        .color(t.text)
        .on_edit(|app: &mut App| -> &mut TextEdit { &mut app.search.query })
        .on_input_change(|app: &mut App, _: &mut Tx| app.find())
        .on_input_key(|app: &mut App, event: &KeyEvent, tx: &mut Tx| app.on_search_key(event, tx));
    let page = col()
        .gap(16.0)
        .child(text(text!(app.language, "search-title")).font(TITLE).color(t.text))
        .child(col().w(HOME_ROWS_WIDTH).child(framed(input, app.search.query.focused)))
        .child(text(app.search_header()).font(DETAIL).color(t.text_secondary).truncate());
    with_rows(app, page, text!(app.language, "desktop-search-hint"))
}
