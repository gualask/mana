# Mana's modular architecture

Project direction of 15 November 2026. The agreed requirement is a player
that can be extended through configuration: everything that can be expressed
by composing capabilities already available must stay in the source files. New
inputs, resolvers and protocols must have distinct extension points.

This document defines the structure, the contracts and the responsibilities.
The workspace contains the shared library `mana-core` and the [TV
app](tv-app.md). Channels of the channel list name sources, which the
session resolves when they open; `.stream` files and channel URLs are
played as they are. The source file is defined in [Configuration and
extensions](configuration.md), with what is still to be built.

## Requirements and evidence

| Need | Evidence and consequence |
|---|---|
| New sources mostly through source files | Endpoints, mappings and flows must compose registered capabilities |
| Different inputs and chains of resolvers | [Synthetic scenarios](../dev/lab/scenarios.py): JSON, embedded data, iframe, encrypted envelope and binary session |
| Algorithms without implicit network logic | [Lab decoders](../dev/lab/codecs.py): decoders without network access, usable by the tests |
| TV and desktop apps, automated tests | Same session service; each client has its own presentation and video backend |
| Alternatives and temporary links | [Integration tests](../dev/lab/tests/test_lab.py): denial, fallback, expiry and new resolution |
| Lightweight app | One process; one shared library and one app per client |

## Chosen shape and alternatives

| Shape | Advantage | Cost or limit |
|---|---|---|
| Complete clients for each protocol | Fast early trials | Repeats transport, errors and lifecycle |
| Dynamic plugins with a general script runtime | Each extension can supply a program | One more execution and distribution environment to maintain |
| Modular monolith with recipes and ports/adapters | Shared engine and isolated variations | A missing capability needs code and a compatible version of the app |

The third shape is the chosen one. The code is a modular monolith organised by
capability (`live`, `playback`, `catalog`), with an application service,
`session`, that depends on the capabilities and not the other way round. The
apps are separate crates because TV and desktop do not build for the same
target: gpui and Rune do not run on 32-bit ARM with OpenGL ES 2, and Starfish
exists only on webOS. The language stays Rust; zig serves only as C compiler
and as linker for the TV's glibc 2.28.
Plugins loadable at
runtime may be evaluated when a concrete requirement for independent
distribution emerges. Source files may be added without recompiling
if all the capabilities they require are already in the binary.

## Common contract

Clients use three asynchronous operations, all cancellable:

```text
catalogue(source, cursor?) → Page<CatalogItem>
sources(item_ref)          → List<StreamCandidate>
resolve(candidate_ref)     → PlayableStream
```

The application uses the engine to resolve the intermediate steps, and
`playback` to check the resource and the capabilities before returning
`PlayableStream`. The engine can therefore produce a resolved resource without
importing the backend. References keep a stable source and identity; they do
not use the signed URL as ID. The types below are the proposed model, not
existing Rust signatures.

| Type | Responsibility and data |
|---|---|
| `CatalogItem` | ID with source namespace, event/channel type, title, group/category, time and status when available, reference to the detail |
| `StreamCandidate` | Stable ID within the event's context, label, declared language/quality, reference to the resolver and input to resolve |
| `ResolutionOutcome` | Internal outcome of a resolver: resolved media resource or next candidate to resolve; failure uses `Failure` |
| `PlayableStream` | Concrete media resource, detected protocol, HTTP policy for manifests/segments/keys, known or unknown expiry, opaque reference for renewal |
| `MediaInfo` | Container, codecs, tracks and quality actually detected; they can be unknown before the probe |
| `Page<T>` | Items and optional cursor, independent of the site's pagination |
| `Failure` | Structured code, phase, source/stream, optional HTTP status, diagnostic context without tokens |

An iframe is an input to resolve; it is not handed to the decoder as an HLS
stream. What the media is comes from the response itself, not from a format
the provider declares. Missing metadata stays absent: language, quality,
availability or expiry are not invented.

A provider's internal structure stays in its opaque context. The UI knows
only these models and the outcomes of the operations.

### Step-by-step resolution

A resolver receives a candidate and returns one of two internal outcomes:

```text
ResolutionOutcome = MediaResource(resource) | NextCandidate(candidate)
```

