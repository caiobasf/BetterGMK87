"""Disassembles the firmware (RV32IMC; unknown Andes instructions are emitted as .word) to text."""
import struct
import sys
sys.path.insert(0, sys.argv[1])
import capstone  # noqa: E402

fw = open(sys.argv[2], "rb").read()
BASE = 0x20000000
md = capstone.Cs(capstone.CS_ARCH_RISCV, capstone.CS_MODE_RISCV32 | capstone.CS_MODE_RISCVC)
out = open(sys.argv[3], "w")


def sx(v, b):
    return v - (1 << b) if v >> (b - 1) & 1 else v


def andes(w):
    """Most-used Andes V5 instructions: custom-0 (gp) and custom-1 (gp load/store), custom-2 (bit/imm branch)."""
    op, f3, rd, rs1 = w & 0x7F, w >> 12 & 7, w >> 7 & 31, w >> 15 & 31
    if op == 0x0B:
        f2 = w >> 12 & 3
        if f2 in (0, 1, 2):  # LBGP, ADDIGP, LBUGP
            imm = (w >> 31 & 1) << 17 | (w >> 15 & 3) << 15 | (w >> 17 & 7) << 12 | (w >> 20 & 1) << 11 \
                | (w >> 21 & 0x3FF) << 1 | (w >> 14 & 1)
            return f"nds.{['lb', 'addi', 'lbu'][f2]}.gp x{rd}, {sx(imm, 18)}"
        imm = (w >> 31 & 1) << 17 | (w >> 15 & 3) << 15 | (w >> 17 & 7) << 12 | (w >> 7 & 1) << 11 \
            | (w >> 25 & 0x3F) << 5 | (w >> 8 & 0xF) << 1 | (w >> 14 & 1)
        return f"nds.sb.gp x{w >> 20 & 31}, {sx(imm, 18)}"
    if op == 0x2B:
        if f3 in (1, 2, 5):  # LHGP LWGP LHUGP
            base = (w >> 31 & 1) << 17 | (w >> 15 & 3) << 15 | (w >> 17 & 7) << 12 | (w >> 20 & 1) << 11
            if f3 == 2:
                imm = (w >> 31 & 1) << 18 | (w >> 21 & 1) << 17 | (w >> 15 & 3) << 15 | (w >> 17 & 7) << 12 \
                    | (w >> 20 & 1) << 11 | (w >> 22 & 0x1FF) << 2
                return f"nds.lw.gp x{rd}, {sx(imm, 19)}"
            imm = base | (w >> 21 & 0x3FF) << 1
            return f"nds.{'lh' if f3 == 1 else 'lhu'}.gp x{rd}, {sx(imm, 18)}"
        if f3 in (0, 4):
            if f3 == 0:
                imm = (w >> 31 & 1) << 17 | (w >> 15 & 3) << 15 | (w >> 17 & 7) << 12 | (w >> 7 & 1) << 11 \
                    | (w >> 25 & 0x3F) << 5 | (w >> 8 & 0xF) << 1
                return f"nds.sh.gp x{w >> 20 & 31}, {sx(imm, 18)}"
            imm = (w >> 31 & 1) << 18 | (w >> 8 & 1) << 17 | (w >> 15 & 3) << 15 | (w >> 17 & 7) << 12 \
                | (w >> 7 & 1) << 11 | (w >> 25 & 0x3F) << 5 | (w >> 9 & 7) << 2
            return f"nds.sw.gp x{w >> 20 & 31}, {sx(imm, 19)}"
    if op == 0x5B and f3 in (5, 6):  # BEQC / BNEC
        imm = (w >> 31 & 1) << 10 | (w >> 25 & 0x1F) << 5 | (w >> 8 & 0xF) << 1
        c = (w >> 30 & 1) << 6 | (w >> 7 & 1) << 5 | (w >> 20 & 31)
        return ("nds.beqc" if f3 == 5 else "nds.bnec", rs1, c, sx(imm, 11))
    if op == 0x5B and f3 in (2, 3):
        return f"nds.bfo{'z' if f3 == 2 else 's'} x{rd}, x{rs1}, {w >> 26 & 31}, {w >> 20 & 31}"
    if op == 0x5B and f3 == 7:
        imm = (w >> 31 & 1) << 10 | (w >> 25 & 0x1F) << 5 | (w >> 8 & 0xF) << 1
        return (f"nds.bb{'s' if w >> 30 & 1 else 'c'}", rs1, (w >> 7 & 1) << 5 | (w >> 20 & 31), sx(imm, 11))
    if op == 0x5B and f3 == 0:
        f7 = w >> 25
        n = {5: "lea.h", 6: "lea.w", 7: "lea.d", 8: "lea.b.ze", 9: "lea.h.ze", 10: "lea.w.ze", 16: "ffb"}.get(f7)
        if n:
            return f"nds.{n} x{rd}, x{rs1}, x{w >> 20 & 31}"
    return None


pos, end = 0, len(fw) - 4
while pos < end:
    h = struct.unpack_from("<H", fw, pos)[0]
    n = 4 if h & 3 == 3 else 2
    b = fw[pos:pos + n]
    ins = next(md.disasm(b, BASE + pos), None)
    if ins and ins.size == n:
        t = f"{ins.mnemonic} {ins.op_str}"
        if ins.mnemonic in ("jal", "c.jal", "j", "c.j") or ins.mnemonic.lstrip("c.").startswith("b"):
            try:
                off = int(ins.op_str.split(",")[-1].strip(), 0)
                t += f"   -> {BASE + pos + off:08x}"
            except ValueError:
                pass
    elif n == 4:
        a = andes(struct.unpack_from("<I", fw, pos)[0])
        if isinstance(a, tuple):
            t = f"{a[0]} x{a[1]}, {a[2]}   -> {BASE + pos + a[3]:08x}"
        else:
            t = a or f".word {b[::-1].hex()}"
    else:
        t = f".half {h:04x}"
    out.write(f"{BASE + pos:08x}: {b.hex():8} {t}\n")
    pos += n
