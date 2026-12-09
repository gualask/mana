//! The window: the home screen while nothing plays, as on the TV, over
//! the background the TV's screens share, and the settings (setup.rs) or
//! the search (search.rs) over it while open; else the video over the
//! whole of it, the loader at the centre until its first frame
//! (loader.rs), the list on the left while open, the information at the
//! bottom while it shows (info.rs), the quality menu at the top right
//! while open (quality.rs) and a note at the top while there is one. Over
//! either, the signals' menu at the top left while open (signals.rs), and
//! the volume's bar at the bottom a moment after the volume changes
//! (volume.rs).
//!
//! Rune's boxes do not shrink by default: a text kept to one line is
//! `truncate`d, which lets it shrink and cuts it with «…», and a text that
//! wraps sits in a column, which gives it its width; `single_line` is for
//! text fields only.

use mana_core::catalog::logos::{BOX, Placeholder};
use mana_core::language;
use mana_core::look;
use mana_core::text;
use rune::tok::{self, TextStyle};
use rune::{Color, Cursor, Cx, El, GrowthSpec, ScrollSpec, SurfaceFit, col, el, oklch, row, text};

use crate::app::{App, Focus, Kind, Row};

mod info;
mod keys;
mod loader;
mod quality;
mod search;
mod setup;
mod signals;
mod volume;

/// The list over the video at its narrowest, for the rows' names.
const PANEL_MIN_WIDTH: f32 = 520.0;
/// Between the list's edges and its rows, and between them and its line of
/// keys.
const PANEL_PADDING: f32 = 12.0;
const HINT_PADDING: f32 = 16.0;
/// The home screen's rows, as wide as the TV's for a 720p window.
const HOME_ROWS_WIDTH: f32 = 720.0;
const ROW_HEIGHT: f32 = 60.0;
/// A logo's box in a row: the core's, at the height of a row's names.
const LOGO_HEIGHT: f32 = 40.0;
const LOGO_SIZE: (f32, f32) = (BOX.0 * LOGO_HEIGHT / BOX.1, LOGO_HEIGHT);
const NAME: TextStyle = TextStyle::new(17.0, 600.0);
const DETAIL: TextStyle = TextStyle::new(13.0, 400.0);
const HEADING: TextStyle = TextStyle::new(22.0, 700.0);
const TITLE: TextStyle = TextStyle::new(44.0, 700.0);
const INITIAL: TextStyle = TextStyle::new(18.0, 600.0);

pub fn view(app: &App, cx: &mut Cx<App>) -> El {
    app.full_screen.set(cx.is_full_screen());
    let root = match () {
        _ if !app.home() => watching(app),
        _ if app.setup.open => setup::setup(app),
        _ if app.searching() => search::search(app),
        _ => home(app),
    };
    let root = match &app.signals {
        Some(menu) if app.signals_open => root.child(signals::signals(menu, app.language)),
        _ => root,
    };
    if app.volume_shown() { root.child(volume::volume(app)) } else { root }
}

/// The home screen: the title, «Search» and «Settings» at the top right,
/// what the list's state says, the rows and the keys.
fn home(app: &App) -> El {
    let t = tok::theme(true);
    let (name, position) = title(app);
    let heading = col()
        .shrink()
        .gap(4.0)
        .child(text("Mana").font(TITLE).color(t.text))
        .child(text(name).font(NAME).color(t.text_secondary).truncate())
        .child(text(position).font(DETAIL).color(t.text_secondary));
    let buttons = row()
        .gap(12.0)
        .child(button(app, Focus::Search, text!(app.language, "search")))
        .child(button(app, Focus::Settings, text!(app.language, "settings")));
    let top = row().w_full().items_start().child(heading).child(el().grow(1.0)).child(buttons);
    with_rows(app, col().gap(16.0).child(top), text!(app.language, "desktop-home-hint"))
}

/// A screen of rows without a video: `page`, then the status while there
/// is something to say, the rows of the level on top and `hint`.
fn with_rows(app: &App, mut page: El, hint: String) -> El {
    let t = tok::theme(true);
    if let Some(status) = app.status() {
        page = page.child(text(status).font(DETAIL).color(t.text_secondary).wrap());
    }
    let rows = col().w(HOME_ROWS_WIDTH).grow(1.0).min_h(0.0).child(rows(app));
    screen(app, page.child(rows).child(keys::keys(&hint)))
}

