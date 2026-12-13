# Channel list

The channel list of the [TV app](tv-app.md): how it is set, its TOML format
and how a channel with a source is played. Mana contains no channels and
no list URL: each user provides their own.

## Setting it from the phone

The list is a TOML file at a URL, downloaded at every start: it is updated
by editing that file, without a new version of the app. The app immediately
shows the copy saved at the last update in `/media/developer/mana/list/`,
and replaces it with the downloaded one only if it is valid TOML; with no
network and no copy, the home screen says so.

"Settings" ("Impostazioni"), at the top right of the home screen (right
arrow), shows a QR code and the address `http://<TV address>:8080/<code>`,
with the next port if that one is taken and a new code at every opening; the
page, served as long as the screen stays open in the app's language, shows
the URL in use and, with "Change address", a field for the new one. The TV
downloads the list immediately. For valid TOML it saves the list, its URL
and references to the included M3U files together in
`/media/developer/mana/list/snapshot.json`. If parsing fails, the phone
receives the reason and the previous list stays
([phone/](../apps/tv/src/phone/mod.rs),
[update.rs](../crates/core/src/catalog/update.rs)). A `list` in the
[settings](tv-app.md#files-and-settings-on-the-tv) takes precedence over the
URL chosen from the phone, and "Settings" says so. "Update list", in
"Settings", downloads the list in use again without waiting for the next
start.

## Format

```toml
[sources.example]                  # the key is the source's id
[[sources.example.resolve.steps]]
id = "live"
op = "http"
url = "https://tv.invalid/live/{input.item.id|component}.json"
[[sources.example.resolve.steps]]
id = "stream"
op = "stream"
url = "{live.json.video.content_url}"

[[channels]]
name = "Channel 1"
logo = "https://tv.invalid/logos/channel1.png"  # optional, like `group`
source = "example"
id = "channel1"

[[channels]]
name = "Channel 2"
url = "https://tv.invalid/channel2/playlist.m3u8"
header = { "User-Agent" = "…" }  # optional

[[include]]
m3u = "https://lists.invalid/channels.m3u"

[[include]]
source = "example"                 # a folder of its catalogue's items
```

Channels, included M3U lists and folders appear in file order. A channel has `name`
and exactly one of `url` and `source`. A source is a
[source file](configuration.md#source-files) written under
`[sources.NAME]`: NAME is its id, and its name when it gives none. A
channel with a source is an item of it: `title` is the channel's name, and
its other fields (`id` above) are the item's, read as `{input.item.id}`;
`{input.device}` is a UUID created when a channel with a source is first
read and kept in `/media/developer/mana/device`. The source gives the
headers of its requests and streams, so such a channel has no `header`.

An `[[include]]` with `source` puts there a folder, a row with the
source's name. OK opens it: its rows become the items of the source's
catalogue, each a channel of the source, events with a start time first,
by time, which the screens show in the TV's local time, then the others in
the catalogue's order. Back returns to the list.

[Folders](../crates/core/src/catalog/folder.rs) keep catalogues in memory
for two minutes. Opening a folder asks its source if needed. A failure
has the same cooldown. The list and its M3U inclusions still work offline.

Search shows matching channels immediately. Half a second after the first
non-empty query it starts one pass through the missing catalogues of the
current list. The status shows the name of the source being searched.
Results stay visible during the one-second wait between sources. A source may need
several requests to produce its catalogue. Further typing filters locally.
Clearing or closing search drops the queue. Starting playback also cancels
catalogue work, including any remaining steps after an in-flight request.
Opening the channel panel over video does not refresh catalogues.
There is no periodic polling of sources.

The keys are in English: a list written with the Italian keys of the first
versions (`canali` at the root) is refused, with an error that names
`channels`; the other old keys are unknown fields like any other. An
unknown field is ignored; a channel with no name, with both or neither of
`url` and `source`, with a source the list does not define or one that
breaks the contract stays in the list as unavailable, with the reason in
the log ([list.rs](../crates/core/src/catalog/list.rs)); so does the folder
of a source that breaks it, named after the source. A source that uses what
this version of Mana does not have yet is one of these: a list is
published with it only once the app that reads it is installed. An included list
that cannot be downloaded uses its copy, otherwise it is skipped. The
entries of an M3U list can declare headers (`#EXTVLCOPT:http-user-agent=`,
`#EXTVLCOPT:http-referrer=`, `url|User-Agent=…&Referer=…`), sent with every
request of the channel ([m3u.rs](../crates/core/src/catalog/m3u.rs)).

## Playing a channel with a source

A channel whose source has no `sources` flow is its only candidate and
plays at once. Otherwise OK asks the source for the item's candidates and
shows them in a menu, by their `label` or else their `id`, while what was
playing goes on; with a single candidate, it plays at once. The candidate
chosen is resolved and played; an event that has not started yet says
when it starts, since its signals are often not on air before, and an
event already started shows its time in green in the list. An event over
is not listed when its source says so: the catalogue leaves it out with
`list.map`'s `except` ([Configuration](configuration.md#vocabulary)), as
Mana does not guess how long an event lasts. Left opens the
menu again while it plays,
with the one in use marked, to choose another
([session/signals.rs](../crates/core/src/session/signals.rs)).

Mana does not pass to another candidate by itself: one that does not
resolve, or whose stream cannot be opened or plays no more, ends playback,
and the menu opens again with that candidate marked and the reason, while
the source is asked again for the signals, which replace those shown when
they come. Its
stream gives up after 3 network failures a second apart, as Media3 gives up
a playlist, or 10 s after its first attempt, the time to first byte hls.js
allows a manifest, so that a host that is unreachable or never answers
does not hold the screen; a channel
with a URL, or a source's only candidate, is tried until the network is
back, as long as a viewing may go without a new picture: 30 s, whatever
the cause, then it ends
([HLS live edge cases](hls-cases.md#errors-and-fallback)). A refused stream has the same candidate resolved again, the event's
signals read again first, within the budget of reopenings
([HLS live edge cases](hls-cases.md#errors-and-fallback)).

A source whose playlists list segments that answer an error, with their
real location in the query, gives a `segment` flow, which rewrites each
segment's URL before it is downloaded ([Configuration](configuration.md#segments)).
