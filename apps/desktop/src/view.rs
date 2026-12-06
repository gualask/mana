//! The window: the home screen while nothing plays, as on the TV, over
//! the background the TV's screens share, and the settings over it while
//! open (setup.rs); else the video over the whole of it, the list on the
//! left while open, the status at the top while there is something to
//! say. The volume's bar shows at the bottom of both a moment after the
//! volume changes.

use mana_core::catalog::logos::{BOX, Placeholder};
use mana_core::look;
use mana_core::session::State as Viewing;
use mana_core::text;
use rune::tok::{self, TextStyle};
use rune::{Color, Cx, El, GrowthSpec, ScrollSpec, Shape, SurfaceFit, canvas, col, el, oklch, row, text};

use crate::app::{App, Focus, Kind, Note, Row};

mod setup;

const PANEL_WIDTH: f32 = 520.0;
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
/// The volume's bar: its length at 100, its thickness, its distance from
/// the bottom, and the room its number takes, so that the panel keeps its
/// width as the level changes.
const BAR_WIDTH: f32 = 260.0;
const BAR_HEIGHT: f32 = 6.0;
const BAR_BOTTOM: f32 = 56.0;
const LEVEL_WIDTH: f32 = 40.0;
const SPEAKER: f32 = 24.0;

pub fn view(app: &App, _: &mut Cx<App>) -> El {
    let root = match () {
        _ if !app.home() => watching(app),
        _ if app.setup.open => setup::setup(app),
        _ => home(app),
    };
    if app.volume_shown() { root.child(volume(app)) } else { root }
}

/// The home screen: the title, «Search» and «Settings» at the top right,
/// what the list's state says, the rows and the keys.
fn home(app: &App) -> El {
    let t = tok::theme(true);
    let heading = col()
        .gap(4.0)
        .child(text("Mana").font(TITLE).color(t.text))
        .child(text(title(app)).font(NAME).color(t.text_secondary).single_line());
    let buttons = row()
        .gap(12.0)
        .child(button(app, Focus::Search, text!(app.language, "search")))
        .child(button(app, Focus::Settings, text!(app.language, "settings")));
    let top = row().w_full().items_start().child(heading).child(el().grow(1.0)).child(buttons);
    let mut page = col().gap(16.0).child(top);
    if let Some(status) = app.status() {
        page = page.child(text(status).font(DETAIL).color(t.text_secondary).wrap());
    }
    let rows = col().w(HOME_ROWS_WIDTH).grow(1.0).min_h(0.0).child(rows(app));
    let hint = text(text!(app.language, "desktop-home-hint")).font(DETAIL).color(t.text_secondary).wrap();
    screen(app, page.child(rows).child(hint))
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
    row().px(22.0).py(12.0).radius(10.0).fill(fill).child(text(label).font(NAME).color(tok::theme(true).text).single_line())
}

