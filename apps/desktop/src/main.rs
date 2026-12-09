//! Mana on the desktop, a beta: the channel list of a URL, its folders
//! and signals, played through the core's viewing session by a backend
//! that decodes in software (backend/). The list's URL is typed in the
//! settings, as the phone sends it to the TV, and kept for the next
//! starts; one given with `--list URL` wins for that start only, as
//! `list =` in the TV's settings file.
//!
//! It opens on a home screen, as the TV does. Keys: ↑ ↓ move by a row,
//! Page Up and Page Down by a page, → and ← go to «Search» and «Settings»
//! and back; Enter chooses, opens the settings, and over a video opens the
//! list, where ← → move by a page, and ← opens the signals of what plays,
//! when its source gives several; Esc goes back a level, closes a menu or
//! the settings, hides the list, stops the video; Space pauses and resumes
//! from the live point, + and − change the volume, M mutes it. The mouse
//! gives the focus to what it moves over and a click chooses it, as the
//! TV's pointer does (app/pointer.rs).

mod app;
mod awake;
mod backend;
mod locale;
mod view;

use std::path::PathBuf;
use std::sync::OnceLock;

use rune::{AppSpec, Chrome, FrameEncoded, FrameOutcome, FramePresented, KeyEvent, Tx, Waker};
use url::Url;

use app::App;
use backend::Screen;

/// What measures the pictures' way to the screen, for Rune's frame hooks,
/// which are given no state.
static SCREEN: OnceLock<Screen> = OnceLock::new();

fn main() {
    // Narrower, the list over the video, as wide as its line of keys,
    // would leave the notes beside it no room.
    let min_size = Some((1024.0, 576.0));
    let spec = AppSpec { setup: Some(setup), poll: Some(poll), on_key: Some(on_key), min_size, ..AppSpec::new("Mana", (1280.0, 720.0), start, view::view) };
    // A standard titled window: under a full-size titlebar, full screen put
    // two of its buttons off the screen.
    rune::App::new(spec)
        .chrome(Chrome { full_size_content: false, ..Chrome::DEFAULT })
        .on_frame_encoded(drawn)
        .on_frame_presented(presented)
        .run();
}

fn start() -> App {
    let args = rune::extra_args();
    let list = args.iter().position(|a| a == "--list").and_then(|at| args.get(at + 1)).and_then(|url| Url::parse(url).ok());
    App::new(&data_dir(), list)
}

fn setup(app: &mut App, waker: Waker) {
    app.surface.set_waker(waker);
    let _ = SCREEN.set(app.screen.clone());
}

fn drawn(frame: &FrameEncoded) {
    if let (FrameOutcome::Drawn, Some(screen)) = (frame.outcome(), SCREEN.get()) {
        screen.drawn(frame.seq());
    }
}

fn presented(frame: &FramePresented) {
    if let Some(screen) = SCREEN.get() {
        screen.presented(frame.seq(), frame.presented_at());
    }
}

fn poll(app: &mut App, _clock: f64, tx: &mut Tx) -> bool {
    app.poll(tx)
}

fn on_key(app: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    app.on_key(event, tx)
}

/// Where the list, its copies, the language chosen and the device
/// identifier are kept, as each system wants an app's data.
fn data_dir() -> PathBuf {
    let home = || std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    if cfg!(target_os = "macos") {
        home().join("Library/Application Support/Mana")
    } else if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default().join("Mana")
    } else {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".local/share")).join("mana")
    }
}

