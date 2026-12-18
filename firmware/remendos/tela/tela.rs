//! VIA command 0x04 (free in the V0111): identifies the project firmware and switches screens, over
//! cable or 2.4G. It only changes RAM: nothing is written, and on power-up the last saved config applies.
//!
//! Identify: request `04 00`. Response `04 00 'K' 'S' version features connection mode q0 q1 delay(2)`.
//!   features: bit 0 = screen switching, bit 1 = flash read (0x03), bit 2 = confirm/rollback,
//!   bit 3 = image upload, bit 4 = image memory read,
//!   bit 5 = lighting, bit 6 = video over cable, bit 7 = side LED and writing of the system
//!   graphics (v7). connection: 2 cable, 1 2.4G.
//!   Byte 12 (v8), features 2: bit 0 = generic rollback (update without the V0105), bit 1 = save
//!   settings (04 23-04 25), bit 2 = set the time (04 26), bit 3 = macros and keys read from RAM,
//!   bit 4 = firmware and bank state (04 27), bit 5 (v9) = battery (04 28). Requests 04 23 and
//!   up: volta.rs.
//! Switch: request `04 01 mode q0 q1 delay(2)`, fields as in the screen config (PROTOCOLO.md §6 and
//!   §7.1), delay in ms with the low byte first. Response: byte 2 becomes 0 = done, 1 = refused.
//!   Accepts mode 0–2, counts of 1 or more summing up to 90, and a delay of 60 ms or more.
//!
//! Firmware without this patch answers `01 xx 09` ("command not handled").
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
.equ CONFIG, -736           # screen config, relative to gp
.equ MODO, 0x21
.equ QUADROS0, 0x22
.equ ATRASO, 0x2B
.equ QUADROS1, 0x2E

# s1 = packet; s2-s4 and ra already saved by the VIA handler
tela_via:
    addi s2, gp, CONFIG
    lbu  t0, 1(s1)
    beqz t0, identifica
    li   t1, 1
    beq  t0, t1, troca
    li   t1, 2              # confirm and rollback live in volta.rs
    beq  t0, t1, vai_confirma
    li   t1, 3
    beq  t0, t1, vai_volta
    li   t1, 0x23           # saved settings and time: volta.rs
    bgeu t0, t1, vai_ajustes
    li   t1, 0x10           # image upload: imagem.rs
    bgeu t0, t1, vai_imagem
    li   t0, 0x2001bdc4     # "command not handled"
    jr   t0

vai_confirma:
    .option push
    .option norvc
    lui  t0, 0              # monta.py puts the address of pede_confirma here
    addi t0, t0, 0
    .option pop
    jr   t0
vai_volta:
    .option push
    .option norvc
    lui  t0, 0              # and that of pede_volta here
    addi t0, t0, 0
    .option pop
    jr   t0
vai_ajustes:
    .option push
    .option norvc
    lui  t0, 0              # and that of ajustes_via here
    addi t0, t0, 0
    .option pop
    jr   t0
vai_imagem:
    .option push
    .option norvc
    lui  t0, 0              # and that of imagem_via here
    addi t0, t0, 0
    .option pop
    jr   t0

identifica:
    li   t0, 'K'
    sb   t0, 2(s1)
    li   t0, 'S'
    sb   t0, 3(s1)
    li   t0, 9
    sb   t0, 4(s1)
    li   t0, 255
    sb   t0, 5(s1)
    li   t0, 0x3F
    sb   t0, 12(s1)
    lbu  t0, 1039(gp)
    sb   t0, 6(s1)
    lbu  t0, MODO(s2)
    sb   t0, 7(s1)
    lbu  t0, QUADROS0(s2)
    sb   t0, 8(s1)
    lbu  t0, QUADROS1(s2)
    sb   t0, 9(s1)
    lbu  t0, ATRASO(s2)
    sb   t0, 10(s1)
    lbu  t0, ATRASO+1(s2)
    sb   t0, 11(s1)
    j    responde

troca:
    lbu  t0, 2(s1)
    lbu  t1, 3(s1)
    lbu  t2, 4(s1)
    lbu  t3, 5(s1)
    lbu  t4, 6(s1)
    li   a0, 2
    bltu a0, t0, recusa
    beqz t1, recusa
    beqz t2, recusa
    add  a0, t1, t2
    li   a1, 90
    bltu a1, a0, recusa
    slli a0, t4, 8
    or   a0, a0, t3
    li   a1, 60
    bltu a0, a1, recusa
    sb   t0, MODO(s2)
    sb   t1, QUADROS0(s2)
    sb   t2, QUADROS1(s2)
    sb   t3, ATRASO(s2)
    sb   t4, ATRASO+1(s2)
    li   t0, 0x2001d1fc     # redraws, as the Fn keys and command 0x06 do
    jalr ra, 0(t0)
    sb   zero, 2(s1)
    j    responde
recusa:
    li   t0, 1
    sb   t0, 2(s1)
responde:
    li   t0, 0x2001b9f0     # common exit: sends the response, on any connection
    jr   t0
.balign 16

.globl tela_via
.globl vai_confirma
.globl vai_volta
.globl vai_imagem
.globl vai_ajustes
"#
);
