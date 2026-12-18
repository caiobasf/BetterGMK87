"""Generates the app icon (original art: a keyboard with a small screen showing a hammer).

Uses only the standard library. Output, in this folder:
  gmk87-claude.ico  (16, 24, 32, 48, 64, 128, 256 px, PNG images inside the ICO)
  gmk87-claude.png  (256 px, used as the window icon)

Usage: python make_icon.py
"""

import struct
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent

# Drawing at 32×32. Each letter is a palette color; '.' is transparent.
GRID = [
    "................................",
    "................................",
    "................................",
    "................................",
    "..BBBBBBBBBBBBBBBBBBBBBBBBBBBB..",
    ".BKKKKKKKKKKKKKKKKKKKKKKKKKKKKB.",
    ".BKZZZZZZZZZZZZZZZZZZZZZZZZZZKB.",
    ".BKZSSSSSSSSSSSSSSSSSSSSSSSSZKB.",
    ".BKZSSSSSSSyhhhhhhhhSSySSSSSZKB.",
    ".BKZSSSSSSSSHHHHHHHHSySSSSSSZKB.",
    ".BKZSSSSSSySHHHHHHHHSSSySSSSZKB.",
    ".BKZSSSSSSSSSSSWWSSSSSSSSSSSZKB.",
    ".BKZSSSSSSSSSSSWWSSSSSSSSSSSZKB.",
    ".BKZSSSSSSSSSSSWWSSSSSSSSSSSZKB.",
    ".BKZSSSSSSSSSSSWWSSSSSSSSSSSZKB.",
    ".BKZSSSSSSSSSSSWWSSSSSSSSSSSZKB.",
    ".BKZSSSSSSSSSSSwwSSSSSSSSSSSZKB.",
    ".BKZSSSSSSSSSSSSSSSSSSSSSSSGZKB.",
    ".BKZSSSSSSSSSSSSSSSSSSSSSSSSZKB.",
    ".BKZZZZZZZZZZZZZZZZZZZZZZZZZZKB.",
    ".BKKKKKKKKKKKKKKKKKKKKKKKKKKKKB.",
    ".BKkkKkkKkkKkkKkkKkkKkkKkkKkkKB.",
    ".BKkkKkkKkkKkkKkkKkkKkkKkkKkkKB.",
    ".BKKKKKKKKKKKKKKKKKKKKKKKKKKKKB.",
    ".BKKKKKKKkkkkkkkkkkkkkkKKKKKKKB.",
    ".BKKKKKKKKKKKKKKKKKKKKKKKKKKKKB.",
    "..BBBBBBBBBBBBBBBBBBBBBBBBBBBB..",
    "................................",
    "................................",
    "................................",
    "................................",
    "................................",
]

PALETTE = {
    ".": (0, 0, 0, 0),
    "B": (74, 78, 87, 255),  # keyboard border
    "K": (43, 45, 51, 255),  # body
    "Z": (29, 33, 40, 255),  # screen bezel
    "S": (12, 16, 22, 255),  # screen
    "H": (240, 160, 64, 255),  # hammer head
    "h": (255, 212, 140, 255),  # head highlight
    "W": (154, 98, 51, 255),  # handle
    "w": (110, 68, 34, 255),  # handle tip
    "y": (255, 230, 120, 255),  # sparks
    "G": (70, 190, 100, 255),  # LED
    "k": (138, 144, 156, 255),  # keys
}

SIZES = [16, 24, 32, 48, 64, 128, 256]


def base_image():
    assert len(GRID) == 32 and all(len(row) == 32 for row in GRID), "grade precisa ser 32×32"
    return [[PALETTE[c] for c in row] for row in GRID]


def scale_nearest(img, factor):
    return [[px for px in row for _ in range(factor)] for row in img for _ in range(factor)]


def box_down(img, factor):
    """Downscales by averaging factor×factor blocks, weighting color by alpha."""
    n = len(img) // factor
    out = []
    for y in range(n):
        row = []
        for x in range(n):
            block = [img[y * factor + j][x * factor + i] for j in range(factor) for i in range(factor)]
            alpha = sum(p[3] for p in block)
            if alpha == 0:
                row.append((0, 0, 0, 0))
                continue
            rgb = tuple(round(sum(p[c] * p[3] for p in block) / alpha) for c in range(3))
            row.append(rgb + (round(alpha / len(block)),))
        out.append(row)
    return out


def at_size(size):
    img = base_image()
    if size % 32 == 0:
        return scale_nearest(img, size // 32)
    # 16, 24 and 48: upscale to a common multiple and average, to avoid a skewed look.
    big = scale_nearest(img, size * 2 // 32 if (size * 2) % 32 == 0 else size * 4 // 32)
    return box_down(big, len(big) // size)


def png_bytes(img):
    h, w = len(img), len(img[0])
    raw = b"".join(b"\x00" + bytes(c for px in row for c in px) for row in img)

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def ico_bytes(pngs):
    header = struct.pack("<HHH", 0, 1, len(pngs))
    offset = 6 + 16 * len(pngs)
    entries, blobs = b"", b""
    for size, data in pngs:
        dim = 0 if size >= 256 else size
        entries += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(data), offset)
        blobs += data
        offset += len(data)
    return header + entries + blobs


def main():
    pngs = [(s, png_bytes(at_size(s))) for s in SIZES]
    (HERE / "gmk87-claude.ico").write_bytes(ico_bytes(pngs))
    (HERE / "gmk87-claude.png").write_bytes(dict(pngs)[256])
    for s, data in pngs:
        print(f"{s:>3} px: {len(data)} bytes")


if __name__ == "__main__":
    main()
