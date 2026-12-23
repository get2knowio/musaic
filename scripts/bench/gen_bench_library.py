"""Generate the benchmark's collection: 10,000 album folders, the same every time.

    python3 scripts/bench/gen_bench_library.py --out work/bench/library

Each folder is `Artist NNN - Album NNNNN [FLAC]` (400 artists of 25 albums,
zero-padded so that every sort order is fixed) with one very short generated
FLAC. Eight in ten have an embedded cover, one a `cover.jpg`, one no artwork.
A cover shows its album's number, so a wrong cover is visible.

Needs the pinned tool versions of `rust/testdata/synthetic-library`
(numpy, soundfile, mutagen, Pillow); with them the output is byte-identical and
its digest is the one in `bench-library.digest.json` beside this file.
Writes only inside the temp directory or a directory named `work`.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import sys
import tempfile
from io import BytesIO
from pathlib import Path
from typing import NamedTuple

HERE = Path(__file__).resolve().parent
DIGEST_FILE = HERE / "bench-library.digest.json"
# Marks a directory this script made, so that only those are ever replaced.
MARKER = ".bench-library"
FULL_COUNT = 10_000
ALBUMS_PER_ARTIST = 25
FIXED_MTIME = 1704067200  # 2024-01-01T00:00:00Z
FLAC_PADDING = 1024
SAMPLE_RATE = 8000
SAMPLES = 4 * SAMPLE_RATE  # long enough to fingerprint, so the app settles
COVER_SIZE = 300
JPEG_QUALITY = 85


class Album(NamedTuple):
    number: int
    folder: str
    artist: str
    title: str
    year: int
    art: str  # "embedded", "sidecar" or "none"


def plan(count: int) -> list[Album]:
    """What the collection holds. Needs only the standard library."""
    albums = []
    for n in range(1, count + 1):
        artist = f"Artist {(n - 1) // ALBUMS_PER_ARTIST + 1:03d}"
        title = f"Album {n:05d}"
        art = {3: "none", 7: "sidecar"}.get(n % 10, "embedded")
        albums.append(Album(n, f"{artist} - {title} [FLAC]", artist, title, 1970 + n % 50, art))
    return albums


def work_or_temp(path: Path) -> bool:
    """Whether `path` lies in the temp directory or under one named `work`."""
    real = path.resolve()
    temp = Path(tempfile.gettempdir()).resolve()
    return temp in real.parents or "work" in (p.name for p in [real, *real.parents])


def cover_jpeg(number: int) -> bytes:
    """The album's number in seven-segment digits (drawn as rectangles: no font,
    so no font version changes the bytes)."""
    from PIL import Image, ImageDraw

    key = hashlib.sha1(str(number).encode()).digest()
    background = (key[0] // 2, key[1] // 2, key[2] // 2)
    img = Image.new("RGB", (COVER_SIZE, COVER_SIZE), background)
    draw = ImageDraw.Draw(img)
    # a top, b upper right, c lower right, d bottom, e lower left, f upper left, g middle
    lit = ["abcdef", "bc", "abdeg", "abcdg", "bcfg", "acdfg", "acdefg", "abc", "abcdefg", "abcdfg"]
    w, h, t, gap = 40, 90, 9, 14
    digits = f"{number:05d}"
    left = (COVER_SIZE - (len(digits) * (w + gap) - gap)) // 2
    top = (COVER_SIZE - h) // 2
    for i, d in enumerate(digits):
        x, y = left + i * (w + gap), top
        bars = {
            "a": (x, y, x + w, y + t),
            "b": (x + w - t, y, x + w, y + h // 2),
            "c": (x + w - t, y + h // 2, x + w, y + h),
            "d": (x, y + h - t, x + w, y + h),
            "e": (x, y + h // 2, x + t, y + h),
            "f": (x, y, x + t, y + h // 2),
            "g": (x, y + h // 2 - t // 2, x + w, y + h // 2 + t // 2),
        }
        for segment in lit[int(d)]:
            draw.rectangle(bars[segment], fill=(255, 255, 255))
    buf = BytesIO()
    img.save(buf, format="JPEG", quality=JPEG_QUALITY, optimize=False, progressive=False)
    return buf.getvalue()


def write_album(root: Path, album: Album) -> None:
    import numpy as np
    import soundfile
    from mutagen.flac import FLAC, Picture

    folder = root / album.folder
    folder.mkdir()
    path = folder / "01 - Track 1.flac"
    rng = np.random.default_rng(album.number)
    pcm = rng.integers(-8, 8, size=SAMPLES, dtype=np.int16)
    soundfile.write(str(path), pcm, SAMPLE_RATE, subtype="PCM_16", format="FLAC")
    audio = FLAC(str(path))
    audio.delete()
    for name, value in (
        ("TITLE", "Track 1"), ("ARTIST", album.artist), ("ALBUM", album.title),
        ("ALBUMARTIST", album.artist), ("DATE", str(album.year)), ("GENRE", "Test"),
        ("TRACKNUMBER", "1"), ("TRACKTOTAL", "1"),
    ):
        audio[name] = value
    if album.art == "embedded":
        picture = Picture()
        picture.type = 3
        picture.mime = "image/jpeg"
        picture.width = picture.height = COVER_SIZE
        picture.depth = 24
        picture.data = cover_jpeg(album.number)
        audio.add_picture(picture)
    elif album.art == "sidecar":
        (folder / "cover.jpg").write_bytes(cover_jpeg(album.number))
    audio.save(padding=lambda _info: FLAC_PADDING)


def pin_mtimes(root: Path) -> None:
    for dirpath, _dirs, files in os.walk(root, topdown=False):
        for name in files:
            os.utime(Path(dirpath) / name, (FIXED_MTIME, FIXED_MTIME))
        os.utime(dirpath, (FIXED_MTIME, FIXED_MTIME))


def digest(root: Path) -> str:
    """SHA-256 over (relative path, SHA-256) of every file, in path order."""
    h = hashlib.sha256()
    for path in sorted(p for p in root.rglob("*") if p.is_file() and p.name != MARKER):
        h.update(f"{path.relative_to(root).as_posix()}\t{hashlib.sha256(path.read_bytes()).hexdigest()}\n".encode())
    return h.hexdigest()


def tool_versions() -> dict[str, str]:
    import mutagen
    import numpy
    import PIL
    import soundfile

    return {
        "libsndfile": soundfile.__libsndfile_version__,
        "soundfile": soundfile.__version__,
        "mutagen": mutagen.version_string,
        "numpy": numpy.__version__,
        "Pillow": PIL.__version__,
    }


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", required=True, type=Path)
    ap.add_argument("--count", type=int, default=FULL_COUNT)
    ap.add_argument("--write-digest", action="store_true", help="record the digest of a full collection")
    args = ap.parse_args(argv)
    out: Path = args.out.resolve()
    if not work_or_temp(out):
        print("refused: --out must be inside the temp directory or a directory named work", file=sys.stderr)
        return 2
    if out.exists() and any(out.iterdir()):
        if not (out / MARKER).is_file():
            print("refused: --out is not empty and was not made by this script", file=sys.stderr)
            return 2
        shutil.rmtree(out)
    out.mkdir(parents=True, exist_ok=True)
    (out / MARKER).write_text("generated by scripts/bench/gen_bench_library.py\n", encoding="utf-8")
    for album in plan(args.count):
        write_album(out, album)
    pin_mtimes(out)
    record = {"count": args.count, "library_digest": digest(out), "tool_versions": tool_versions()}
    print(json.dumps(record, indent=2, sort_keys=True))
    if args.count != FULL_COUNT:
        return 0
    if args.write_digest:
        DIGEST_FILE.write_text(json.dumps(record, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    elif DIGEST_FILE.is_file():
        expected = json.loads(DIGEST_FILE.read_text(encoding="utf-8"))["library_digest"]
        if record["library_digest"] != expected:
            print("the digest differs from bench-library.digest.json (tool versions?)", file=sys.stderr)
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
