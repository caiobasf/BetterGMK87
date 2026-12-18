"""Static triage of a PE file: sections, entropy, .NET, overlay, KNLT and strings."""
import math
import re
import struct
import sys
from collections import Counter
from pathlib import Path

d = Path(sys.argv[1]).read_bytes()
pat = sys.argv[2] if len(sys.argv) > 2 else None


def ent(b):
    n = len(b)
    return -sum(c / n * math.log2(c / n) for c in Counter(b).values()) if n else 0


pe = struct.unpack_from("<I", d, 0x3C)[0]
nsec, ts = struct.unpack_from("<HI", d, pe + 6)
optsz = struct.unpack_from("<H", d, pe + 20)[0]
magic = struct.unpack_from("<H", d, pe + 24)[0]
dd = pe + 24 + (96 if magic == 0x10B else 112)
print("size", len(d), "magic", hex(magic), "timestamp", ts, ".NET", struct.unpack_from("<II", d, dd + 14 * 8))
end = 0
for i in range(nsec):
    o = pe + 24 + optsz + i * 40
    name = d[o:o + 8].rstrip(b"\0")
    vs, va, rs, ro = struct.unpack_from("<IIII", d, o + 8)
    end = max(end, ro + rs)
    print(name, hex(va), hex(rs), hex(ro), "ent %.2f" % ent(d[ro:ro + rs]))
print("overlay", len(d) - end, d[end:end + 32])
for m in re.finditer(b"KNLT|TLNK|Inno Setup|Nullsoft|PyInstaller|BSJB|Costura|UPX!|ConfuserEx|QtCore", d):
    print("marca", m.group(), hex(m.start()))
if pat:
    rx = re.compile(pat, re.I)
    seen = set()
    for m in re.finditer(rb"[\x20-\x7e]{5,}", d):
        s = m.group().decode()
        if rx.search(s) and s not in seen:
            seen.add(s)
            print("A", hex(m.start()), s[:200])
    for m in re.finditer(rb"(?:[\x20-\x7e]\0){5,}", d):
        s = m.group().decode("utf-16le")
        if rx.search(s) and s not in seen:
            seen.add(s)
            print("W", hex(m.start()), s[:200])
