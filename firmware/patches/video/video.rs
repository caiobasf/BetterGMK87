//! Video over cable: command `0x10` of the `FF1C` interface, free in the V0111. The computer sends
//! 4×4-pixel blocks into the frame in RAM and asks to show it on the LCD. Nothing is written: neither
//! to the image memory nor to flash. It only exists over cable (the 2.4G loop does not read `FF1C`).
//!
//! 64-byte packet: 04, checksum(2), 10, size, operation, x, y, 56 bytes of data.
//!   0 begin: pauses the animation and clears the frame (with response)
//!   1 palette: x = first color, size = 2 bytes per color, high byte first (no response)
//!   2 blocks: x | y << 8 = first block; data = up to 11 of [skip, color0, color1, mask(2)];
//!     bit n of the mask = pixel n uses color1 (no response)
//!   3 show (with response)
//!   4 end: the animation resumes (with response)
//! Response: 8 bytes, the last = 0 done, 1 refused, 2 screen busy (ask again).
//!
//! It is 60 × 33 blocks, starting at row 1. With no packets for 10 s, the animation resumes on its own.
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
.equ STATE, 0x93000        # same as in image.rs
.equ PALETTE, 0x93100
.equ FRAME_RAM, 0x8251c
.equ BYTES, 64800
.equ CLOCK, 0x80140200
.equ DMA, 1452              # gp
.equ PACKET, 0x81b94       # 64 bytes received
.equ BLOCKS, 60 * 33
.equ ROW, 480             # bytes

# Entered through the main loop's branch (0x20008c6c), which runs in RAM, 0xb0 below. Only uses a*, t* and ra.
video:
    li   a6, PACKET
    li   t0, STATE
    li   t1, CLOCK
    lw   t1, 0(t1)
    sw   t1, 4(t0)
    lbu  t1, 5(a6)
    beqz t1, v_begin
    lw   t2, 0(t0)
    beqz t2, v_outside         # only after beginning
    li   t2, 1
    beq  t1, t2, v_palette
    li   t2, 2
    beq  t1, t2, v_blocks
    li   t2, 3
    beq  t1, t2, v_show
    li   t2, 4
    beq  t1, t2, v_end
v_outside:
    li   t2, 1              # palette and blocks never respond
    beq  t1, t2, v_continue
    li   t2, 2
    beq  t1, t2, v_continue
    li   a0, 1
v_respond:
    sb   a0, 7(a6)
    li   t0, 0x8bcc         # 0x20008c7c: sends the first 8 bytes
    jr   t0
v_continue:
    li   t0, 0x8bf4         # 0x20008ca4: continues the loop without responding
    jr   t0

v_begin:
    li   t1, 1
    sw   t1, 0(t0)
    lbu  t1, DMA(gp)        # does not clear while a transfer is in progress
    beqz t1, 1f
    li   t2, 0xFF
    bne  t1, t2, v_busy
1:  li   t0, FRAME_RAM
    li   t1, BYTES
    add  t1, t1, t0
2:  sw   zero, 0(t0)
    addi t0, t0, 4
    bltu t0, t1, 2b
    li   a0, 0
    j    v_respond
v_busy:
    li   a0, 2
    j    v_respond

v_palette:
    lbu  t0, 6(a6)
    lbu  t1, 4(a6)
    li   t2, 57
    bgeu t1, t2, v_continue
    srli t1, t1, 1
    beqz t1, v_continue
    add  t2, t0, t1
    li   t3, 256
    bltu t3, t2, v_continue
    slli t0, t0, 1
    li   t2, PALETTE
    add  t2, t2, t0
    addi t3, a6, 8
1:  lbu  t0, 0(t3)
    sb   t0, 0(t2)
    lbu  t0, 1(t3)
    sb   t0, 1(t2)
    addi t3, t3, 2
    addi t2, t2, 2
    addi t1, t1, -1
    bnez t1, 1b
    j    v_continue

# a0 = block, a1 = read pointer, a2 = how many remain, a3/a4 = colors, a5 = mask, a7 = destination
v_blocks:
    lbu  a0, 6(a6)
    lbu  t0, 7(a6)
    slli t0, t0, 8
    or   a0, a0, t0
    lbu  t0, 4(a6)
    li   t1, 5
    divu a2, t0, t1
    li   t1, 12
    bgeu a2, t1, v_continue
    addi a1, a6, 8
1:  beqz a2, v_continue
    lbu  t0, 0(a1)
    add  a0, a0, t0
    li   t1, BLOCKS
    bgeu a0, t1, v_continue
    li   t2, PALETTE
    lbu  a3, 1(a1)
    slli a3, a3, 1
    add  a3, a3, t2
    lhu  a3, 0(a3)
    lbu  a4, 2(a1)
    slli a4, a4, 1
    add  a4, a4, t2
    lhu  a4, 0(a4)
    lbu  a5, 3(a1)
    lbu  t0, 4(a1)
    slli t0, t0, 8
    or   a5, a5, t0
    li   t0, 60
    divu t1, a0, t0         # block row
    mul  t2, t1, t0
    sub  t2, a0, t2         # column
    li   t0, ROW * 4
    mul  t1, t1, t0
    slli t2, t2, 3
    li   a7, FRAME_RAM + ROW
    add  a7, a7, t1
    add  a7, a7, t2
    li   t1, 4
2:  li   t2, 4
3:  andi t0, a5, 1
    mv   t3, a3
    beqz t0, 4f
    mv   t3, a4
4:  sh   t3, 0(a7)
    addi a7, a7, 2
    srli a5, a5, 1
    addi t2, t2, -1
    bnez t2, 3b
    addi a7, a7, ROW - 8
    addi t1, t1, -1
    bnez t1, 2b
    addi a0, a0, 1
    addi a1, a1, 5
    addi a2, a2, -1
    j    1b

v_show:
    lbu  t0, DMA(gp)
    beqz t0, 1f
    li   t1, 0xFF
    bne  t0, t1, v_busy
    addi a0, gp, 836        # read finished, as in image.rs
    li   t0, 0x2000fd5c
    jalr ra, 0(t0)
    sb   zero, DMA(gp)
1:  li   a0, 0
    li   a1, 0
    li   a2, 240
    li   a3, 135
    li   a4, FRAME_RAM
    li   t0, 0x7464         # 0x20007514: rectangle from RAM to the LCD
    jalr ra, 0(t0)
    li   a6, PACKET
    li   a0, 0
    j    v_respond

v_end:
    sw   zero, 0(t0)
    li   t0, 0x2001d1fc
    jalr ra, 0(t0)
    li   a6, PACKET
    li   a0, 0
    j    v_respond
.balign 16

.globl video
"#
);
