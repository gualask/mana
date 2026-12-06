# Mana development — preparation of 15 November 2026, scope live streams on a rooted TV since 16 November

## Next steps

The desktop app is a beta when its screens do what the TV's do; packages and the mouse come later.

- [x] Show the desktop volume as a bar — done when +, − and M show for 2 s, at the bottom centre, a panel with a speaker drawn from shapes, a bar as long as the level and its number, the bar grey and «Muted» instead of the number while muted, and the status panel no longer says the volume.
- [x] Open the desktop on a home screen, over a background shared with the TV — done when the desktop starts on a home screen with the list's channels and «Search» and «Settings» reached as on the TV, and the home screens of both draw the same light abstract background, one image of ours in the repository.
- [x] Give the desktop the TV's settings — done when «Settings» shows the list's URL and state, takes a new URL typed or pasted in a text field, updates the list again with «Update list» and fixes the language as the TV's does; `--list` still works.
- [x] Search on the desktop — done when «Search» narrows, as the text typed grows, the list's channels and the events of the folders' saved copies as the TV's does, Enter plays a result and Esc closes the search.
- [x] Give the desktop the TV's information panel — done when up and down over a video show and hide the channel, state, quality, formats and viewing time, the panel shown while a viewing starts or is paused, as on the TV.
- [ ] Give the desktop the TV's quality menu — done when right over a live stream offering more than one quality opens «Auto» and its heights, highest first, and choosing one plays it.
- [ ] Open the signals with left on the desktop — done when left over a video opens the signals of the channel or event playing, when its source gives several, as on the TV.
- [ ] Build the desktop app — done when `apps/desktop` on the Mac plays a lab live stream and a clip with synchronized audio, measured with `dev/tv/avsync.py`, the channel list scrolls over the video at 50 fps, and `.local/rune-ui/` is deleted ([desktop client](architecture.md#desktop-client)).

## Open questions

None for now.
