"""Monta a imagem V0111 com a volta automática, a troca de tela e o envio de imagens. Não fala com o teclado.

uso: python monta.py V0111.bin SAIDA.bin [--crc-antigo HEX]   (--crc-antigo: só para o simulador)
"""
import os
import pathlib
import struct
import subprocess
import sys
import tempfile
import zlib

AQUI = pathlib.Path(__file__).parent
BASE = 0x20000000
CRC_V0111 = 0xB8904DD7
CRC_V0105 = 0x7A1BC5FC


def crc(b):
    return zlib.crc32(b) ^ 0xFFFFFFFF  # o firmware não inverte no fim


def monta_codigo(fonte):
    """Devolve (.text, símbolos) de um .rs. Falha se sobrar relocação: o código tem de ser fechado em si."""
    with tempfile.TemporaryDirectory() as t:
        obj = pathlib.Path(t) / "saida.o"
        subprocess.run(
            ["rustc", "--target", "riscv32imc-unknown-none-elf", "--emit=obj", str(AQUI / fonte), "-o", str(obj)],
            check=True, env={**os.environ, "RUSTC_BOOTSTRAP": "1"})
        e = obj.read_bytes()
    shoff, = struct.unpack_from("<I", e, 32)
    n, strx = struct.unpack_from("<HH", e, 48)
    sec = [struct.unpack_from("<10I", e, shoff + 40 * i) for i in range(n)]
    txt = lambda off: e[off:e.index(b"\0", off)].decode()
    nome = lambda s: txt(sec[strx][4] + s[0])
    i_text = next(i for i, s in enumerate(sec) if nome(s) == ".text")
    s = sec[i_text]
    codigo = bytearray(e[s[4]:s[4] + s[5]])
    sym = next(x for x in sec if x[1] == 2)
    simbolos, todos = {}, []
    for o in range(sym[4], sym[4] + sym[5], 16):
        nm, val, _, _, _, idx = struct.unpack_from("<IIIBBH", e, o)
        todos.append((txt(sec[sym[6]][4] + nm), val, idx))
        if idx == i_text and nm:
            simbolos[todos[-1][0]] = val
    # Só aceita jal e os pares auipc + lo12 de referências internas; resolve aqui mesmo.
    alvo_hi = {}
    for r in (x for x in sec if x[1] == 4 and x[7] == i_text):
        rel = [struct.unpack_from("<IIi", e, o) for o in range(r[4], r[4] + r[5], 12)]
        for pos, info, ad in rel:
            if info & 0xFF == 23:  # PCREL_HI20
                _, val, idx = todos[info >> 8]
                assert idx == i_text
                d = val + ad - pos
                alvo_hi[pos] = d
                w, = struct.unpack_from("<I", codigo, pos)
                struct.pack_into("<I", codigo, pos, w & 0xFFF | ((d + 0x800) & 0xFFFFF000))
        for pos, info, ad in rel:
            tipo = info & 0xFF
            if tipo == 24:  # PCREL_LO12_I
                d = alvo_hi[todos[info >> 8][1]]
                w, = struct.unpack_from("<I", codigo, pos)
                struct.pack_into("<I", codigo, pos, w & 0xFFFFF | (d & 0xFFF) << 20)
            elif tipo == 23:
                pass
            elif tipo == 17:  # JAL
                _, val, idx = todos[info >> 8]
                assert idx == i_text
                w, = struct.unpack_from("<I", codigo, pos)
                d = val + ad - pos
                struct.pack_into("<I", codigo, pos, w & 0xFFF | (d >> 20 & 1) << 31 | (d >> 1 & 0x3FF) << 21
                                 | (d >> 11 & 1) << 20 | (d >> 12 & 0xFF) << 12)
            else:
                sys.exit(f"relocação inesperada: tipo {tipo} em {pos:#x}")
    return codigo, simbolos


def troca(img, pos, antes, depois):
    assert img[pos:pos + len(antes)] == antes, f"bytes inesperados em {pos:#x}: {img[pos:pos + len(antes)].hex()}"
    img[pos:pos + len(depois)] = depois


def chama_longe(alvo):
    hi = (alvo + 0x800) & 0xFFFFF000
    return struct.pack("<II", hi | 0xB7, ((alvo - hi) & 0xFFF) << 20 | 0x80E7)  # lui ra; jalr ra, ra


def pula(de, para):
    d = para - de
    assert abs(d) < 1 << 20
    return struct.pack("<I", (d >> 20 & 1) << 31 | (d >> 1 & 0x3FF) << 21 | (d >> 11 & 1) << 20 | (d >> 12 & 0xFF) << 12 | 0x6F)