/// A screen without a video, as on the TV: `page` within its margins, over
/// the background the TV's screens share.
fn screen(app: &App, page: El) -> El {
    let background = el().key("background").w_full().h_full().pixels_fit(&app.background, SurfaceFit::Fill);
    let page = page.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).px(64.0).pt(40.0).pb(20.0);
    el().w_full().h_full().fill(Color::BLACK).child(background).child(page)
}

/// A button at the top of the home screen, filled as a row when focused.
fn button(app: &App, focus: Focus, label: String) -> El {
    let fill = if app.focus == focus { focus_fill() } else { Color::WHITE.alpha(0.08) };
    let button = row().px(22.0).py(12.0).radius(10.0).fill(fill).child(text(label).font(NAME).color(tok::theme(true).text).truncate());
    button.on_pointer_move(move |app: &mut App, _| app.point_button(focus)).on_background_press(move |app: &mut App| app.press_button(focus))
}

/// What plays, with the loader until its first frame, the list over it
/// while open, the information panel while it shows, the quality menu
/// while open and the note; the pointer hidden while it rests full screen.
fn watching(app: &App) -> El {
    let video = el().key("video").w_full().h_full().native_surface(&app.surface, SurfaceFit::Fit);
    let video = video.on_background_press(|app: &mut App| app.press_video());
    let mut root = el().w_full().h_full().fill(Color::BLACK).child(video);
    root = root.on_pointer_move_local(|app: &mut App, _, tx| app.pointer_moved(tx));
    if app.pointer_hidden() {
        root = root.cursor(Cursor::Hidden);
    }
    if app.waiting() {
        root = root.child(loader::loader(app));
    }
    if app.list_open {
        root = root.child(list(app));
    }
    if let Some(shown) = app.info() {
        root = root.child(info::info(app, &shown));
    }
    // Shown while it stands: a pause may come before it closes.
    if let Some(stats) = app.session.stats()
        && let Some(menu) = app.quality_menu.as_ref().filter(|menu| menu.stands(Some(&stats)))
    {
        root = root.child(quality::quality(app, menu, &stats));
    }
    if let Some(note) = note(app) {
        root = root.child(note);
    }
    root
}

/// The rows of the level on top, scrolled to keep the focus in view.
fn rows(app: &App) -> El {
    let level = app.levels.top();
    // Asked once for the list, not for each row it draws.
    let with_logos = level.with_logos();
    let rows = col()
        .key(format!("rows-{}", app.levels.depth()))
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(level.rows.len(), ROW_HEIGHT, |app: &App, i| app.levels.top().rows[i].key.as_str().into(), move |app: &App, i| list_row(app, i, with_logos))
        .virtual_rows_version(app.version);
    col().key(format!("list-{}", app.levels.depth())).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(rows)
}

/// The list over the video, on the left: its heading, the rows of the
/// level on top and the keys.
fn list(app: &App) -> El {
    let scroll = rows(app);
    let hint = keys::keys(&text!(app.language, "desktop-hint")).px(HINT_PADDING);
    col()
        .key("panel")
        .absolute(0.0, 0.0)
        .w(panel_width(app))
        .h_full()
        .min_h(0.0)
        .pt(24.0)
        .px(PANEL_PADDING)
        .pb(16.0)
        .gap(8.0)
        .fill(oklch(0.17, 0.02, 265.0).alpha(0.9))
        .on_background_press(|_: &mut App| {})
        .child(list_heading(app))
        .child(scroll)
        .child(hint)
}

/// The list's width: as wide as its line of keys, which stays on one line
/// in it, as on the TV, and at least `PANEL_MIN_WIDTH`.
fn panel_width(app: &App) -> f32 {
    let keys = keys::width(&text!(app.language, "desktop-hint"));
    PANEL_MIN_WIDTH.max((keys + 2.0 * (PANEL_PADDING + HINT_PADDING)).ceil())
}

/// The level shown, with the focused row's place at its right.
fn list_heading(app: &App) -> El {
    let t = tok::theme(true);
    let (name, position) = title(app);
    let name = text(name).font(HEADING).color(t.text).truncate();
    row().w_full().px(16.0).pb(12.0).gap(12.0).items_center().child(name).child(el().grow(1.0)).child(text(position).font(NAME).color(t.text_secondary))
}

