"""Shows the IL of methods in a .NET .exe, without running it.

usage: python -I il_method.py LIBS_FOLDER FILE.exe NAME_TEXT
"""
import sys
sys.path.insert(0, sys.argv[1])
import dnfile  # noqa: E402
from dnfile.enums import MetadataTables  # noqa: E402,F401

pe = dnfile.dnPE(sys.argv[2])
md = pe.net.mdtables
OPS = {0x02: "ldarg.0", 0x03: "ldarg.1", 0x06: "ldloc.0", 0x07: "ldloc.1", 0x08: "ldloc.2", 0x09: "ldloc.3",
       0x0A: "stloc.0", 0x0B: "stloc.1", 0x0C: "stloc.2", 0x0D: "stloc.3", 0x15: "ldc -1", 0x2A: "ret",
       0x58: "add", 0x59: "sub", 0x5F: "and", 0x60: "or", 0x62: "shl", 0x63: "shr", 0x91: "ldelem.u1",
       0x9C: "stelem.i1", 0x8E: "ldlen", 0x69: "conv.i4", 0xD2: "conv.u1", 0x25: "dup", 0x26: "pop", 0x17: "ldc 1"}
OPS.update({0x16 + i: f"ldc {i}" for i in range(9)})
B1 = {0x1F: "ldc", 0x11: "ldloc", 0x13: "stloc", 0x12: "ldloca", 0x0E: "ldarg", 0x2B: "br", 0x2C: "brfalse",
      0x2D: "brtrue", 0x2E: "beq", 0x31: "ble", 0x32: "blt", 0x33: "bne", 0x2F: "bge", 0x30: "bgt", 0xDE: "leave"}
B4 = {0x20: "ldc", 0x28: "call", 0x6F: "callvirt", 0x73: "newobj", 0x72: "ldstr", 0x7B: "ldfld", 0x7D: "stfld",
      0x7E: "ldsfld", 0x80: "stsfld", 0x8D: "newarr", 0x38: "br", 0x39: "brfalse", 0x3A: "brtrue", 0xD0: "ldtoken",
      0x7C: "ldflda", 0x8F: "ldelema", 0x3F: "blt", 0x40: "bne", 0x3B: "beq"}


def token_name(tok):
    t, r = tok >> 24, tok & 0xFFFFFF
    try:
        if t == 0x70:
            return repr(pe.net.user_strings.get(r).value)
        row = {0x06: md.MethodDef, 0x04: md.Field, 0x0A: md.MemberRef, 0x01: md.TypeRef}[t].rows[r - 1]
        return str(getattr(row, "Name", None) or row.TypeName)
    except Exception:
        return hex(tok)


for m in md.MethodDef.rows:
    if sys.argv[3].lower() not in str(m.Name).lower() or not m.Rva:
        continue
    b = pe.get_data(m.Rva, 12)
    if b[0] & 3 == 2:
        code = pe.get_data(m.Rva + 1, b[0] >> 2)
    else:
        code = pe.get_data(m.Rva + 12, int.from_bytes(b[4:8], "little"))
    print(f"== {m.Name} ({len(code)} bytes)")
    i = 0
    while i < len(code):
        o = code[i]
        if o in B1:
            v = code[i + 1]
            print(f"  {i:04x} {B1[o]} {v - 256 if v > 127 else v}")
            i += 2
        elif o in B4:
            v = int.from_bytes(code[i + 1:i + 5], "little")
            print(f"  {i:04x} {B4[o]} {v if o in (0x20, 0x38, 0x39, 0x3A, 0x3F, 0x40, 0x3B) else token_name(v)}")
            i += 5
        else:
            print(f"  {i:04x} {OPS.get(o, hex(o))}")
            i += 2 if o == 0xFE else 1
