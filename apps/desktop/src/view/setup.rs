//! The settings screen, over the home screen's background as on the TV:
//! the list's URL and state, the field for a new URL where the TV shows
//! its page for the phone, what became of the last download asked, then
//! «Update list» and «Language».

use mana_core::language::Localized;
use mana_core::look;
use mana_core::text;
use rune::tok;
use rune::{Color, El, InputMode, KeyEvent, TextEdit, Tx, col, el, text, text_input};

use super::{DETAIL, HEADING, NAME, TITLE, focus_fill, framed, rgb};
use crate::app::App;
use crate::app::setup::Row;

/// The column of the settings, as wide as the home screen's rows.
const WIDTH: f32 = super::HOME_ROWS_WIDTH;

pub(super) fn setup(app: &App) -> El {
    let t = tok::theme(true);
    let language = app.language;
    let busy = app.setup.busy();
    let refresh = if busy { text!(language, "settings-updating") } else { text!(language, "settings-update") };
    let choice = format!("{}: ‹ {} ›", text!(language, "settings-language"), app.choice.label(language));
    let column = col()
        .w(WIDTH)
        .gap(10.0)
        .child(list_state(app))
        .child(el().h(12.0))
        .child(address(app))
        .child(el().h(12.0))
        .child(choice_row(app, Row::Refresh, refresh, busy))
        .child(choice_row(app, Row::Language, choice, false));
    let hint = text(text!(language, "desktop-settings-hint")).font(DETAIL).color(t.text_secondary).wrap();
    let page = col().gap(24.0).child(text(text!(language, "settings")).font(TITLE).color(t.text)).child(column).child(el().grow(1.0)).child(hint);
    super::screen(app, page)
}

/// The list's URL, else that none is set, and its state.
fn list_state(app: &App) -> El {
    let t = tok::theme(true);
    let url = app.updater.url().map(|url| url.to_string());
    let shown = url.clone().unwrap_or_else(|| text!(app.language, "settings-list-not-set"));
    col()
        .gap(10.0)
        .child(text(text!(app.language, "settings-channel-list")).font(HEADING).color(t.text))
        .child(text(shown).font(NAME).color(if url.is_some() { t.text } else { t.text_secondary }).truncate_middle())
        .child(text(app.list_summary()).font(DETAIL).color(t.text_secondary))
}

/// The field of a new URL under its label, and what became of the last
/// download asked, green when the list was taken.
fn address(app: &App) -> El {
    let t = tok::theme(true);
    let mut column = col()
        .w_full()
        .gap(10.0)
        .child(text(text!(app.language, "desktop-settings-address")).font(DETAIL).color(t.text_secondary))
        .child(field(app));
    if let Some(notice) = &app.setup.notice {
        let color = rgb(if notice.taken() { look::GREEN } else { look::RED });
        column = column.child(text(notice.text(app.language)).font(DETAIL).color(color).wrap());
    }
    column
}

/// The field of the URL, framed in the focus's blue while it has it,
/// from the keys or a click.
fn field(app: &App) -> El {
    let t = tok::theme(true);
    let focused = app.setup.address.focused;
    let input = text_input(&app.setup.address, NAME)
        .key("address")
        .label(text!(app.language, "desktop-settings-address"))
        .single_line()
        .input_mode(InputMode::Url)
        .w_full()
        .color(t.text)
        .placeholder("https://", t.text_secondary)
        .on_edit(|app: &mut App| -> &mut TextEdit { &mut app.setup.address })
        .on_input_key(|app: &mut App, event: &KeyEvent, _: &mut Tx| app.on_address_key(&event.key))
        .on_submit(|app: &mut App, _: &mut Tx| app.take_address());
    framed(input, focused)
}

/// A row Enter or a click acts on, filled as a row of the list when
/// focused, not while the field has the focus; dimmed while `busy`.
fn choice_row(app: &App, row: Row, label: String, busy: bool) -> El {
    let t = tok::theme(true);
    let focused = app.setup.row == row && !app.setup.address.focused;
    let fill = if focused && !busy { focus_fill() } else { Color::WHITE.alpha(0.08) };
    col()
        .w_full()
        .px(22.0)
        .py(14.0)
        .radius(10.0)
        .fill(fill)
        .child(text(label).font(NAME).color(if busy { t.text_secondary } else { t.text }).truncate())
        .on_pointer_move(move |app: &mut App, _| app.point_setup(row))
        .on_background_press(move |app: &mut App| app.press_setup(row))
}