/// The level shown, by kind, and the focused row's place among its rows.
fn title(app: &App) -> (String, String) {
    let level = app.levels.top();
    let name = match &level.kind {
        Kind::List => text!(app.language, "channels-header"),
        Kind::Folder(folder) => folder.title(app.language).into_owned(),
        Kind::Search => text!(app.language, "desktop-search-header", query = app.search.query.text.trim()),
    };
    (name, language::position(app.language, level.focus, level.rows.len()))
}

/// Row `i`, with room for a logo if `with_logos`.
fn list_row(app: &App, i: usize, with_logos: bool) -> El {
    let t = tok::theme(true);
    let level = app.levels.top();
    let (item, focused) = (&level.rows[i], i == level.focus && (app.focus == Focus::Rows || !app.home()));
    let secondary = if focused { t.text } else { t.text_secondary };
    let mut line = row()
        .h(ROW_HEIGHT)
        .w_full()
        .px(16.0)
        .gap(14.0)
        .items_center()
        .radius(10.0)
        .fill(if focused { focus_fill() } else { Color::TRANSPARENT });
    if with_logos {
        line = line.child(logo(app, item));
    }
    let line = line.child(names(item, secondary)).on_pointer_move(move |app: &mut App, _| app.point_row(i));
    line.on_background_press(move |app: &mut App| app.press_row(i))
}

/// The row's time when it is an event, its title, dimmed as on the TV when
/// the channel cannot be played, and its detail below, in `secondary` with
/// the time unless the event has started.
fn names(item: &Row, secondary: Color) -> El {
    let t = tok::theme(true);
    let mut title = row().gap(12.0).items_center();
    if let Some(time) = &item.time {
        title = title.child(text(time.clone()).font(NAME).color(if item.started { started() } else { secondary }));
    }
    let name = if item.channel.play.is_ok() { t.text } else { t.text_secondary };
    title = title.child(text(item.title.clone()).font(NAME).color(name).truncate());
    // Beside the logo, the names take what the row leaves, cut to it.
    col().shrink().gap(2.0).child(title).child(text(item.detail.clone()).font(DETAIL).color(secondary).truncate())
}

/// Where what shows over the video starts from the left: past the list
/// while it is open over it.
fn beside_list(app: &App) -> f32 {
    if app.list_open && !app.home() { panel_width(app) } else { 0.0 }
}

/// A text field framed as a row, in the focus's blue while it has it.
fn framed(input: El, focused: bool) -> El {
    let frame = col().w_full().px(16.0).py(12.0).radius(10.0).fill(Color::WHITE.alpha(0.08));
    frame.border(2.0, if focused { focus_fill() } else { Color::TRANSPARENT }).child(input)
}

/// What the focused row or button is filled with.
fn focus_fill() -> Color {
    oklch(0.52, 0.19, 262.0)
}

/// The time of an event that has started, in the green both apps show.
fn started() -> Color {
    rgb(look::GREEN)
}

/// A colour the apps share, given as RGB.
fn rgb(value: u32) -> Color {
    rune::color::hex(&format!("#{value:06x}")).expect("an RGB colour")
}

/// The row's logo fitted in its box; while it has none, or it has not
/// come, the box with its placeholder.
fn logo(app: &App, item: &Row) -> El {
    let frame = el().w(LOGO_SIZE.0).h(LOGO_SIZE.1).radius(4.0);
    let channel = &item.channel;
    if let Some(pixels) = channel.logo.as_deref().and_then(|url| app.logos.get(url)) {
        return frame.pixels_fit(pixels, SurfaceFit::Fit);
    }
    let muted = tok::theme(true).text_secondary;
    let mark = match channel.placeholder(app.language) {
        Placeholder::Folder => col().child(el().w(12.0).h(5.0).fill(muted)).child(el().w(28.0).h(18.0).fill(muted)),
        Placeholder::Initial(initial) => text(initial).font(INITIAL).color(muted),
    };
    frame.fill(oklch(0.29, 0.03, 265.0)).center().child(mark)
}

/// The note over the video while there is one: a channel that does not
/// open, or the open folder's status while the list shows. What plays and
/// its state are the information panel's.
fn note(app: &App) -> Option<El> {
    let status = app.status_over_video()?;
    // As wide as its text, at most what the list leaves of the window,
    // where it wraps.
    let panel = col().key("note").shrink().px(14.0).py(10.0).radius(10.0).fill(Color::BLACK.alpha(0.6));
    let panel = panel.child(text(status).font(DETAIL).color(tok::theme(true).text).wrap());
    Some(row().pin(Some(beside_list(app) + 24.0), Some(24.0), Some(24.0), None).child(panel))
}
