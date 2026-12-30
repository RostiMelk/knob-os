"""Makes the sounds of Ambiance from recordings: two minutes of each that end
where they begin, as an MP3 whose frames all stand alone. `house::sounds` has
speakers play them over and over.

  python3 loop.py [name...]   needs numpy and ffmpeg (or FFMPEG=/path/to/it)

Where they come from is in CREDITS.md.
"""
import os
import re
import subprocess
import sys
from pathlib import Path

import numpy as np

HERE = Path(__file__).parent
FFMPEG = os.environ.get("FFMPEG", "ffmpeg")
RATE, FRAME, FRAMES = 48_000, 1152, 5_000
LONG = FRAME * FRAMES
BYTES = 480
LOUD = -23.0

ARCHIVE = "https://archive.org/download/"
# Which recording, and from which second. How many seconds its end and its start
# go over into each other. How much to even out how loud it is: waves shouldn't be.
SOUNDS = {
    "rain": ("aporee_54335_62155/PluiependantlanuitSerrinhaORTF2239242044560264BR2108310248kHz20min.mp3", 25, 8, 1),
    "waves": ("aporee_37577_43022/MarenCaletaPortales.mp3", 25, 8, 0),
    "surf": ("aporee_38754_44272/MarenlasrocasVeracruzL171118T04.mp3", 25, 8, 0),
    "stream": ("aporee_57001_65198/RiverLowtherstereo.WAV", 0.2, 6, 1),
    "wind": ("aporee_34703_39899/CapsPloumanachwindonthrees.wav", 25, 8, 0.4),
    "fire": ("aporee_48276_54907/fireplaceforest.wav", 22, 6, 0.5),
    "noise": None,
}


def run(args, given=b""):
    done = subprocess.run([FFMPEG, "-hide_banner", *args], input=given, capture_output=True)
    if done.returncode:
        sys.exit(done.stderr.decode()[-600:])
    return done


def recording(source, start, long):
    # Nothing below 35 Hz is rain: it's wind on the microphone, or traffic.
    raw = run(["-v", "error", "-ss", str(start), "-t", str(long / RATE), "-i", source, "-af", "highpass=f=35,highpass=f=35",
               "-ac", "2", "-ar", str(RATE), "-f", "f32le", "-"]).stdout
    return np.frombuffer(raw, np.float32).reshape(-1, 2).astype(np.float64)


def noise():
    """Brown noise, a little different in each ear. It goes round by itself."""
    hertz = np.fft.rfftfreq(LONG, 1 / RATE)
    size = np.where(hertz > 25, 1 / np.maximum(hertz, 25), 0)
    random = np.random.default_rng(7)
    both, one, other = (np.fft.irfft(size * np.exp(2j * np.pi * random.random(len(hertz))), LONG) for _ in range(3))
    x = np.stack([both + 0.6 * one, both + 0.6 * other], 1)
    return x / x.std()


def level(x, over):
    """How loud it is around each moment, round the loop."""
    power, n = (x**2).mean(1), int(over * RATE)
    total = np.concatenate([[0], np.cumsum(np.concatenate([power[-n:], power, power[:n]]))])
    middle = np.arange(len(x)) + n
    return np.sqrt((total[middle + n // 2] - total[middle - n // 2]) / (n // 2 * 2)) + 1e-9


def closed(x, over):
    """Ends where it begins: what comes after the end goes over into the start."""
    x = x[: LONG + over]
    if len(x) < LONG + over:
        sys.exit(f"{(LONG + over - len(x)) / RATE:.1f} s too short")
    part = np.linspace(0, np.pi / 2, over)[:, None]
    loop = x[:LONG].copy()
    loop[:over] = x[:over] * np.sin(part) + x[LONG:] * np.cos(part)
    return loop


def loudness(x):
    says = run(["-f", "f32le", "-ar", str(RATE), "-ac", "2", "-i", "-", "-af", "ebur128", "-f", "null", "-"], x.astype(np.float32).tobytes()).stderr
    return float(re.findall(rb"I:\s+(-?[\d.]+) LUFS", says)[-1])


def tame(x, most):
    """Takes sudden peaks down without anyone hearing it."""
    n = int(0.004 * RATE)
    peak = np.abs(x).max(1)
    held = np.lib.stride_tricks.sliding_window_view(np.concatenate([peak[-n:], peak, peak[:n]]), 2 * n + 1).max(1)
    gain = np.minimum(1, most / held)
    soft = np.hanning(2 * n + 1)
    gain = np.convolve(np.concatenate([gain[-n:], gain, gain[:n]]), soft / soft.sum(), "valid")
    return x * gain[:, None]


def frames(x):
    # Three times over, to take the middle one: whatever comes before and after
    # a frame then is what will.
    given = np.tile(x, (3, 1)).astype(np.float32).tobytes()
    mp3 = run(["-v", "error", "-f", "f32le", "-ar", str(RATE), "-ac", "2", "-i", "-", "-c:a", "libmp3lame", "-b:a", "160k",
               "-reservoir", "0", "-write_xing", "0", "-id3v2_version", "0", "-f", "mp3", "-"], given).stdout
    assert mp3[:2] == b"\xff\xfb" and len(mp3) % BYTES == 0
    return mp3[FRAMES * BYTES : 2 * FRAMES * BYTES]


def rounded(source, start, over, even):
    over = int(over * RATE)
    x = closed(recording(source, start, LONG + over), over)
    if even:
        around = level(x, 6)
        x *= (np.exp(np.log(around).mean()) / around)[:, None] ** even
    return x


def finished(x):
    for _ in range(2):
        x = tame(x * 10 ** ((LOUD - loudness(x)) / 20), 0.7)
    return x


if __name__ == "__main__":
    for name in sys.argv[1:] or SOUNDS:
        how = SOUNDS[name]
        x = rounded(ARCHIVE + how[0], *how[1:]) if how else noise()
        (HERE / f"{name}.mp3").write_bytes(frames(finished(x)))
        print(name)
