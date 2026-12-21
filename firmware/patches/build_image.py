"""Builds the V0111 image with automatic rollback, screen switching and image upload.
Does not talk to the keyboard.

usage: python build_image.py V0111.bin OUTPUT.bin                   the current version (v9)
       python build_image.py V0111.bin OUTPUT.bin --v7 [--old-crc HEX]
                                                             the exact v7 (CRC32 0x47C153FA), with
                                                             v7/rollback.rs and v7/screen.rs; --old-crc
                                                             is only meant for the simulator

From v8 on, the rollback accepts any intact firmware in the other bank: there is no expected CRC to swap.
"""
import os
import pathlib
import struct
import subprocess
import sys
import tempfile
import zlib

HERE = pathlib.Path(__file__).parent
BASE = 0x20000000
CRC_V0111 = 0xB8904DD7
CRC_V0105 = 0x7A1BC5FC


def crc(b):
    return zlib.crc32(b) ^ 0xFFFFFFFF  # the firmware does not invert at the end


def assemble(source):
    """Returns (.text, symbols) of a .rs file. Fails if any relocation is left: the code must be self-contained."""
    with tempfile.TemporaryDirectory() as t:
        obj = pathlib.Path(t) / "out.o"
        subprocess.run(
            ["rustc", "--target", "riscv32imc-unknown-none-elf", "--emit=obj", str(HERE / source), "-o", str(obj)],
            check=True, env={**os.environ, "RUSTC_BOOTSTRAP": "1"})
        e = obj.read_bytes()
    shoff, = struct.unpack_from("<I", e, 32)
    n, strx = struct.unpack_from("<HH", e, 48)
    sec = [struct.unpack_from("<10I", e, shoff + 40 * i) for i in range(n)]
    txt = lambda off: e[off:e.index(b"\0", off)].decode()
    name = lambda s: txt(sec[strx][4] + s[0])
    i_text = next(i for i, s in enumerate(sec) if name(s) == ".text")
    s = sec[i_text]
    code = bytearray(e[s[4]:s[4] + s[5]])
    sym = next(x for x in sec if x[1] == 2)
    symbols, all_syms = {}, []
    for o in range(sym[4], sym[4] + sym[5], 16):
        nm, val, _, _, _, idx = struct.unpack_from("<IIIBBH", e, o)
        all_syms.append((txt(sec[sym[6]][4] + nm), val, idx))
        if idx == i_text and nm:
            symbols[all_syms[-1][0]] = val
    # Only accepts jal and auipc + lo12 pairs for internal references; resolves them right here.
    hi_target = {}
    for r in (x for x in sec if x[1] == 4 and x[7] == i_text):
        rel = [struct.unpack_from("<IIi", e, o) for o in range(r[4], r[4] + r[5], 12)]
        for pos, info, ad in rel:
            if info & 0xFF == 23:  # PCREL_HI20
                _, val, idx = all_syms[info >> 8]
                assert idx == i_text
                d = val + ad - pos
                hi_target[pos] = d
                w, = struct.unpack_from("<I", code, pos)
                struct.pack_into("<I", code, pos, w & 0xFFF | ((d + 0x800) & 0xFFFFF000))
        for pos, info, ad in rel:
            kind = info & 0xFF
            if kind == 24:  # PCREL_LO12_I
                d = hi_target[all_syms[info >> 8][1]]
                w, = struct.unpack_from("<I", code, pos)
                struct.pack_into("<I", code, pos, w & 0xFFFFF | (d & 0xFFF) << 20)
            elif kind == 23:
                pass
            elif kind == 17:  # JAL
                _, val, idx = all_syms[info >> 8]
                assert idx == i_text
                w, = struct.unpack_from("<I", code, pos)
                d = val + ad - pos
                struct.pack_into("<I", code, pos, w & 0xFFF | (d >> 20 & 1) << 31 | (d >> 1 & 0x3FF) << 21
                                 | (d >> 11 & 1) << 20 | (d >> 12 & 0xFF) << 12)
            else:
                sys.exit(f"unexpected relocation: type {kind} at {pos:#x}")
    return code, symbols


def patch(img, pos, before, after):
    assert img[pos:pos + len(before)] == before, f"unexpected bytes at {pos:#x}: {img[pos:pos + len(before)].hex()}"
    img[pos:pos + len(after)] = after


def far_call(target):
    hi = (target + 0x800) & 0xFFFFF000
    return struct.pack("<II", hi | 0xB7, ((target - hi) & 0xFFF) << 20 | 0x80E7)  # lui ra; jalr ra, ra


def jump(src, dst):
    d = dst - src
    assert abs(d) < 1 << 20
    return struct.pack("<I", (d >> 20 & 1) << 31 | (d >> 1 & 0x3FF) << 21 | (d >> 11 & 1) << 20 | (d >> 12 & 0xFF) << 12 | 0x6F)


