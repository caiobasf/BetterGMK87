"""Extracts a zip into an empty folder, rejecting absolute paths and '..', and prints the SHA-256."""
import hashlib
import sys
import zipfile
from pathlib import Path

src, dst = Path(sys.argv[1]), Path(sys.argv[2])
print("SHA-256", hashlib.sha256(src.read_bytes()).hexdigest(), src.name)
if dst.exists() and any(dst.iterdir()):
    sys.exit("destino não está vazio")
dst.mkdir(parents=True, exist_ok=True)
with zipfile.ZipFile(src) as z:
    if sum(i.file_size for i in z.infolist()) > 500 << 20:
        sys.exit("zip grande demais")
    for i in z.infolist():
        target = (dst / i.filename).resolve()
        if not target.is_relative_to(dst.resolve()):
            sys.exit(f"caminho suspeito: {i.filename!r}")
        if i.flag_bits & 1:
            sys.exit(f"protegido por senha: {i.filename!r}")
        print(f"{i.file_size:>10}  {i.date_time}  {i.filename}")
        z.extract(i, dst)
for p in sorted(dst.rglob("*")):
    if p.is_file():
        d = p.read_bytes()
        print(hashlib.sha256(d).hexdigest(), len(d), d[:4].hex(), p.relative_to(dst))
