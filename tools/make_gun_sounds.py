#!/usr/bin/env python3
"""Stand-in gun sounds, one per gun, until there are recorded ones.

    python3 tools/make_gun_sounds.py [--force]

Writes assets/sfx/shoot_<sound>.wav (the name in a weapon def's `sound`), 16-bit mono. A file
that is there already is left alone unless --force is given, so a recording is safe.
"""
import math, pathlib, random, struct, sys, wave

RATE = 44100
OUT = pathlib.Path(__file__).resolve().parent.parent / "assets" / "sfx"


def lowpass(xs, hz):
    k, y, out = 1 - math.exp(-2 * math.pi * hz / RATE), 0.0, []
    for x in xs:
        y += k * (x - y)
        out.append(y)
    return out


def shot(secs, crack, body, tail_hz, thump_hz, rng):
    """A crack of noise, a duller body and a falling thump."""
    n = int(secs * RATE)
    noise = [rng.uniform(-1, 1) for _ in range(n)]
    dull = lowpass(lowpass(noise, tail_hz), tail_hz)
    phase, out = 0.0, []
    for i in range(n):
        t = i / RATE
        phase += 2 * math.pi * thump_hz * (0.35 + 0.65 * math.exp(-t * 25)) / RATE
        out.append(
            crack * noise[i] * math.exp(-t * 90)
            + body * 4 * dull[i] * math.exp(-t * 5 / secs)
            + 0.8 * math.sin(phase) * math.exp(-t * 14)
        )
    return out


def zap(secs, f0, f1, buzz, noise, rng):
    """A tone sweeping from f0 to f1, buzzing `buzz` times a second."""
    n = int(secs * RATE)
    phase, out = 0.0, []
    for i in range(n):
        t = i / RATE
        phase += 2 * math.pi * f0 * (f1 / f0) ** (t / secs) / RATE
        gate = 0.6 + 0.4 * math.copysign(1, math.sin(2 * math.pi * buzz * t)) if buzz else 1
        tone = math.tanh(3 * math.sin(phase + 1.5 * math.sin(phase * 2.01)))
        out.append((tone * gate + noise * rng.uniform(-1, 1)) * math.exp(-t * 4 / secs))
    return out


def whoosh(secs, hz, rng):
    n = int(secs * RATE)
    soft = lowpass([rng.uniform(-1, 1) for _ in range(n)], hz)
    return [x * math.sin(math.pi * i / n) for i, x in enumerate(soft)]


SOUNDS = {
    "revolver": lambda r: shot(0.55, 1.0, 1.0, 1400, 120, r),
    "shotgun": lambda r: shot(0.7, 0.9, 1.6, 900, 80, r),
    "sawedoff": lambda r: shot(0.85, 1.0, 2.0, 700, 62, r),
    "smg": lambda r: shot(0.16, 0.9, 0.5, 2600, 190, r),
    "rifle": lambda r: shot(0.3, 1.0, 0.8, 1900, 140, r),
    "sniper": lambda r: shot(1.3, 1.0, 1.3, 1100, 90, r),
    "launcher": lambda r: shot(0.45, 0.15, 0.5, 500, 150, r),
    "flare": lambda r: [a + b for a, b in zip(shot(0.6, 0.3, 0.4, 900, 200, r), whoosh(0.6, 3500, r))],
    "flame": lambda r: whoosh(0.3, 900, r),
    "lightning": lambda r: zap(0.18, 1900, 500, 95, 0.7, r),
    "ray": lambda r: zap(0.4, 2400, 180, 0, 0.05, r),
}

for name, make in SOUNDS.items():
    path = OUT / f"shoot_{name}.wav"
    if path.exists() and "--force" not in sys.argv:
        print("kept", path.name)
        continue
    xs = make(random.Random(name))
    peak = max(map(abs, xs)) or 1
    fade = int(0.01 * RATE)
    data = [0.85 * x / peak * min(1, (len(xs) - i) / fade) for i, x in enumerate(xs)]
    with wave.open(str(path), "wb") as f:
        f.setnchannels(1), f.setsampwidth(2), f.setframerate(RATE)
        f.writeframes(b"".join(struct.pack("<h", int(32767 * x)) for x in data))
    print("wrote", path.name)