def main():
    args = sys.argv[3:]
    v7 = "--v7" in args
    expected = int(args[args.index("--old-crc") + 1], 16) if "--old-crc" in args else CRC_V0105
    assert v7 or "--old-crc" not in args, "--old-crc only exists with --v7"
    orig = pathlib.Path(sys.argv[1]).read_bytes()
    assert struct.unpack("<I", orig[-4:])[0] == crc(orig[:-4]) == CRC_V0111, "not the expected V0111"
    folder = "v7/" if v7 else ""
    code, sim = assemble(f"{folder or 'rollback/'}rollback.rs")
    screen_code, sim_screen = assemble(f"{folder or 'screen/'}screen.rs")
    if v7:
        struct.pack_into("<I", code, sim["expected_rel"], expected)

    img = bytearray(orig[:-4])
    start = len(img)
    assert start % 16 == 0 and len(code) % 16 == 0
    sim |= {n: len(code) + v for n, v in sim_screen.items()}
    code += screen_code
    image_code, sim_image = assemble("image/image.rs")
    assert len(code) % 16 == 0
    sim |= {n: len(code) + v for n, v in sim_image.items()}
    code += image_code
    video, sim_video = assemble("video/video.rs")
    assert len(code) % 16 == 0
    sim |= {n: len(code) + v for n, v in sim_video.items()}
    code += video
    jumps = [("go_confirm", "request_confirm"), ("go_rollback", "request_rollback"), ("go_image", "image_via")]
    if not v7:
        jumps.append(("go_settings", "settings_via"))
    for caller, callee in jumps:
        target, p = BASE + start + sim[callee], sim[caller]
        short = bytes(code[p:p + 2]) == bytes.fromhex("8142")  # c.li t0, 0: the assembler shortened it
        assert not short and struct.unpack_from("<I", code, p)[0] == 0x2B7, code[p:p + 10].hex()
        assert struct.unpack_from("<I", code, p + 4)[0] == 0x28293, code[p:p + 10].hex()
        hi = (target + 0x800) & 0xFFFFF000
        struct.pack_into("<II", code, p, hi | 0x2B7, ((target - hi) & 0xFFF) << 20 | 0x28293)
    img += code
    end = lambda n: BASE + start + sim[n]
    # main: "lb s5,1402(gp)" + "jal clock" -> hook call (this stretch is copied to RAM)
    patch(img, 0x7E58, bytes.fromhex("8b0aa057efd08fc0"), far_call(end("rollback_hook")))
    # do not erase the other bank at power-on (it was the Bluetooth OTA preparation)
    patch(img, 0x11B5C, bytes.fromhex("ef40807d"), struct.pack("<I", 0x13))
    # The V0105's config, keys, macros and pairings stay as they are (see the gates in rollback.rs), and
    # this image uses the defaults that are already born in RAM.
    patch(img, 0xAD44, bytes.fromhex("411122c4"), jump(BASE + 0xAD44, end("gate_erase")))  # erase sector
    patch(img, 0xACE0, bytes.fromhex("011126ca"), jump(BASE + 0xACE0, end("gate_write")))  # write page
    # the config routine erases everything if it does not recognize the format: only the first part runs
    patch(img, 0x1011A, bytes.fromhex("70089305"), jump(BASE + 0x1011A, end("defaults")))
    patch(img, 0x89F0, bytes.fromhex("ef80dffd"), struct.pack("<I", 0x13))  # re-engage the flash lock
    # VIA command 0x03
    patch(img, 0x20B3C + 4 * 3, struct.pack("<I", 0x2001BDC4), struct.pack("<I", end("read_flash")))
    # start of the routine that animates the screen: pauses during an upload
    target = end("animate_hook")
    hi = (target + 0x800) & 0xFFFFF000
    patch(img, 0x772C, bytes.fromhex("8b674056a1e70111"),
          struct.pack("<II", hi | 0x2B7, ((target - hi) & 0xFFF) << 20 | 5 << 15 | 0x67))  # lui t0; jr t0
    # FF1C command 0x10 (video): it was one of those that only answer with an error
    patch(img, 0x21110 + 4 * 0x10, struct.pack("<I", 0x8E44), struct.pack("<I", end("video")))
    # drawing of each clock item (runs in RAM): only if the header fits on the screen
    patch(img, 0x7670, bytes.fromhex("0b175252eff01fea"), far_call(end("guard_drawing")))
    if not v7:
        # v8: macros and keys through RAM (0x0E, 0x0F, 0x10, 0x12), which is what gets saved
        for n, old, new in ((0x0E, 0x2001BA50, "macro_read"), (0x0F, 0x2001BA80, "macro_write"),
                               (0x10, 0x2001B9F0, "macro_zero"), (0x12, 0x2001BB10, "keys_read")):
            patch(img, 0x20B3C + 4 * n, struct.pack("<I", old), struct.pack("<I", end(new)))
        # playing a macro re-read the macros from flash (0x8A000) into RAM: now RAM is authoritative
        patch(img, 0x14170, bytes.fromhex("efb0cff4"), struct.pack("<I", 0x13))
        # FF1C 0x06: the flash write is refused and the main loop would reload the config from a stale
        # record (0x83000 + a position that only advances), corrupting RAM; the app does not use it on these images
        patch(img, 0x21110 + 4 * 6, struct.pack("<I", 0x8D84), struct.pack("<I", 0x8E44))
    # VIA command 0x04
    patch(img, 0x20B3C + 4 * 4, struct.pack("<I", 0x2001BDC4), struct.pack("<I", end("screen_via")))
    while len(img) % 16:
        img.append(0xFF)
    struct.pack_into("<I", img, 0x18, len(img) + 4)
    img += struct.pack("<I", crc(img))
    pathlib.Path(sys.argv[2]).write_bytes(img)
    diff = [i for i in range(start) if img[i] != orig[i]]
    extra = f", expected old {expected:#010x}" if v7 else ", rolls back to any intact firmware"
    print(f"{sys.argv[2]}: {len(img):#x} bytes, CRC32 {crc(img[:-4]):#010x}{extra}")
    print("new code:", len(code), "bytes at", hex(BASE + start), {k: hex(BASE + start + v) for k, v in sim.items() if k in ("rollback_hook", "read_flash", "screen_via", "animate_hook", "image_via", "guard_drawing", "video")})
    print("bytes changed from the original:", " ".join(hex(i) for i in diff))


main()
