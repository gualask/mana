#!/usr/bin/env python3
"""Make the app's icons on the TV from the picture beside this file
(icon.png, a square): the icon and the large icon of a webOS app, which
tools/webos/package.py puts in the package.

The picture fills its square to the edges: the TV's launcher rounds the
corners its own way. Its figure sits above the middle, so it is moved down
and the strip left at the top takes the colour of the picture's first row.

Needs ffmpeg. Usage: python3 tools/art/icon.py
"""
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SOURCE = Path(__file__).with_name('icon.png')
# The file of each icon and its side in pixels, as appinfo.json wants them.
ICONS = (('icon.png', 80), ('largeIcon.png', 130))
# How far down the figure is moved, in pixels of the picture.
DOWN = 70


def main():
    centred = f'crop=iw:ih-{DOWN}:0:0,pad=iw:ih+{DOWN}:0:{DOWN},fillborders=top={DOWN}:mode=smear'
    for name, side in ICONS:
        out = ROOT / 'tools/webos' / name
        subprocess.run(['ffmpeg', '-hide_banner', '-loglevel', 'error', '-nostdin', '-y', '-i', str(SOURCE),
                        '-vf', f'{centred},scale={side}:{side}:flags=lanczos,format=rgb24', '-frames:v', '1',
                        '-update', '1', str(out)], check=True)
        print(f'{out}: {out.stat().st_size} bytes')


if __name__ == '__main__':
    main()