/// What plays, with the list over it while open and the status.
fn watching(app: &App) -> El {
    let video = el().key("video").w_full().h_full().native_surface(&app.surface, SurfaceFit::Fit);
    let mut root = el().w_full().h_full().fill(Color::BLACK).child(video);
    if app.list_open {
        root = root.child(list(app));
    }
    if let Some(status) = status(app) {
        root = root.child(status);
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

fn list(app: &App) -> El {
    let t = tok::theme(true);
    let heading = row().w_full().px(16.0).pb(12.0).child(text(title(app)).font(HEADING).color(t.text).single_line());
    let scroll = rows(app);
    let hint = text(text!(app.language, "desktop-hint")).font(DETAIL).color(t.text_secondary).wrap();
    col()
        .key("panel")
        .absolute(0.0, 0.0)
        .w(PANEL_WIDTH)
        .h_full()
        .min_h(0.0)
        .pt(24.0)
        .px(12.0)
        .pb(16.0)
        .gap(8.0)
        .fill(oklch(0.17, 0.02, 265.0).alpha(0.9))
        .child(heading)
        .child(scroll)
        .child(el().px(16.0).child(hint))
}

/// The level shown, by kind, with the focused row's place among its rows.
fn title(app: &App) -> String {
    let level = app.levels.top();
    let (focus, count) = ((level.focus + 1).min(level.rows.len()), level.rows.len());
    match &level.kind {
        Kind::List => text!(app.language, "channels-header", focus = focus, count = count),
        Kind::Folder(folder) => {
            text!(app.language, "channels-folder-header", folder = folder.title(app.language).as_ref(), focus = focus, count = count)
        }
        Kind::Signals(event) => format!("{} · {} · {focus}/{count}", text!(app.language, "signals-title"), event.title(app.language)),
    }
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
    line.child(names(item, secondary))
}

/// The row's time when it is an event, its title, and its detail below,
/// in `secondary` with the time unless the event has started.
fn names(item: &Row, secondary: Color) -> El {
    let t = tok::theme(true);
    let mut title = row().gap(12.0).items_center();
    if let Some(time) = &item.time {
        title = title.child(text(time.clone()).font(NAME).color(if item.started { started() } else { secondary }));
    }
    title = title.child(text(item.title.clone()).font(NAME).color(t.text).single_line());
    col().gap(2.0).child(title).child(text(item.detail.clone()).font(DETAIL).color(secondary).single_line())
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
    let Some(channel) = item.channel() else { return frame };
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

/// The name and the state of what plays, with the list open or while there
/// is something to say: hidden over a video that plays, as a static panel
/// can mark an OLED screen.
fn status(app: &App) -> Option<El> {
    let t = tok::theme(true);
    let playing = app.session.stats().is_some_and(|stats| stats.state == Viewing::Playing);
    if !app.list_open && playing && matches!(app.note, Note::None) {
        return None;
    }
    let (name, status) = (app.playing(), app.status());
    if name.is_none() && status.is_none() {
        return None;
    }
    let mut panel = col()
        .key("status")
        .absolute(if app.list_open { PANEL_WIDTH + 24.0 } else { 24.0 }, 24.0)
        .px(14.0)
        .py(10.0)
        .gap(4.0)
        .radius(10.0)
        .fill(Color::BLACK.alpha(0.6));
    if let Some(name) = name {
        panel = panel.child(text(name).font(NAME).color(t.text));
    }
    if let Some(status) = status {
        panel = panel.child(text(status).font(DETAIL).color(t.text_secondary));
    }
    Some(panel)
}

/// The volume as TVs show it: a speaker, a bar as long as the level and
/// the level's number; while muted, the speaker crossed, the bar grey and
/// the word instead of the number.
fn volume(app: &App) -> El {
    let t = tok::theme(true);
    let (level, muted) = (app.volume.level(), app.volume.muted());
    let color = if muted { t.text_secondary } else { t.text };
    let label = if muted { text!(app.language, "desktop-muted") } else { level.to_string() };
    let label = row().min_w(LEVEL_WIDTH).justify_end().child(text(label).font(NAME).color(color).single_line());
    let panel = row()
        .key("volume")
        .px(18.0)
        .py(12.0)
        .gap(14.0)
        .items_center()
        .radius(12.0)
        .fill(Color::BLACK.alpha(0.6))
        .child(canvas(speaker(muted, color)).w(SPEAKER).h(SPEAKER))
        .child(volume_bar(level, muted))
        .child(label);
    // Centred in what the list over the video leaves of the window.
    let left = if app.list_open && !app.home() { PANEL_WIDTH } else { 0.0 };
    row().pin(Some(left), None, Some(0.0), Some(BAR_BOTTOM)).justify_center().child(panel)
}

/// A bar as long as the volume's `level`, grey while `muted`.
fn volume_bar(level: u32, muted: bool) -> El {
    let filled = if muted { oklch(0.45, 0.0, 0.0) } else { oklch(0.72, 0.15, 262.0) };
    el().w(BAR_WIDTH)
        .h(BAR_HEIGHT)
        .radius(BAR_HEIGHT / 2.0)
        .fill(Color::WHITE.alpha(0.2))
        .child(el().w(BAR_WIDTH * level.min(100) as f32 / 100.0).h_full().radius(BAR_HEIGHT / 2.0).fill(filled))
}

/// A speaker in a box of `SPEAKER` points: its body and cone, then two
/// waves, or a cross while muted.
fn speaker(muted: bool, color: Color) -> Shape {
    let shape = Shape::new().fill(vec![[3.0, 9.0], [8.0, 9.0], [13.0, 4.0], [13.0, 20.0], [8.0, 15.0], [3.0, 15.0]], color);
    if muted {
        return shape.stroke(vec![[16.5, 9.0], [22.5, 15.0]], 2.0, color).stroke(vec![[22.5, 9.0], [16.5, 15.0]], 2.0, color);
    }
    let wave = |radius: f32| -> Vec<[f32; 2]> {
        (-4..=4).map(|i| (i as f32 * 0.16).sin_cos()).map(|(sin, cos)| [10.0 + radius * cos, 12.0 + radius * sin]).collect()
    };
    shape.stroke(wave(6.5), 2.0, color).stroke(wave(10.5), 2.0, color)
}