def main():
    orig = pathlib.Path(sys.argv[1]).read_bytes()
    esperado = int(sys.argv[4], 16) if len(sys.argv) > 4 and sys.argv[3] == "--crc-antigo" else CRC_V0105
    assert struct.unpack("<I", orig[-4:])[0] == crc(orig[:-4]) == CRC_V0111, "não é o V0111 esperado"
    codigo, sim = monta_codigo("volta/volta.rs")
    tela, sim_tela = monta_codigo("tela/tela.rs")
    struct.pack_into("<I", codigo, sim["esperado_rel"], esperado)

    img = bytearray(orig[:-4])
    ini = len(img)
    assert ini % 16 == 0 and len(codigo) % 16 == 0
    sim |= {n: len(codigo) + v for n, v in sim_tela.items()}
    codigo += tela
    imagem, sim_imagem = monta_codigo("imagem/imagem.rs")
    assert len(codigo) % 16 == 0
    sim |= {n: len(codigo) + v for n, v in sim_imagem.items()}
    codigo += imagem
    video, sim_video = monta_codigo("video/video.rs")
    assert len(codigo) % 16 == 0
    sim |= {n: len(codigo) + v for n, v in sim_video.items()}
    codigo += video
    for de, para in (("vai_confirma", "pede_confirma"), ("vai_volta", "pede_volta"), ("vai_imagem", "imagem_via")):
        alvo, p = BASE + ini + sim[para], sim[de]
        curto = bytes(codigo[p:p + 2]) == bytes.fromhex("8142")  # c.li t0, 0: montador encurtou
        assert not curto and struct.unpack_from("<I", codigo, p)[0] == 0x2B7, codigo[p:p + 10].hex()
        assert struct.unpack_from("<I", codigo, p + 4)[0] == 0x28293, codigo[p:p + 10].hex()
        hi = (alvo + 0x800) & 0xFFFFF000
        struct.pack_into("<II", codigo, p, hi | 0x2B7, ((alvo - hi) & 0xFFF) << 20 | 0x28293)
    img += codigo
    end = lambda n: BASE + ini + sim[n]
    # main: "lb s5,1402(gp)" + "jal relogio" -> chamada do gancho (esse trecho é copiado para a RAM)
    troca(img, 0x7E58, bytes.fromhex("8b0aa057efd08fc0"), chama_longe(end("volta_gancho")))
    # não apagar o outro banco ao ligar (era o preparo do OTA por Bluetooth)
    troca(img, 0x11B5C, bytes.fromhex("ef40807d"), struct.pack("<I", 0x13))
    # Config, teclas, macros e pareamentos do V0105 ficam como estão (ver as portas em volta.rs), e
    # esta imagem usa os padrões que já nascem na RAM.
    troca(img, 0xAD44, bytes.fromhex("411122c4"), pula(BASE + 0xAD44, end("porta_apaga")))  # apagar setor
    troca(img, 0xACE0, bytes.fromhex("011126ca"), pula(BASE + 0xACE0, end("porta_grava")))  # gravar página
# a rotina da config apaga tudo se não reconhecer o formato: só a primeira parte roda
    troca(img, 0x1011A, bytes.fromhex("70089305"), pula(BASE + 0x1011A, end("padroes")))
    troca(img, 0x89F0, bytes.fromhex("ef80dffd"), struct.pack("<I", 0x13))  # religar a trava da flash
    # comando VIA 0x03
    troca(img, 0x20B3C + 4 * 3, struct.pack("<I", 0x2001BDC4), struct.pack("<I", end("le_flash")))
    # começo da rotina que anima a tela: pausa durante um envio
    alvo = end("gancho_anima")
    hi = (alvo + 0x800) & 0xFFFFF000
    troca(img, 0x772C, bytes.fromhex("8b674056a1e70111"),
          struct.pack("<II", hi | 0x2B7, ((alvo - hi) & 0xFFF) << 20 | 5 << 15 | 0x67))  # lui t0; jr t0
    # comando 0x10 da FF1C (vídeo): era um dos que só respondem erro
    troca(img, 0x21110 + 4 * 0x10, struct.pack("<I", 0x8E44), struct.pack("<I", end("video")))
    # comando VIA 0x04
    troca(img, 0x20B3C + 4 * 4, struct.pack("<I", 0x2001BDC4), struct.pack("<I", end("tela_via")))
    while len(img) % 16:
        img.append(0xFF)
    struct.pack_into("<I", img, 0x18, len(img) + 4)
    img += struct.pack("<I", crc(img))
    pathlib.Path(sys.argv[2]).write_bytes(img)
    dif = [i for i in range(ini) if img[i] != orig[i]]
    print(f"{sys.argv[2]}: {len(img):#x} bytes, CRC32 {crc(img[:-4]):#010x}, antigo esperado {esperado:#010x}")
    print("código novo:", len(codigo), "bytes em", hex(BASE + ini), {k: hex(BASE + ini + v) for k, v in sim.items() if k in ("volta_gancho", "le_flash", "tela_via", "gancho_anima", "imagem_via", "video")})
    print("bytes alterados no original:", " ".join(hex(i) for i in dif))


main()
