# Development

What you need to work on Mana, how a change is verified and how the
repository is organized. Building and installing on the TV are covered in
[TV app](tv-app.md#building).

## Requirements

- A Mac, the only system tested.
- Rust, pinned with the TV target in
  [rust-toolchain.toml](../rust-toolchain.toml), which rustup installs on its
  own.
- For the TV: zig and `cargo-zigbuild` at the versions in
  [tools/webos/target.py](../tools/webos/target.py), an LLVM `objdump`
  (the macOS one or `llvm-objdump`), and a TV with root and SSH.
- For the lab and the tools: Python 3.11 or later, Node and FFmpeg in the
  PATH; to make the background again
  ([tools/art/background.py](../tools/art/background.py)), libjpeg-turbo's
  `cjpeg` too.

## Desktop app

A beta of the desktop app plays the list of a URL, its folders and
signals through the core's session, decoding in software
([desktop client](architecture.md#desktop-client)); it needs FFmpeg from
Homebrew or `MANA_FFMPEG`, and builds only on the desktop:

```sh
cargo run -p mana-desktop --release -- --list https://lists.example/list.toml
```

The URL can also be typed or pasted in «Settings», where the TV shows its
page for the phone, and is then kept in the app's data folder
(`~/Library/Application Support/Mana` on macOS), with the language chosen
there, and used from then on; `--list` wins for that start only and is not
kept, as `list` in the
[TV's settings](tv-app.md#files-and-settings-on-the-tv). «Automatic»
follows the language the user prefers for the system's interface on macOS
and Windows, elsewhere `LC_ALL`, `LC_MESSAGES` or `LANG`
([locale.rs](../apps/desktop/src/locale.rs)).
The app opens on a home screen, as the TV does, and its keys are the
remote's: the arrows move by a row, Page Up and Page Down by a page, right
goes to «Search» and «Settings»; Enter chooses, and over a video opens the
list, where left and right move by a page, while up and down show and hide
the information panel, right opens the quality menu and left the signals
menu again, as on the TV ([playback](tv-app.md#how-playback-works),
[signals](channel-list.md#playing-a-channel-with-a-source)); Esc goes back
a level, closes a menu or the settings, hides the list, then stops the video;
with the window full screen, which F enters and leaves, it leaves full
screen instead of stopping the video. «Search» finds what
the TV's finds as the text typed in its field grows, its results a level
of rows over those open: Enter plays one, the search stays under what it
played, and Esc closes it. The mouse does what the TV's pointer does: what
it moves over, a row, a button, a row of the settings or an option of a
menu, takes the focus, and a click chooses it as Enter does; a click on
the video opens the list, or closes the list or the menu open over it. The
focus follows the pointer only as it moves, so the rows scrolling under a
pointer at rest leave it where the arrows put it; a row of the settings
does not take it from the field while one types there. Over a full-screen
video the pointer hides after 5 s at rest and shows again as it moves
([pointer.rs](../apps/desktop/src/app/pointer.rs)).

### Rune

The desktop follows Rune's development branch, `dev`; `Cargo.lock` holds the
revision it builds with, and this moves it to the latest:

```sh
cargo update -p rune
cargo test --workspace
```

Rune's API changes often, so an update may need the desktop adjusted. Cargo
applies a dependency's `[patch.crates-io]` only from the workspace root, so
the root `Cargo.toml` repeats Rune's own: after an update, compare them with
those in Rune's `Cargo.toml` and add any it added. The desktop takes Rune
without the default features it has no use for
([apps/desktop/Cargo.toml](../apps/desktop/Cargo.toml)): one Rune adds to its
defaults stays off until it is listed there.

## Lab

Without a TV, the [synthetic lab](local-lab.md) serves synthetic live streams
locally:

```sh
python3 -m dev.lab --api-port 8781 --resolver-port 8782 --media-port 8783
ffplay http://127.0.0.1:8783/public/master.m3u8
```

## Checks

```sh
cargo test
python3 -B -m unittest discover -s dev/lab/tests -v
```

`cargo test` covers the core and the TV app; `cargo test --workspace` adds
the desktop app, which a plain `cargo test` leaves out so that the TV's
build commands do not try to build it for ARM. The tests run session and
playback on a fake backend, and check every
source of `config/examples/`, and every case of `config/examples/rejected/`
against the rule it breaks; the
[player e2e tests](local-lab.md#player-e2e-tests) start the lab, so
`cargo test` needs its [requirements](local-lab.md#start-and-playback). The
lab tests decode with FFmpeg without remote services. Examples and tests use only
loopback and `.invalid` or `.example` domains. For the TV, the package is
what counts: `tools/webos/package.py` stops if the build does not pass its
[checks](tv-app.md#package-checks).

## Structure

```text
crates/core/              shared library: viewing session, HLS live streams, playback, catalog; C shim over FFmpeg
apps/tv/                  TV app (`mana` binary): SDL, renderer, screens, Starfish backend
apps/desktop/             desktop app, beta (`mana-desktop`): Rune window, backend decoding in software
config/examples/          source files of the lab's chains; rejected/: one case per validation rule
schemas/                  JSON Schema of the source files, for editors
tools/webos/              build, checks, package and installation for the TV
tools/art/                the pictures the apps carry, each made from the one beside its script: the background of the screens without a video (background.py makes crates/core/src/look/background.jpg) and the TV's icons (icon.py makes tools/webos/icon.png and largeIcon.png)
dev/lab/                  server, generated media and standalone test clients
dev/tv/                   tests on the TV: clips, sync, channels, live streams, screenshots, CPU profile and costs
docs/                     documentation and work list
private/                  not versioned: FFmpeg and firmware database for the TV, lab
dist/                     not versioned: IPK package and FFmpeg source
```

The crate structure is described in
[Modular architecture](architecture.md#target-structure).
