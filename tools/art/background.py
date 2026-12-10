#!/usr/bin/env python3
"""Make the background of the screens without a video from the picture
beside this file (background.png, 3840×2160), shared by the TV and the
desktop.

The picture is mirrored and cut so that the drop and the dog's eyes stand
in the part of the home screen that its list leaves free, on the right. It
is darkened, the shadows more than the lights, so that the rows and what
has the focus stand out, and made as large as the TV draws its screens: a
larger one would only take more memory. It is saved as a JPEG with the
colour at full resolution, a quarter of a megabyte where a PNG takes four
times as much: at this quality the dark parts show no blocks on the TV.

Needs ffmpeg and cjpeg (libjpeg-turbo).
Usage: python3 tools/art/background.py [OUT.jpg]
"""
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SOURCE = Path(__file__).with_name('background.png')
OUT = ROOT / 'crates/core/src/look/background.jpg'
# What is kept of the mirrored picture: width, height, left and top.
CUT = (3300, 1856, 0, 200)
# The size of the TV's screens.
WIDTH, HEIGHT = 1920, 1080
# Each channel, from 0 to 1, is raised to GAMMA and multiplied by GAIN.
GAMMA, GAIN = 1.7, 0.9
# cjpeg's quality, from 0 to 100.
QUALITY = 92


def main():
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else OUT
    darker = f'255*pow(val/255,{GAMMA})*{GAIN}'
    filters = ['hflip', 'crop={}:{}:{}:{}'.format(*CUT), f'scale={WIDTH}:{HEIGHT}:flags=lanczos', 'format=rgb24',
               f"lutrgb=r='{darker}':g='{darker}':b='{darker}'"]
    pixels = subprocess.run(['ffmpeg', '-hide_banner', '-loglevel', 'error', '-nostdin', '-i', str(SOURCE),
                             '-vf', ','.join(filters), '-frames:v', '1', '-c:v', 'ppm', '-f', 'image2pipe', '-'],
                            capture_output=True, check=True).stdout
    # 1x1: the colour is not subsampled.
    subprocess.run(['cjpeg', '-quality', str(QUALITY), '-sample', '1x1', '-optimize', '-outfile', str(out)],
                   input=pixels, check=True)
    print(f'{out}: {out.stat().st_size} bytes')


if __name__ == '__main__':
    main()
