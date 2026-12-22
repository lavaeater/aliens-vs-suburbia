#!/usr/bin/env python3
"""A phone call (112 / 911) as a story crawl, from a script and one recording per line.

    python3 tools/phone_call.py <script.txt> <recordings/> <level folder> [--lang en]

The script is one line per thing said, blank lines and lines starting with # left out:

    # title: 112, vad har inträffat?
    SOS: 112, vad har inträffat?
    Inringare: Det är nåt i trädgården.

The recordings (anything ffmpeg reads) go by name order: 01.wav is the first line, 02.wav the
second. A line without one yet is typed in silence, so the crawl can be tried before the
recording is done. Writes, for the level folder assets/campaigns/gis/map_01:

    voice[_en]/01.ogg ...               each clip as it sounds down a phone line
    map_01_crawl_intro[.en].ron         the crawl, typed about as fast as it is spoken

The crawl file is only overwritten with --force.
"""
import argparse, pathlib, re, subprocess, sys

AUDIO = {".wav", ".ogg", ".mp3", ".m4a", ".flac", ".aac", ".opus"}
# Trim the silence, keep what a phone line keeps, squash it, crunch it a little.
PHONE = (
    "silenceremove=start_periods=1:start_threshold=-45dB,areverse,"
    "silenceremove=start_periods=1:start_threshold=-45dB,areverse,"
    "highpass=f=350,highpass=f=350,lowpass=f=3200,lowpass=f=3200,"
    "acompressor=threshold=-24dB:ratio=6:attack=5:release=80:makeup=4,"
    "acrusher=bits=10:mix=0.35:mode=log,loudnorm=I=-16:TP=-1.5"
)
DEFAULT_SPEED = 16.0  # characters a second, about normal speech


def quoted(text):
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"') + '"'


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("script", type=pathlib.Path)
    ap.add_argument("recordings", type=pathlib.Path)
    ap.add_argument("level", type=pathlib.Path)
    ap.add_argument("--lang", default="")
    ap.add_argument("--name", default="intro", help="the crawl's name (default intro)")
    ap.add_argument("--force", action="store_true")
    a = ap.parse_args()

    title, lines = "", []
    for line in a.script.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if m := re.match(r"#\s*title:\s*(.+)", line, re.I):
            title = m[1]
        elif line and not line.startswith("#"):
            lines.append(line)
    if not lines:
        sys.exit(f"{a.script}: nothing is said in it")
    clips = []
    if a.recordings.is_dir():
        clips = sorted(p for p in a.recordings.iterdir() if p.suffix.lower() in AUDIO)
    if len(clips) > len(lines):
        sys.exit(f"{len(clips)} recordings for {len(lines)} lines: one per line, please")

    assets = next((p for p in a.level.resolve().parents if p.name == "assets"), None)
    if assets is None:
        sys.exit(f"{a.level} is not inside assets/")
    suffix = f".{a.lang}" if a.lang else ""
    crawl = a.level / f"{a.level.resolve().name}_crawl_{a.name}{suffix}.ron"
    if crawl.exists() and not a.force:
        sys.exit(f"{crawl} exists: --force writes over it")

    folder = a.level / (f"voice_{a.lang}" if a.lang else "voice")
    voice, chars, secs = [], 0, 0.0
    for i, clip in enumerate(clips):
        folder.mkdir(parents=True, exist_ok=True)
        out = folder / f"{a.name}_{i + 1:02}.ogg"
        subprocess.run(
            ["ffmpeg", "-v", "error", "-y", "-i", clip, "-af", PHONE]
            + ["-ac", "1", "-ar", "44100", "-c:a", "libvorbis", "-q:a", "4", out],
            check=True,
        )
        length = float(
            subprocess.check_output(
                ["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", out]
            )
        )
        voice.append(out.resolve().relative_to(assets).as_posix())
        chars, secs = chars + len(lines[i]), secs + length
        print(f"{clip.name} -> {out.name}  {length:4.1f} s  {lines[i][:50]}")
    speed = chars / secs if secs > 0 else DEFAULT_SPEED

    text = "// Written by tools/phone_call.py.\n(\n"
    text += f"    title: {quoted(title)},\n" if title else ""
    text += "    lines: [\n" + "".join(f"        {quoted(l)},\n" for l in lines) + "    ],\n"
    if voice:
        text += "    voice: [\n" + "".join(f"        {quoted(v)},\n" for v in voice) + "    ],\n"
    text += f"    style: Typewriter,\n    auto_advance: 0.6,\n    speed: {speed:.1f},\n    backdrop: 0.15,\n)\n"
    crawl.write_text(text, encoding="utf-8")
    print(f"wrote {crawl}: {len(lines)} lines, {len(clips)} spoken, {secs:.0f} s of voice")


main()
