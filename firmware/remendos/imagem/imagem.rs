//! Image upload and readback over VIA (`04 10` to `04 1B`), over cable or 2.4G. Format in
//! `firmware/README.md`; the compressor is `crates/gmk87-proto/src/frame_codec.rs`.
//!
//! The computer drives: the keyboard assembles the frame in RAM, verifies it, and writes it in short
//! chunks. It only writes to the user's 90 frames (pages 0x26–0x7F), one at a time. Meanwhile the
//! animation stays paused; it resumes at the end, or on its own after 10 s without requests.
//!
//! Response: bytes 0–3 equal to the request's; byte 4 = 0 done, 1 refused, 2 memory busy.
//! Every request can be repeated.
//!
//! `04 1A` and `04 1B` only read: they bring a stretch from anywhere in the image memory (including
//! the system graphics) into RAM and hand it out in 27-byte chunks.
//!
//! `04 1C` to `04 1E` are the lighting: per-key color, adjust and read. They only change RAM.
//!
//! Version 7:
//! - `04 1F`/`04 20`: side LED (3 RGB LEDs under Page Down, numbers 85–87), adjust and read.
//!   They only change RAM (config bytes 28, 29, 31 and 32).
//! - `04 21`/`04 22`: erase and write the system graphics (clock, icons; pages 0–3), one
//!   4 KB chunk at a time, from RAM. They require `'S' 'Y' 'S'` in bytes 5–7.
//! - `04 12` accepts, in bytes 2–3, how many bytes from the start of RAM to sum (0 = all 64,800).
//! - `guarda_desenho`: the clock only draws an item if its header fits on the screen. With an
//!   interrupted write, a corrupted header would leave the screen stuck.
#![feature(no_core, lang_items, rustc_attrs)]
#![allow(internal_features)]
#![no_core]
#![crate_type = "lib"]

#[rustc_builtin_macro]
macro_rules! global_asm {
    () => {};
}
#[lang = "pointee_sized"]
pub trait PointeeSized {}
#[lang = "meta_sized"]
pub trait MetaSized: PointeeSized {}
#[lang = "sized"]
pub trait Sized: MetaSized {}

