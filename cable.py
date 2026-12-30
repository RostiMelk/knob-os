#!/usr/bin/env python3
"""Asks a knob running knob-os for something, over its cable.

  cable.py measure     prints how long the frames of every scenario took, from
                       a knob that runs `./build-knob.sh measure`: the same
                       table as `./sim.sh perf`, which only models it. Takes
                       a few minutes.
  cable.py shot FILE   saves what's on the screen as a PNG, round like the glass
"""
import glob
import os
import re
import select
import struct
import sys
import termios
import time
import tty
import zlib

SIDE = 360


def connect():
    ports = sorted(glob.glob("/dev/cu.usb*") + glob.glob("/dev/ttyACM*") + glob.glob("/dev/ttyUSB*"))
    ports = [os.environ["KNOB_PORT"]] if "KNOB_PORT" in os.environ else ports
    if len(ports) != 1:
        sys.exit(f"Which port? Found: {', '.join(ports) or 'none'}. Say it with KNOB_PORT=/dev/...")
    port = os.open(ports[0], os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
    if os.isatty(port):
        tty.setraw(port)
        settings = termios.tcgetattr(port)
        settings[4] = settings[5] = termios.B115200
        termios.tcsetattr(port, termios.TCSANOW, settings)
    return port


def listen(port, first, last, seconds, command=None, hear=lambda new: None):
    """Until what starts with `first` ends with `last`, unless nothing comes for so
    many seconds. Opening the cable restarts the knob, so it repeats the command
    until there's an answer."""
    heard, asked, lately = b"", 0.0, time.time()
    while not re.search(last, heard):
        answers = first in heard
        if command and not answers and time.time() - asked > 1:
            os.write(port, command + b"\n")
            asked = time.time()
        if time.time() - lately > (seconds if answers else 10):
            sys.exit("It doesn't answer. Is knob-os running on it?")
        if select.select([port], [], [], 0.2)[0]:
            new = os.read(port, 65536)
            heard += new
            if first in heard:
                lately = time.time()
                hear(new)
    return heard


def shot(port, file):
    # Whatever it says while it starts, and the clock's first moments.
    time.sleep(3)
    heard = listen(port, b"tile ", rb"whole picture", 20, b"picture")
    screen, at = bytearray(SIDE * SIDE * 4), 0
    while part := re.compile(rb"tile (\d+) (\d+) (\d+) (\d+)\r?\n").search(heard, at):
        x0, y0, x1, y1 = map(int, part.groups())
        at = part.end() + (x1 - x0) * (y1 - y0) * 2
        for i, (color,) in enumerate(struct.iter_unpack(">H", heard[part.end():at])):
            x, y = x0 + i % (x1 - x0), y0 + i // (x1 - x0)
            # What's sent outside the round glass is only there because it's
            # sent in boxes.
            far = ((x + 0.5 - SIDE / 2) ** 2 + (y + 0.5 - SIDE / 2) ** 2) ** 0.5
            seen = round(min(max(SIDE / 2 + 0.5 - far, 0), 1) * 255)
            rgb = (color >> 11) * 255 // 31, (color >> 5 & 63) * 255 // 63, (color & 31) * 255 // 31
            struct.pack_into("4B", screen, (y * SIDE + x) * 4, *rgb, seen)
    rows = b"".join(b"\0" + screen[y * SIDE * 4:][:SIDE * 4] for y in range(SIDE))
    chunk = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    with open(file, "wb") as out:
        out.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", SIDE, SIDE, 8, 6, 0, 0, 0)))
        out.write(chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))
    print(f"Saved {file}")


def measure(port):
    def show(new):
        sys.stdout.write(new.decode(errors="replace"))
        sys.stdout.flush()

    listen(port, b"ms per frame", rb"done\r?\n", 60, hear=show)


asked = sys.argv[1:]
if asked == ["measure"]:
    measure(connect())
elif len(asked) == 2 and asked[0] == "shot":
    shot(connect(), asked[1])
else:
    sys.exit(__doc__)
