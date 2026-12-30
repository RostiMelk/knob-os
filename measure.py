#!/usr/bin/env python3
"""Has a knob running knob-os play every scenario, and prints what it measured.

The same table as `./sim.sh perf`, which only models it. Takes about 80 seconds.
"""
import glob
import os
import select
import sys
import termios
import time
import tty

ports = sys.argv[1:] or sorted(glob.glob("/dev/cu.usb*") + glob.glob("/dev/ttyACM*") + glob.glob("/dev/ttyUSB*"))
if len(ports) != 1:
    sys.exit(f"Which port? Found: {', '.join(ports) or 'none'}. Usage: measure.py /dev/...")

port = os.open(ports[0], os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
if os.isatty(port):
    tty.setraw(port)
    settings = termios.tcgetattr(port)
    settings[4] = settings[5] = termios.B115200
    termios.tcsetattr(port, termios.TCSANOW, settings)

heard, asked, start = b"", 0.0, time.time()
while not heard.endswith(b"done\r\n") and not heard.endswith(b"done\n"):
    if b"ms per frame" not in heard and time.time() - asked > 1:
        os.write(port, b"m\n")
        asked = time.time()
    if time.time() - start > 180 or (b"ms per frame" not in heard and time.time() - start > 10):
        sys.exit("It doesn't answer. Is knob-os running on it?")
    if select.select([port], [], [], 0.2)[0]:
        new = os.read(port, 4096)
        heard += new
        if b"ms per frame" in heard:
            sys.stdout.write(new.decode(errors="replace"))
            sys.stdout.flush()