global_asm!(
    r#"
.option norelax
.text
# RAM between the end of the firmware's variables (0x926e8) and the stack, which grows down from 0xa0000
.equ ESTADO, 0x93000        # +0 paused, +4 time of the last request (volta.rs zeroes at power-on)
.equ PALETA, 0x93100        # 256 colors
.equ QUADRO_RAM, 0x8251c    # gp + 7452: the frame the animation uses
.equ COMANDO, 0x8189c       # gp + 4252: command buffer of the image memory
.equ PIXELS, 32400
.equ BYTES, 64800
.equ RELOGIO, 0x80140200    # 16 MHz
.equ DMA, 1452              # gp: 0 free, 0xFE/0xFD in use, 0xFF read finished

# ---- at the start of the routine that animates the screen (0x2000772c, runs in RAM) ----
gancho_anima:
    li   t0, ESTADO
    lw   t1, 0(t0)
    beqz t1, 1f
    li   t2, RELOGIO
    lw   t2, 0(t2)
    lw   t1, 4(t0)
    sub  t2, t2, t1
    li   t1, 160000000      # 10 s
    bltu t2, t1, 2f
    sw   zero, 0(t0)        # the upload vanished: the screen resumes
    addi sp, sp, -16
    sw   ra, 12(sp)
    li   t0, 0x2001d1fc
    jalr ra, 0(t0)
    lw   ra, 12(sp)
    addi sp, sp, 16
1:  lbu  a5, 1381(gp)       # the instructions the hook replaced
    bnez a5, 2f
    addi sp, sp, -32
    li   t0, 0x7684
    jr   t0
2:  ret

# ---- requests 04 10 to 04 1B: s1 = packet; s2-s4 and ra already saved by the handler ----
imagem_via:
    lbu  s2, 1(s1)
    li   s3, ESTADO
    li   t0, RELOGIO
    lw   t1, 0(t0)
    sw   t1, 4(s3)
    li   t0, 0x10
    beq  s2, t0, comeca
    li   t0, 0x1C
    beq  s2, t0, luz_tecla
    li   t0, 0x1D
    beq  s2, t0, luz_ajusta
    li   t0, 0x1E
    beq  s2, t0, luz_le
    li   t0, 0x1F
    beq  s2, t0, lateral_ajusta
    li   t0, 0x20
    beq  s2, t0, lateral_le
    lw   t0, 0(s3)
    beqz t0, recusa         # only during an upload
    li   t0, 0x21
    beq  s2, t0, apaga_sis
    li   t0, 0x22
    beq  s2, t0, grava_sis
    li   t0, 0x11
    beq  s2, t0, pixels
    li   t0, 0x12
    beq  s2, t0, soma
    li   t0, 0x13
    beq  s2, t0, apaga
    li   t0, 0x14
    beq  s2, t0, ocupada
    li   t0, 0x15
    beq  s2, t0, grava
    li   t0, 0x16
    beq  s2, t0, rele
    li   t0, 0x17
    beq  s2, t0, termina
    li   t0, 0x18
    beq  s2, t0, pixels
    li   t0, 0x19
    beq  s2, t0, paleta
    li   t0, 0x1A
    beq  s2, t0, le_externa
    li   t0, 0x1B
    beq  s2, t0, entrega
recusa:
    li   a0, 1
responde:
    sb   a0, 4(s1)
    li   t0, 0x2001b9f0
    jr   t0
espere:
    li   a0, 2
    j    responde
feito:
    li   a0, 0
    j    responde

comeca:
    li   t0, 1
    sw   t0, 0(s3)
    j    feito
termina:
    sw   zero, 0(s3)
    li   t0, 0x2001d1fc
    jalr ra, 0(t0)
    j    feito

ocupada:
    jal  ra, livre
    beqz a0, espere
    j    feito

# ---- paleta: 2 = first color, 3 = how many (1-14), 4.. = colors ----
paleta:
    lbu  t0, 2(s1)
    lbu  t1, 3(s1)
    beqz t1, recusa
    li   t2, 14
    bltu t2, t1, recusa
    add  t2, t0, t1
    li   t3, 256
    bltu t3, t2, recusa
    li   t2, PALETA
    slli t0, t0, 1
    add  t2, t2, t0
    slli t1, t1, 1
    addi t3, s1, 4
1:  lbu  t0, 0(t3)
    sb   t0, 0(t2)
    addi t3, t3, 1
    addi t2, t2, 1
    addi t1, t1, -1
    bnez t1, 1b
    j    feito

# ---- pixels: 2-3 = first pixel, 4-31 = operations; 0x18 uses the palette ----
# a0 = read pointer, a1 = end of packet, a2 = pixel, a3 = total, a4 = destination, a5 = bytes per pixel
pixels:
    lbu  a2, 2(s1)
    lbu  t0, 3(s1)
    slli t0, t0, 8
    or   a2, a2, t0
    li   a3, PIXELS
    bgeu a2, a3, recusa
    li   a4, QUADRO_RAM
    slli t0, a2, 1
    add  a4, a4, t0
    addi a0, s1, 4
    addi a1, s1, 32
    li   a5, 2
    li   t0, 0x18
    bne  s2, t0, 1f
    li   a5, 1
1:  bgeu a2, a3, feito
    bgeu a0, a1, feito
    lbu  t0, 0(a0)
    addi a0, a0, 1
    andi t1, t0, 63
    addi t1, t1, 1
    srli t0, t0, 6
    li   t2, 64
    bne  t1, t2, 2f
    addi t2, a0, 2
    bltu a1, t2, recusa
    lbu  t1, 0(a0)
    lbu  t2, 1(a0)
    slli t2, t2, 8
    or   t1, t1, t2
    addi a0, a0, 2
    beqz t1, recusa
2:  sub  t2, a3, a2         # t1 pixels must fit in the frame
    bltu t2, t1, recusa
    add  a2, a2, t1
    beqz t0, literais
    li   t2, 1
    beq  t0, t2, mantem
    li   t2, 2
    beq  t0, t2, repete
    # copy from behind
    addi t2, a0, 2
    bltu a1, t2, recusa
    lbu  t2, 0(a0)
    lbu  t3, 1(a0)
    slli t3, t3, 8
    or   t2, t2, t3
    addi a0, a0, 2
    beqz t2, recusa
    sub  t3, a2, t1         # cannot go before the start
    bltu t3, t2, recusa
    slli t2, t2, 1
    sub  t2, a4, t2
3:  lhu  t3, 0(t2)
    sh   t3, 0(a4)
    addi t2, t2, 2
    addi a4, a4, 2
    addi t1, t1, -1
    bnez t1, 3b
    j    1b
mantem:
    slli t1, t1, 1
    add  a4, a4, t1
    j    1b
literais:
    mul  t2, t1, a5
    add  t2, t2, a0
    bltu a1, t2, recusa
4:  jal  t6, cor
    sh   t3, 0(a4)
    addi a4, a4, 2
    addi t1, t1, -1
    bnez t1, 4b
    j    1b
repete:
    add  t2, a0, a5
    bltu a1, t2, recusa
    jal  t6, cor
5:  sh   t3, 0(a4)
    addi a4, a4, 2
    addi t1, t1, -1
    bnez t1, 5b
    j    1b
cor:                        # t3 = next pixel; returns via t6; uses t4
    lbu  t3, 0(a0)
    addi a0, a0, 1
    li   t4, 1
    beq  a5, t4, 6f
    lbu  t4, 0(a0)
    addi a0, a0, 1
    slli t4, t4, 8
    or   t3, t3, t4
    jr   t6
6:  slli t3, t3, 1
    li   t4, PALETA
    add  t3, t3, t4
    lhu  t3, 0(t3)
    jr   t6

# ---- soma: CRC32 (without final inversion) of the frame in RAM, in bytes 5-8 ----
# 2-3 = how many bytes from the start to sum (0 = all)
soma:
    lbu  t1, 2(s1)
    lbu  t0, 3(s1)
    slli t0, t0, 8
    or   t1, t1, t0
    li   t0, BYTES
    bltu t0, t1, recusa
    bnez t1, 1f
    mv   t1, t0
1:  mv   s4, t1
    jal  ra, livre
    beqz a0, espere
    li   t0, QUADRO_RAM
    add  t1, s4, t0
    li   a0, -1
    la   t4, meia_tabela
1:  lbu  t2, 0(t0)
    xor  a0, a0, t2
    andi t2, a0, 15
    slli t2, t2, 2
    add  t2, t2, t4
    lw   t2, 0(t2)
    srli a0, a0, 4
    xor  a0, a0, t2
    andi t2, a0, 15
    slli t2, t2, 2
    add  t2, t2, t4
    lw   t2, 0(t2)
    srli a0, a0, 4
    xor  a0, a0, t2
    addi t0, t0, 1
    bltu t0, t1, 1b
    sb   a0, 5(s1)
    srli a0, a0, 8
    sb   a0, 6(s1)
    srli a0, a0, 8
    sb   a0, 7(s1)
    srli a0, a0, 8
    sb   a0, 8(s1)
    j    feito

# ---- frame page from byte 2 -> s4 (0-89 only); does not return if invalid ----
pagina:
    lbu  s4, 2(s1)
    li   t0, 90
    bgeu s4, t0, recusa
    addi s4, s4, 0x26
pagina_livre:
    addi sp, sp, -16
    sw   ra, 12(sp)
    jal  ra, livre
    lw   ra, 12(sp)
    addi sp, sp, 16
    beqz a0, espere
    ret

# ---- system page (0-3) from byte 2 -> s4, with 'S' 'Y' 'S' in bytes 5-7 ----
pagina_sis:
    lbu  t0, 5(s1)
    li   t1, 'S'
    bne  t0, t1, recusa
    lbu  t0, 6(s1)
    li   t1, 'Y'
    bne  t0, t1, recusa
    lbu  t0, 7(s1)
    li   t1, 'S'
    bne  t0, t1, recusa
    lbu  s4, 2(s1)
    li   t0, 4
    bgeu s4, t0, recusa
    j    pagina_livre

apaga_sis:                  # 04 21 page 0 0 'S' 'Y' 'S'
    jal  ra, pagina_sis
    j    apaga_s4

grava_sis:                  # 04 22 page chunk(0-15) source(0-14) 'S' 'Y' 'S': 4 KB from RAM
    jal  ra, pagina_sis
    lbu  t0, 3(s1)
    li   t1, 16
    bgeu t0, t1, recusa
    lbu  t2, 4(s1)
    li   t1, 15             # 15 x 4 KB fit in the 64,800 bytes
    bgeu t2, t1, recusa
    slli t0, t0, 12
    slli a0, s4, 16
    or   a0, a0, t0
    li   a1, 4096
    slli t2, t2, 12
    li   a2, QUADRO_RAM
    add  a2, a2, t2
    jal  ra, grava_ext
    j    feito

apaga:                      # only starts it; the caller polls with 04 14
    jal  ra, pagina
apaga_s4:
    li   t0, 0x20014a64     # enables writing
    jalr ra, 0(t0)
    li   a0, 2
    li   a1, 0x140
    li   t0, 0x200149d8     # selects the memory
    jalr ra, 0(t0)
    li   t1, COMANDO        # 0xD8 = erase 64 KB, plus the address
    li   t0, 0xD8
    sb   t0, 0(t1)
    sb   s4, 1(t1)
    sh   zero, 2(t1)
    li   a0, 4
    li   a1, 0
    li   a2, 1
    li   t0, 0x20015c44
    jalr ra, 0(t0)
    j    feito

grava:                      # 3 = 4 KB chunk (0-15)
    jal  ra, pagina
    lbu  t0, 3(s1)
    li   t1, 16
    bgeu t0, t1, recusa
    li   a1, 4096
    li   t1, 15
    bne  t0, t1, 1f
    li   a1, BYTES - 15*4096
1:  slli t0, t0, 12
    slli a0, s4, 16
    or   a0, a0, t0
    li   a2, QUADRO_RAM
    add  a2, a2, t0
    jal  ra, grava_ext
    j    feito

rele:                       # brings the written frame back into RAM; ready when 04 14 says so
    jal  ra, pagina
    slli a0, s4, 16
    li   a1, BYTES
    li   t0, 0x200160ac
    jalr ra, 0(t0)
    j    feito

# ---- le_externa: 2-3 = position in 4 KB units; brings 64800 bytes; ready when 04 14 says so ----
le_externa:
    lbu  s4, 2(s1)
    lbu  t0, 3(s1)
    slli t0, t0, 8
    or   s4, s4, t0
    li   t0, 0x7F1          # the stretch must fit in the 8 MB
    bgeu s4, t0, recusa
    jal  ra, livre
    beqz a0, espere
    slli a0, s4, 12
    li   a1, BYTES
    li   t0, 0x200160ac
    jalr ra, 0(t0)
    j    feito

# ---- entrega: 2-3 = 27-byte chunk (0-2399) of the frame in RAM, into bytes 5-31 ----
entrega:
    lbu  t0, 2(s1)
    lbu  t1, 3(s1)
    slli t1, t1, 8
    or   t0, t0, t1
    li   t1, BYTES / 27
    bgeu t0, t1, recusa
    lbu  t1, DMA(gp)        # read still in progress
    bnez t1, espere
    li   t1, 27
    mul  t0, t0, t1
    li   t2, QUADRO_RAM
    add  t2, t2, t0
    addi t3, s1, 5
1:  lbu  t0, 0(t2)
    sb   t0, 0(t3)
    addi t2, t2, 1
    addi t3, t3, 1
    addi t1, t1, -1
    bnez t1, 1b
    j    feito

# ---- luz_tecla: 2 = first LED, 3 = how many (1-9), 5.. = RGB of each ----
.equ COR_TECLA, -596        # gp: 3 bytes per LED, used by effect 0x55
.equ CONFIG, -736           # gp
.equ LEDS, 85
luz_tecla:
    lbu  t0, 2(s1)
    lbu  t1, 3(s1)
    addi t2, t1, -1
    li   t3, 9
    bgeu t2, t3, recusa
    add  t2, t0, t1
    li   t3, LEDS
    bltu t3, t2, recusa
    li   t3, 3
    mul  t0, t0, t3
    mul  t1, t1, t3
    addi t2, gp, COR_TECLA
    add  t2, t2, t0
    addi t3, s1, 5
1:  lbu  t0, 0(t3)
    sb   t0, 0(t2)
    addi t3, t3, 1
    addi t2, t2, 1
    addi t1, t1, -1
    bnez t1, 1b
    j    feito

# ---- luz_ajusta: 5 effect, 6 brightness, 7 interval, 8 rainbow, 9 color (table), 10 white ----
luz_ajusta:
    lbu  t0, 5(s1)
    li   t1, 0x55           # per-key color
    beq  t0, t1, 1f
    li   t1, 19
    bgeu t0, t1, recusa
1:  lbu  t1, 6(s1)
    li   t2, 10
    bgeu t1, t2, recusa
    lbu  t2, 7(s1)
    li   t3, 5
    bgeu t2, t3, recusa
    lbu  t3, 8(s1)
    li   t4, 2
    bgeu t3, t4, recusa
    addi t4, gp, CONFIG
    sb   t0, 1(t4)
    sb   t1, 2(t4)
    sb   t2, 3(t4)
    sb   t3, 5(t4)
    lbu  t0, 9(s1)
    sb   t0, 9(t4)
    li   t1, 3
    mul  t0, t0, t1
    li   t1, 0x200211a4     # the firmware's 256 colors, as in VIA 07
    add  t0, t0, t1
    lbu  t1, 0(t0)
    sb   t1, 6(t4)
    lbu  t1, 1(t0)
    sb   t1, 7(t4)
    lbu  t1, 2(t0)
    sb   t1, 8(t4)
    lbu  t0, 10(s1)
    sb   t0, 0x2f(t4)
    li   t0, 0x2000cf70     # restarts the effect
    jalr ra, 0(t0)
    j    feito

luz_le:
    addi t4, gp, CONFIG
    lbu  t0, 1(t4)
    sb   t0, 5(s1)
    lbu  t0, 2(t4)
    sb   t0, 6(s1)
    lbu  t0, 3(t4)
    sb   t0, 7(s1)
    lbu  t0, 5(t4)
    sb   t0, 8(s1)
    lbu  t0, 9(t4)
    sb   t0, 9(s1)
    lbu  t0, 0x2f(t4)
    sb   t0, 10(s1)
    j    feito

# ---- side LED: 5 mode (0-6), 6 brightness (0-9), 7 rainbow (0/1), 8 color (table index) ----
lateral_ajusta:
    lbu  t0, 5(s1)
    li   t1, 7
    bgeu t0, t1, recusa
    lbu  t1, 6(s1)
    li   t2, 10
    bgeu t1, t2, recusa
    lbu  t2, 7(s1)
    li   t3, 2
    bgeu t2, t3, recusa
    addi t4, gp, CONFIG
    sb   t0, 28(t4)
    sb   t1, 29(t4)
    neg  t2, t2             # 1 -> 0xFF, as Fn+Page Down stores it
    sb   t2, 31(t4)
    lbu  t0, 8(s1)
    sb   t0, 32(t4)
    li   t0, 0x2000cf2c     # restarts the side LED animation (the same thing Fn does)
    jalr ra, 0(t0)
    j    feito

lateral_le:
    addi t4, gp, CONFIG
    lbu  t0, 28(t4)
    sb   t0, 5(s1)
    lbu  t0, 29(t4)
    sb   t0, 6(s1)
    lbu  t0, 31(t4)
    snez t0, t0
    sb   t0, 7(s1)
    lbu  t0, 32(t4)
    sb   t0, 8(s1)
    j    feito

# ---- in the drawing of each clock item (0x20007670, runs in RAM) ----
# Replaces "addi a4, gp, 7460" + "jal 0x20007514". a0-a3 = x0, y0, x1, y1 already offset.
# Only draws if 0 <= x0 < x1 <= 240 and 0 <= y0 < y1 <= 135; otherwise draws nothing.
guarda_desenho:
    li   a4, QUADRO_RAM + 8  # gp + 7460: the pixels, after the header
    bgeu a0, a2, 1f
    bgeu a1, a3, 1f
    li   t0, 240
    bltu t0, a2, 1f
    li   t0, 135
    bltu t0, a3, 1f
    li   t0, 0x7464         # 0x20007514 (sends the rectangle to the LCD), in RAM
    jr   t0
1:  ret

# ---- livre -> a0 = 1 if no transfer is in progress and the memory is ready ----
livre:
    addi sp, sp, -16
    sw   ra, 12(sp)
    lbu  t0, DMA(gp)
    beqz t0, 1f
    li   t1, 0xFF
    li   a0, 0
    bne  t0, t1, 2f
    addi a0, gp, 836        # read finished: what the animation would do (0x200077c0)
    li   t0, 0x2000fd5c
    jalr ra, 0(t0)
    sb   zero, DMA(gp)
1:  li   t0, 0x20014a88     # memory status: bit 0 = busy
    jalr ra, 0(t0)
    andi a0, a0, 1
    xori a0, a0, 1
2:  lw   ra, 12(sp)
    addi sp, sp, 16
    ret

# ---- grava_ext(a0 = address, a1 = size, a2 = source) ----
# The firmware routine (0x200161b4) only writes from its own buffer. This is its beginning, with another source.
grava_ext:
    addi sp, sp, -0x40
    sw   s0, 0x38(sp)
    andi a5, a0, 0xff
    li   s0, 0x100
    sw   s1, 0x34(sp)
    sw   s5, 0x24(sp)
    sw   ra, 0x3c(sp)
    sw   s2, 0x30(sp)
    sw   s3, 0x2c(sp)
    sw   s4, 0x28(sp)
    sw   s6, 0x20(sp)
    sw   s7, 0x1c(sp)
    sw   s8, 0x18(sp)
    sw   s9, 0x14(sp)
    sw   s10, 0x10(sp)
    sw   s11, 0xc(sp)
    sub  s0, s0, a5
    mv   s5, a0
    mv   s1, a1
    bgeu a1, s0, 1f
    mv   s0, a1
1:  lui  s6, 1
    mv   s2, a2
    li   t0, 0x200161ea
    jr   t0

.balign 4
meia_tabela:
    .word 0x00000000, 0x1db71064, 0x3b6e20c8, 0x26d930ac
    .word 0x76dc4190, 0x6b6b51f4, 0x4db26158, 0x5005713c
    .word 0xedb88320, 0xf00f9344, 0xd6d6a3e8, 0xcb61b38c
    .word 0x9b64c2b0, 0x86d3d2d4, 0xa00ae278, 0xbdbdf21c
.balign 16

.globl gancho_anima
.globl imagem_via
.globl guarda_desenho
"#
);
