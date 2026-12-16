"""Junta as saídas de `simulador --luzes` no PNG que o app usa na prévia dos efeitos.

uso: python luzes_png.py COR.bin ARCOIRIS.bin SAIDA.png
Largura: 85 LEDs. Altura: 19 efeitos x 200 quadros, primeiro com a cor escolhida (vermelho) e depois
com arco-íris. Os valores vão de 0 a 255 (o firmware usa até 71 no brilho máximo).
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
for y in range(h):  # filtro "up": quadros vizinhos são parecidos
    a = d[(y - 1) * n:y * n] if y else bytes(n)
    linhas += b"\2" + bytes((x - z) & 255 for x, z in zip(d[y * n:(y + 1) * n], a))
c = lambda t, b: struct.pack(">I", len(b)) + t + b + struct.pack(">I", zlib.crc32(t + b))
open(sys.argv[3], "wb").write(b"\x89PNG\r\n\x1a\n" + c(b"IHDR", struct.pack(">IIBBBBB", LEDS, h, 8, 2, 0, 0, 0))
                              + c(b"IDAT", zlib.compress(bytes(linhas), 9)) + c(b"IEND", b""))
