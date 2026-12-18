"""Merges the outputs of `simulador --luzes` into the PNG the app uses to preview the effects.

usage: python luzes_png.py COR.bin ARCOIRIS.bin SAIDA.png
Width: 85 LEDs. Height: 19 effects x 200 frames, first with the chosen color (red) and then
with rainbow. Values range from 0 to 255 (the firmware goes up to 71 at maximum brightness).
"""
import struct
import sys
import zlib

LEDS, QUADROS, EFEITOS = 85, 200, 19
d = b"".join(open(a, "rb").read()[:LEDS * QUADROS * EFEITOS * 3] for a in sys.argv[1:3])
assert len(d) == 2 * LEDS * QUADROS * EFEITOS * 3
d = bytes(min(255, v * 255 // 71) for v in d)
n, h = LEDS * 3, 2 * QUADROS * EFEITOS
linhas = bytearray()
for y in range(h):  # "up" filter: neighboring frames are similar
    a = d[(y - 1) * n:y * n] if y else bytes(n)
    linhas += b"\2" + bytes((x - z) & 255 for x, z in zip(d[y * n:(y + 1) * n], a))
c = lambda t, b: struct.pack(">I", len(b)) + t + b + struct.pack(">I", zlib.crc32(t + b))
open(sys.argv[3], "wb").write(b"\x89PNG\r\n\x1a\n" + c(b"IHDR", struct.pack(">IIBBBBB", LEDS, h, 8, 2, 0, 0, 0))
                              + c(b"IDAT", zlib.compress(bytes(linhas), 9)) + c(b"IEND", b""))