With `NextCandidate`, the engine selects the resolver again from the registry
and continues the chain. With `MediaResource`, the application passes the
resource to `playback` to check it before handing `PlayableStream` to the
client. The resolver is a flow of the source file, and the UI does not know
the intermediate steps.

The engine checks dynamic cycles and depth within the context of the single
resolution, and applies a total budget of steps/requests even when the
intermediate URLs change. Each step keeps the candidate's identity and the
references to the context, and respects the HTTP scopes of the new host.
The split of the recipes and a synthetic example are described in the
[Configuration and extensions](configuration.md#composable-resolvers) rules.

## Modules and decision ownership

| Module | Owns | Change it isolates |
|---|---|---|
| `session` | The current viewing, one at a time; the candidates of a source's item, asked for on a thread of their own, and the one the viewer chose, or the item's only one, resolved and played; reopening, and giving a refused stream anew, with their limits; where the segments of a source's stream are downloaded, from its `segment` flow, for the first resolution and every renewal; the viewing state (`State`) and what the screens show of it, merged for the clients | Viewing rules shared between clients |
| `live` | The stream to play at a known URL (`Playable`: a `.stream` file, a channel's URL, a source's resolution), HLS client; where each media segment is downloaded, through the `SegmentUrl` port the session fills from the source, asked once per segment, the listed URL when it gives none; reports interruptions without deciding | Stream protocols and formats |
| `source` | Source files: their contract, the vocabulary of their steps and the checks before use; the engine that runs them, with its limits and outcomes, the network given by the caller, none for the `segment` flow | Providers, written as data |
| `playback` | Demux with FFmpeg, timeline, pacing on the presented frame, silence; `Backend` and `Input` ports | Media formats and each client's decoders |
| `catalog` | Channel lists as models for the UI, each channel with the source to play, or the item whose signal the viewer chooses (`Play::Signals`), or the reason why it cannot be played; the folders of the sources' catalogues, with each one's last failure and what the screens say of it (`Folders::status`); saved copy and update of the list from a URL, with queued downloads and the URL chosen by the user, accepted only if the list is valid TOML; logo thumbnails, downloaded once and kept on disk; device identifier | List formats and their lifecycle |
| `net` | TLS and roots, timeouts, User-Agent, responses rejected beyond the limit set by the reader (playlists, keys and segments in `live::hls`), URLs without tokens in the log; headers and CA of the single source, with credentials sent only to the origins the source names; maximum length of a value in a request line (`MAX_LINE_VALUE`), for URLs and headers | HTTP transport |
| `look` | What the screens of both apps share of their look: the background of the screens without a video, made by [background.py](../tools/art/background.py), the green of what is under way (`GREEN`) and the loader over a video waiting for its first frame (`look::loader`) | The look common to the apps |
| `language` | English and Italian: the language in use, from the viewer's choice kept in the data folder, else the device's locale code (the TV's, the system's on the desktop), else English; the Fluent catalogs with every text the apps show (`en.ftl`, `it.ftl`, built into the binary) and `text!`, which reads them; the lines of keys, each key in brackets (`[OK] select`), which `keys` splits into commands for the apps to draw as key caps; `Localized`, which every error shown on a screen implements, each in the module that owns it, its `Display` the English text for the log | Languages of the interface and their texts |
| `apps/tv` | Composition, screens (their texts in the core's catalogs), SDL, Starfish backend, reading the TV's locale (luna on webOS, `LC_ALL`, `LC_MESSAGES` or `LANG` on the desktop build), settings file, page for the phone, automated trials | Remote control, screens and webOS integration |

Decisions on reopening and new resolution belong to `session`
([reopen.rs](../crates/core/src/session/reopen.rs)): `live` reports typed
interruptions (token rejected, stalled playlist, unsupported features, failed
source), and `playback` reports how an opening ended (end, too long without
data) or typed errors (unsupported codec, decoder fault). The backend owns
buffers and decoders. Channel change and stop return at once: the threads of
the previous viewing end on their own at their next check, and the new viewing
opens its own backend only after the previous one has released its own; a
viewing stopped in the meantime opens none. This way a request stuck on the
network does not block the remote control; only exiting the app waits for the
threads, within a limit. The policy is the same for every source.

Protocol-specific context belongs to the provider or resolver instance, with
source/session scope. Cookies and connections belong to the transport, with
explicit scopes. Temporary parameters and tokens stay in memory. There is
currently no DB, nor any operation that must coordinate several persistent
stores.

## Allowed dependencies

```text
language → files, log          net → language          log, files, adts, clock, look → nothing
source   → net, clock, language, log
playback → adts, language, log
live     → playback (Input only), net, adts, language, log
catalog  → source, live (Playable), net, files, language, log
session  → source, live, playback, net, clock, language, log
apps     → session, catalog, look, clock, language, log,
           playback (the Backend port, its formats, Settings; the desktop also ffmpeg::decoder),
           source (Selection only), live (hls::assume_aes_instructions, the TV only)
```

`net` depends on `language` only because its errors reach the screens.
[dependencies.rs](../crates/core/tests/dependencies.rs) holds this table
and checks it at every `cargo test` against what the sources name, tests
left out: `crate::…` in each module of the core, `mana_core::…` in the
apps.

No core module imports an app. The core has no `cfg(webos)` and no Unix-only
code: the platform is decided by `apps/tv/build.rs`, while the core's
`build.rs` only chooses which FFmpeg to link. The CPU's AES instructions are
also detected by the app (`platform::use_aes_instructions`, from
`HWCAP2_AES`): the core uses them only after `hls::assume_aes_instructions`.
The backend is chosen in one place, in each app's composition
(`platform::open_backend` on the TV).
The folder for persistent data is also decided by the app
(`platform::DATA_DIR`), which passes it to `catalog::update`.
The contract between `live` and `playback`, `playback::Input`, is defined by
its consumer.

## Target structure

Tree of the crates; the other folders of the repository are described in
[Development](development.md#structure).

```text
Cargo.toml                  # workspace
crates/core/                # mana-core: no platform dependency; of the screens, only their texts and shared look
  build.rs                  # shim and FFmpeg: bundled for the TV, MANA_FFMPEG or Homebrew on the desktop
  src/
    session/                # viewing, its guard against 30 s without pictures (guard.rs), reopening (reopen.rs, its policy and budget in reopen/policy.rs), viewing state and merged statistics (stats.rs), what the information panel says and when it shows (info.rs), the quality menu's options and focus (quality.rs), the signals menu: the source asked, the signal in use and those failed (signals.rs)
    live/                   # playable.rs (a stream to play), hls/ (playlist, openings, downloader, variant choice, progress, the time variants share, stream to the demuxer, the stop of an opening, segments, AES-128 decryption, packed audio, continuous TS stream, MPEG-TS packets)
    playback/               # ports, demux, reader (demux thread), feeder/ (one opening, feeding, the audio with its silence, presentation), timeline, silence, ffmpeg/ (wrapper, and the C shim: shim.c with probe.c and mp4.c, transcoder.c for MPEG audio to AAC), fake.rs for the tests
    source/                 # source files: contract (mod.rs), reading (reading.rs), templates (template.rs), errors (error.rs), vocabulary (operation.rs, read from the file in operation/read.rs), checks (validate.rs, recipe calls in validate/calls.rs), engine (run/: flows and limits, failures, values and templates, operations, with list.map, the formats they read and AES in ops/)
    catalog/                # channels, M3U lists, TOML list (list.rs, its errors in list/error.rs), update and chosen URL (update.rs), copies on disk (update/copies.rs), the list's state and a download's outcome as the screens say them (update/state.rs), on-demand catalogue queue and in-memory event cache (folder.rs), search across the active list and current events (search.rs), logo thumbnails (logos.rs, kept on disk by logos/cache.rs), device identifier
    language/               # Fluent catalogs (en.ftl, it.ftl) and text! (mod.rs), the viewer's choice and the language in use (choice.rs); tests.rs checks the catalogs against every text! in the workspace
    look.rs                 # the background of the screens without a video (look/background.jpg) and the loader (look/loader.rs), shared by both apps
    net.rs, log.rs, adts.rs, clock.rs (local time of events, with clock.c, and RFC 3339 dates), files.rs (files of the data folder written whole)
apps/
  tv/                       # mana-tv, binary `mana`
    build.rs                # cfg(webos), crash.c, linker arguments of the binary
    src/
      main.rs               # composition and event loop
      screens/              # home screen (home.rs), Settings (setup.rs), language in use (language.rs), arrival of the list (list_updates.rs), playing what is chosen (play.rs), folders open (folders.rs), search (search.rs, with its keyboard in search/keyboard.rs), signals menu drawn (signals_menu.rs), over the video (video.rs, with the information panel in info.rs and the loading indicator drawn in loader.rs), renderer, text, QR code, channel list, logos in texture slots, pointer zones
      phone/                # page served to the phone while Settings is open: server, minimal HTTP, HTML
      palette.rs            # colours of the screens and of the page
      platform/             # SDL, keys, Magic Remote pointer, TV locale (locale.rs), CPU AES instructions (cpu.rs), Starfish backend, data folder
      settings.rs           # mana.conf in the data folder, then /tmp/mana.conf
      autotest.rs           # automatic start, zapping, interface trial; frame statistics in autotest/frames.rs
  desktop/                  # mana-desktop, beta: state (app.rs, with levels, keys, logos, the status's note, the settings, the search, the signals menu, the volume and the mouse in app/), drawing of the home screen and of the video with the list over it (view.rs, the settings, the search, the loader, the information panel, the quality menu, the signals menu and the volume's bar in view/), backend decoding in software (backend/: video, where pictures are written in pictures.rs and their way to the screen measured in screen.rs, audio, clock)
```

`session` exists because three clients, the TV, the desktop and the
automated trials, start the same viewings. The live policy, once split between
the HLS client and the player and changed in both across eight commits, lives
only in `session`: `live` and `playback` report and do not decide. The fake
backend of `playback` runs feeder, timeline and reopening in `cargo test`
on the Mac. `source` is apart from `live`: "source" there meant the stream
to play, and the contract needs none of the HLS client. The contract tests
on the runtime follow ([Next steps and open questions](todo.md)).

### Desktop client

The desktop app will be distributed for macOS, Windows and possibly Linux:

- **UI** in [Rune](https://github.com/anomalyco/rune), following its
  development branch at the revision `Cargo.lock` holds
  ([updating it](development.md#rune)); gpui is the fallback if Rune fails on Windows. In the trial, the
  list of 5,000 channels holds 1080p50 even when frames pass as bytes, as on
  Windows and Linux.
- **Own backend** on the `playback::Backend` port, so the desktop uses the
  TV's demux, timeline and feeder. FFmpeg decodes video in software, the same
  way on all three systems, into a texture and the audio output. libmpv is
  the fallback if synchronisation costs too much. The decoding is the core's,
  behind its `decoder` feature (`playback/ffmpeg/decoder.c`, with libswscale
  and libswresample), which only the desktop enables; pictures go to
  `NativeSurface` as NV12 when the clock reaches them, ahead by the time
  they take to reach the screen, a late one dropped before it is converted,
  and the audio goes to the system's output through `cpal`, at the app's own
  volume (the level cubed, as mpv's goes). The clock is the sample the
  output plays at the instant `cpal` gives, after its buffer and the
  device's latency (12.9 ms on a MacBook Air's speakers), and pauses at
  the last queued sample for up to [AUDIO_GRACE](../apps/desktop/src/backend/clock.rs).
  After a longer gap it follows wall time until audio anchors it again.
  The output callback holds one lock at a time. At
  1080p50 it takes at most 16 µs of its 10.7 ms buffer, 4 µs with every
  core busy (29 November 2026), so the queue stays behind a mutex. While a video plays the display stays awake, through the
  IOKit assertion mpv and VLC take on macOS. The app is a workspace member left out of the
  `default-members`, so that the TV's commands do not build it for ARM.
- **FFmpeg:** for development, the one from Homebrew or `pkg-config`
  ([build.rs](../crates/core/build.rs)). For distribution, an LGPL build per
  platform, given with `MANA_FFMPEG`, with the components of the
  [TV build](../tools/webos/ffmpeg.py) plus the video decoders.
- **Interface fixtures** (M3U lists, `.stream` files pointing to the lab,
  local logos) will be in `dev/fixtures/`, shared by desktop and TV.

Constraints found in the trial with Rune:

- frames enter `NativeSurface` as bytes, which on macOS Rune copies into a
  new IOSurface; on macOS libswscale writes each picture straight into a
  CoreVideo buffer from a pool instead
  ([pictures.rs](../apps/desktop/src/backend/pictures.rs)): 0.26 ms per
  1080p picture against 1.0 ms through bytes;
- each frame sent wakes the window: up to the revision before
  [anomalyco/rune#1141](https://github.com/anomalyco/rune/issues/1141)'s fix,
  on a 60 Hz screen a fifth of a 50 fps clip's frames were never drawn and
  the window had to ask for a frame on every update; with the fix, 400 out of
  400 are drawn without asking, at a median of 19.6 ms apart;
- the channel list declares the version of its rows
  (`virtual_rows_version`), so the layout does not ask for the key of each row
  on every commit; it changes when the rows do, not when the focus moves;
- an image keeps its RGBA bytes while the app holds it: the desktop keeps
  the bytes of 450 of the largest logo thumbnails, about 16 MiB, giving up
  first the one longest away from the focus, which comes back from the copy
  on disk
  ([logos.rs](../apps/desktop/src/app/logos.rs));
- Rune reports when the window's frames reach the screen
  (`App::on_frame_presented`, on macOS Metal, Windows DXGI and Wayland with
  `wp_presentation`, not on X11), not when a picture sent to `NativeSurface`
  does: the presented position of the desktop backend is the time of the
  last picture it pushed, as Starfish reports the last frame shown, and
  the backend pairs each picture with the first frame that drew
  it to measure its way to the screen
  ([screen.rs](../apps/desktop/src/backend/screen.rs)). On a 60 Hz MacBook
  Air it takes about 30 ms, steady: after a slow frame Rune skips a
  refresh or two to empty the frames queued for the display. Before
  [anomalyco/rune#4098](https://github.com/anomalyco/rune/issues/4098)
  was fixed, a window that draws every refresh, as the app's does with
  50 fps pictures and its 100 ms timer, stayed one or two refreshes
  behind after a slow frame, up to 66 ms. In recordings of the window the
  sound comes 3 to 11 ms before the picture, on six of the clip and one of
  the lab's live stream (21 December 2026, `dev/tv/avsync.py`); they leave
  out the output's latency, which brings it later by as much. Without the
  measure it came 50 to 66 ms earlier still;
- Rune's built-in `Player` is of no use: it uses AVFoundation and Media
  Foundation, does not exist on Linux and does not accept Mana's byte stream.

## Extensions and compatibility

The three extension points have distinct contracts:

- Operation of the source files: typed input and output and parameters
  ([operation.rs](../crates/core/src/source/operation.rs)), reused by every
  source; a new meaning is a new operation, never a change of an old one.
- Source and resolver: data, producing common models or the next
  resolution step from the existing operations.
- Media backend: declares the supported formats, codecs and HTTP policies,
  and produces playback events common to the application.

A new API protocol may need a data provider/decoder. A new transport or video
format may need support in `playback` and in the backend. Adding a value to
a source does not enable a codec on the TV.

Reading rejects a source that uses an operation this version does not have,
or breaks a rule of the contract, before it is used: its channels and its
folder stay in the list as unavailable, with the reason, and the rest of
the list is used. There is no compatibility layer between versions: a
source that uses a new operation or field is published only once the app
that reads it is installed. The current session keeps the source it started
with; a new session uses the new one. Binary plugins stay out: a capability missing from
the vocabulary is a new operation in a new version of the app. Sources
arrive with the channel list, from the URL the user chooses on the phone
([Channel list](channel-list.md)).

Outcomes include `upcoming`, `ended`, `no_sources`, `unsupported_host`,
`auth_required`, `challenge_required`, `source_changed`, `network_error`,
`rate_limited`, `media_unsupported`, `access_denied`, `invalid_source`,
`unsupported_capability` and `cancelled`. HTTP 403 is kept as a denial whose
cause may be unknown; `auth_required` is used when there is explicit evidence
that authentication is required. The failure of a stream allows trying
alternatives according to policy, without losing catalogue and
configuration.

## Verification and implementation order

The [Synthetic lab](local-lab.md) is already available: it generates original
media and serves catalogue, resolution, session and failure cases.
Its tests check contracts and FFmpeg decoders, and the
[player e2e tests](local-lab.md#player-e2e-tests) run Mana's list, sources
and session against the same servers.

The operational sequence and the completion criteria are kept in
[Next steps and open questions](todo.md).

The proof of modularity is a concrete change: adding a source with existing
operations changes its source file and the examples; a new operation
changes the vocabulary, its checks and its tests; a new file format changes
the reading.
None of these cases requires site logic in the screens or in the decoder.

The runtime will be separate from the lab's test servers and clients.
