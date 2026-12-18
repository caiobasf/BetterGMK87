//! Rollback routine to the old firmware + flash read over VIA, for the V0111 image.
//! Built by `../monta.py`; only works with the V0111 of CRC32 0xB8904DD7.
//!
//! `volta`: runs every time the keyboard powers on, right after `sys_init`. It reactivates the old
//! firmware in the other bank and deactivates this one, which keeps running until power-off. Order
//! (power may fail at any point):
//!   1. checks the CRC of the whole old image; if its 1st sector is unusable, uses the spare copy;
//!   2. writes the spare of the 1st sector (already with the 0x4B marker) and verifies it;
//!   3. erases and rewrites the old image's 1st sector with a blank marker, verifies the CRC, and only
//!      then writes the marker, by itself (there is never a valid marker over half-written content);
//!   4. zeroes this firmware's marker.
//! Beforehand, it releases the flash write lock if it is engaged (the firmware engages it at startup).
//! If anything fails verification, it leaves its own marker alone and the keyboard keeps booting this image.
//!
//! This automatic rollback applies until the image is **confirmed** (VIA `04 02 'S' 'I' 'M'`): then it
//! reactivates itself, deactivates the old one without erasing it, and stays as the boot image. `04 03
//! 'V' 'O' 'L'` performs the rollback immediately when requested. In both, there is always one intact,
//! active firmware.
//!
//! `le_flash`: VIA command 0x03 (free in the V0111). Request: 03, address (3 bytes, high byte first),
//! size 1–27. Response: the same 5 bytes and the data. Read-only.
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
.equ MARCA, 0x20            # position of the active marker
.equ ATIVO, 0x4B
.equ RESERVA, 0x30000       # inside our bank, after the image
.equ CONFIRMA, 0x31000      # this image's CRC written here = confirmed
.equ CONFIG, -736           # config in use, relative to gp
.equ QUADRO, 0x1000         # 1st sector on the stack

# ---- hook: replaces "lb s5, 1402(gp)" + "jal relogio" in main ----
volta_gancho:
    addi sp, sp, -16
    sw   ra, 12(sp)
    lb   s5, 1402(gp)
    li   t0, 0x93000        # ESTADO of imagem.rs: no upload in progress
    sw   zero, 0(t0)
    jal  ra, confirmada
    bnez a0, 1f
    jal  ra, volta
1:
    li   t0, 0x51b4         # relogio (0x20005264, runs in RAM)
    jalr ra, 0(t0)
    lw   ra, 12(sp)
    addi sp, sp, 16
    ret

# ---- volta() ----
# s0 = our bank, s1 = old bank, s2 = source of the 1st sector, s3 = buffer, s4 = page
volta:
    addi sp, sp, -32
    sw   ra, 28(sp)
    sw   s0, 24(sp)
    sw   s1, 20(sp)
    sw   s2, 16(sp)
    sw   s3, 12(sp)
    sw   s4, 8(sp)
    li   t0, QUADRO
    sub  sp, sp, t0
    mv   s3, sp

    jal  ra, destrava
    j    tem_antigo
# ---- unlocks the flash; uses s4 ----
destrava:
    addi sp, sp, -16
    sw   ra, 12(sp)
    li   a0, 0x05           # lock: BP bits of the 1st register or CMP of the 2nd
    li   t0, 0x2000abec     # reads a status register
    jalr ra, 0(t0)
    andi s4, a0, 0x7C
    li   a0, 0x35
    li   t0, 0x2000abec
    jalr ra, 0(t0)
    andi a0, a0, 0x40
    or   s4, s4, a0
    beqz s4, destravada
    li   t0, 0x2000ac1c     # flash model, which the unlock routine consults
    jalr ra, 0(t0)
    sw   a0, 0x17c(zero)
    li   t0, 0x1868         # unlock (0x20001918, runs in RAM)
    jalr ra, 0(t0)
destravada:
    lw   ra, 12(sp)
    addi sp, sp, 16
    ret
# ---- s0 = our bank, s1 = the other one ----
bancos:
    li   t0, 0x80140104     # remapping: 0 = running from bank 0
    lhu  t1, 0(t0)
    li   s1, 0x40000
    li   s0, 0
    beqz t1, 1f
    li   s0, 0x40000
    li   s1, 0
1:  ret

tem_antigo:
    jal  ra, bancos
    mv   s2, s1
    mv   a0, s1
    mv   a1, s1
    jal  ra, confere
    bnez a0, antigo_ok
    li   t0, RESERVA
    add  s2, s0, t0
    mv   a0, s2
    mv   a1, s1
    jal  ra, confere
    beqz a0, fim            # there is no old image to roll back to
    mv   a0, s2             # the spare already has the right marker
    mv   a1, s3
    li   a2, 0x1000
    jal  ra, le
    j    regrava

antigo_ok:
    mv   a0, s1             # whole 1st sector, with the marker as it is in flash
    mv   a1, s3
    li   a2, 0x1000
    jal  ra, le
    lbu  t0, MARCA(s3)
    li   t1, ATIVO
    beq  t0, t1, desativa   # already reactivated on an earlier boot
    sb   t1, MARCA(s3)
    li   t0, RESERVA
    add  s2, s0, t0
    mv   a0, s2
    jal  ra, grava_setor
    mv   a0, s2
    mv   a1, s1
    jal  ra, confere
    beqz a0, fim
    mv   a0, s2
    jal  ra, ativa
    beqz a0, fim

regrava:
    mv   a0, s1
    jal  ra, grava_setor
    mv   a0, s1
    mv   a1, s1
    jal  ra, confere
    beqz a0, fim
    mv   a0, s1
    jal  ra, ativa
    beqz a0, fim

desativa:
    sb   zero, 0(s3)
    addi a0, s0, MARCA
    mv   a1, s3
    li   a2, 1
    jal  ra, programa
fim:
    li   t0, QUADRO
    add  sp, sp, t0
    lw   s4, 8(sp)
    lw   s3, 12(sp)
    lw   s2, 16(sp)
    lw   s1, 20(sp)
    lw   s0, 24(sp)
    lw   ra, 28(sp)
    addi sp, sp, 32
    ret

# ---- confirmada -> a0 = 1 if this image's CRC is in CONFIRMA; a1 = that CRC ----
confirmada:
    addi sp, sp, -32
    sw   ra, 28(sp)
    sw   s0, 24(sp)
    sw   s1, 20(sp)
    jal  ra, bancos
    li   t0, CONFIRMA
    add  a0, s0, t0
    mv   a1, sp
    li   a2, 4
    jal  ra, le
    addi a0, s0, 0x18       # image size
    addi a1, sp, 4
    li   a2, 4
    jal  ra, le
    lw   a0, 4(sp)
    add  a0, a0, s0
    addi a0, a0, -4         # CRC at its end
    addi a1, sp, 4
    li   a2, 4
    jal  ra, le
    lw   a1, 4(sp)
    lw   a0, 0(sp)
    xor  a0, a0, a1
    seqz a0, a0
    lw   s1, 20(sp)
    lw   s0, 24(sp)
    lw   ra, 28(sp)
    addi sp, sp, 32
    ret

# ---- confirma() -> a0 = 1 on success. Only during the trial: the old image active and verified ----
confirma:
    addi sp, sp, -32
    sw   ra, 28(sp)
    sw   s0, 24(sp)
    sw   s1, 20(sp)
    sw   s2, 16(sp)
    sw   s3, 12(sp)
    sw   s4, 8(sp)
    li   t0, QUADRO
    sub  sp, sp, t0
    mv   s3, sp
    jal  ra, bancos
    jal  ra, destrava
    # the old image must be intact and carry the marker: it is what boots if power fails here
    mv   a0, s1
    mv   a1, s1
    jal  ra, confere
    beqz a0, 9f
    addi a0, s1, MARCA
    mv   a1, s3
    li   a2, 1
    jal  ra, le
    lbu  t0, 0(s3)
    li   t1, ATIVO
    bne  t0, t1, 8f
    # confirmation record
    jal  ra, confirmada
    sw   a1, 0(s3)
    li   t0, CONFIRMA
    add  s2, s0, t0
    mv   a1, s2
    li   a0, 0x20
    li   a2, 1
    li   a3, 0
    li   a4, 0
    jal  ra, envia
    mv   a0, s2
    mv   a1, s3
    li   a2, 4
    jal  ra, programa
    jal  ra, confirmada
    beqz a0, 9f
    # our 1st sector, with a blank marker; verify; mark
    mv   a0, s0
    mv   a1, s3
    li   a2, 0x1000
    jal  ra, le
    mv   a0, s0
    jal  ra, grava_setor
    mv   a0, s0
    jal  ra, compara
    beqz a0, 9f
    mv   a0, s0
    jal  ra, ativa
    beqz a0, 9f
    # now both are valid; deactivate the old one, without erasing
    sb   zero, 0(s3)
    addi a0, s1, MARCA
    mv   a1, s3
    li   a2, 1
    jal  ra, programa
    li   a0, 1
    j    9f
8:  li   a0, 0
9:  li   t0, QUADRO
    add  sp, sp, t0
    lw   s4, 8(sp)
    lw   s3, 12(sp)
    lw   s2, 16(sp)
    lw   s1, 20(sp)
    lw   s0, 24(sp)
    lw   ra, 28(sp)
    addi sp, sp, 32
    ret

# ---- compara(a0 = sector) -> a0 = 1 if equal to buffer s3, marker aside ----
compara:
    addi sp, sp, -288
    sw   ra, 284(sp)
    sw   s0, 280(sp)
    mv   s0, a0
    li   s4, 0
1:  add  a0, s0, s4
    mv   a1, sp
    li   a2, 256
    jal  ra, le
    li   t3, 0
2:  add  t0, sp, t3
    lbu  t0, 0(t0)
    add  t1, s4, t3
    add  t2, s3, t1
    lbu  t2, 0(t2)
    beq  t0, t2, 3f
    li   t0, MARCA
    bne  t1, t0, 4f
3:  addi t3, t3, 1
    li   t0, 256
    bltu t3, t0, 2b
    add  s4, s4, t3
    li   t0, 0x1000
    bltu s4, t0, 1b
    li   a0, 1
    j    5f
4:  li   a0, 0
5:  lw   s0, 280(sp)
    lw   ra, 284(sp)
    addi sp, sp, 288
    ret

# ---- VIA 04 02 and 04 03: s1 = packet; the keyword prevents triggering by accident ----
pede_confirma:
    li   t1, 0x4D4953       # 'S' 'I' 'M'
    jal  ra, palavra
    bnez a0, 1f
    jal  ra, confirma
    seqz a0, a0
    j    1f
pede_volta:
    li   t1, 0x4C4F56       # 'V' 'O' 'L'
    jal  ra, palavra
    bnez a0, 1f
    jal  ra, volta
    jal  ra, voltou
1:  sb   a0, 2(s1)
    li   t0, 0x2001b9f0
    jr   t0
palavra:                    # a0 = 0 if bytes 2-4 equal t1
    lbu  a0, 2(s1)
    lbu  t0, 3(s1)
    slli t0, t0, 8
    or   a0, a0, t0
    lbu  t0, 4(s1)
    slli t0, t0, 16
    or   a0, a0, t0
    xor  a0, a0, t1
    snez a0, a0
    ret
voltou:                     # a0 = 0 if this image ended up deactivated
    addi sp, sp, -32
    sw   ra, 28(sp)
    sw   s0, 24(sp)
    sw   s1, 20(sp)
    jal  ra, bancos
    addi a0, s0, MARCA
    mv   a1, sp
    li   a2, 1
    jal  ra, le
    lbu  a0, 0(sp)
    snez a0, a0
    lw   s1, 20(sp)
    lw   s0, 24(sp)
    lw   ra, 28(sp)
    addi sp, sp, 32
    ret

# ---- grava_setor(a0 = address), data in s3; the marker is left blank (0xFF) ----
grava_setor:
    addi sp, sp, -16
    sw   ra, 12(sp)
    sw   s0, 8(sp)
    mv   s0, a0
    mv   a1, a0
    li   a0, 0x20           # erase 4 KB sector
    li   a2, 1
    li   a3, 0
    li   a4, 0
    jal  ra, envia
    li   t0, 0xFF
    sb   t0, MARCA(s3)
    li   s4, 0x1000
1:
    addi s4, s4, -256
    add  a0, s0, s4
    add  a1, s3, s4
    li   a2, 256
    jal  ra, programa
    bnez s4, 1b
    li   t0, ATIVO
    sb   t0, MARCA(s3)
    lw   s0, 8(sp)
    lw   ra, 12(sp)
    addi sp, sp, 16
    ret

# ---- ativa(a0 = sector base) writes the marker -> a0 = 1 if it ended up 0x4B ----
ativa:
    addi sp, sp, -16
    sw   ra, 12(sp)
    addi a0, a0, MARCA
    sw   a0, 8(sp)
    addi a1, s3, MARCA
    li   a2, 1
    jal  ra, programa
    lw   a0, 8(sp)
    addi a1, sp, 4
    li   a2, 1
    jal  ra, le
    lbu  a0, 4(sp)
    addi a0, a0, -ATIVO
    seqz a0, a0
    lw   ra, 12(sp)
    addi sp, sp, 16
    ret

# ---- confere(a0 = where the 1st sector is, a1 = bank) -> a0 = 1 if the CRC32 is the expected one ----
# The marker counts as 0x4B, as in the firmware. s0 sector, s1 bank, s2 position, s3 end, s4 crc
confere:
    addi sp, sp, -304
    sw   ra, 300(sp)
    sw   s0, 296(sp)
    sw   s1, 292(sp)
    sw   s2, 288(sp)
    sw   s3, 284(sp)
    sw   s4, 280(sp)
    mv   s0, a0
    mv   s1, a1
    addi a0, a0, 0x18       # image size, CRC included
    mv   a1, sp
    li   a2, 4
    jal  ra, le
    lw   s3, 0(sp)
    li   t0, 0x2000
    bltu s3, t0, nao
    li   t0, RESERVA
    bltu t0, s3, nao
    addi s3, s3, -4
    add  a0, s1, s3
    mv   a1, sp
    li   a2, 4
    jal  ra, le
    lw   t0, 0(sp)
    lw   t1, esperado_rel
    bne  t0, t1, nao
    li   s2, 0
    li   s4, -1
2:
    add  a0, s1, s2
    li   t0, 0x1000
    bgeu s2, t0, 3f
    add  a0, s0, s2
3:
    mv   a1, sp
    li   a2, 256
    jal  ra, le
    bnez s2, 4f
    li   t0, ATIVO
    sb   t0, MARCA(sp)
4:
    sub  t0, s3, s2         # bytes in this page
    li   t1, 256
    bleu t0, t1, 5f
    mv   t0, t1
5:
    add  s2, s2, t0
    mv   t2, sp
    add  t3, sp, t0
    la   t4, tabela
6:
    lbu  t0, 0(t2)
    xor  s4, s4, t0
    andi t1, s4, 15
    slli t1, t1, 2
    add  t1, t1, t4
    lw   t1, 0(t1)
    srli s4, s4, 4
    xor  s4, s4, t1
    andi t1, s4, 15
    slli t1, t1, 2
    add  t1, t1, t4
    lw   t1, 0(t1)
    srli s4, s4, 4
    xor  s4, s4, t1
    addi t2, t2, 1
    bltu t2, t3, 6b
    bltu s2, s3, 2b
    lw   t0, esperado_rel
    xor  a0, s4, t0
    seqz a0, a0
    j    7f
nao:
    li   a0, 0
7:
    lw   s4, 280(sp)
    lw   s3, 284(sp)
    lw   s2, 288(sp)
    lw   s1, 292(sp)
    lw   s0, 296(sp)
    lw   ra, 300(sp)
    addi sp, sp, 304
    ret

# ---- primitives, via the firmware's own routines that already run in RAM ----
# They do not use the ones above (0x2000ace0/0x2000ad44): those may wait on the radio.
le:                         # (address, destination, size)
    mv   a5, a2
    mv   a4, a1
    li   a3, 1
    li   a2, 1
    mv   a1, a0
    li   a0, 0x3B
    li   t0, 0x1294
    j    chama
programa:                   # (address, source, size), without crossing a page
    mv   a4, a2
    mv   a3, a1
    li   a2, 1
    mv   a1, a0
    li   a0, 2
envia:
    li   t0, 0x1790
chama:
    addi sp, sp, -16
    sw   ra, 12(sp)
    csrci 0x7d0, 8
    jalr ra, 0(t0)
    csrsi 0x7d0, 8
    lw   ra, 12(sp)
    addi sp, sp, 16
    ret

# ---- gates at the entry of the firmware's "erase sector" and "write page" ----
# They only let firmware updates through (below 0x80000), and only if this image is still the active
# one, i.e. if no rollback happened. This way the config never changes, the reactivated old image
# cannot be erased and, when no rollback is possible, another firmware can still be installed over cable.
porta_apaga:
    addi sp, sp, -32
    sw   ra, 28(sp)
    jal  ra, pode
    lw   ra, 28(sp)
    addi sp, sp, 32
    beqz t0, 1f
    addi sp, sp, -16        # the two instructions the gate replaced
    sw   s0, 8(sp)
    li   t0, 0x2000ad48
    jr   t0
1:  ret
porta_grava:
    addi sp, sp, -32
    sw   ra, 28(sp)
    jal  ra, pode
    lw   ra, 28(sp)
    addi sp, sp, 32
    beqz t0, 1f
    addi sp, sp, -32
    sw   s1, 20(sp)
    li   t0, 0x2000ace4
    jr   t0
1:  ret

# ---- pode: a0 = address -> t0 = 1 if allowed; preserves a0-a2; uses 0-23(sp) of the caller ----
pode:
    sw   ra, 0(sp)
    sw   a0, 4(sp)
    sw   a1, 8(sp)
    sw   a2, 12(sp)
    li   t0, 0x80000
    bgeu a0, t0, 1f
    li   t0, 0x80140104
    lhu  t1, 0(t0)
    li   a0, MARCA
    beqz t1, 2f
    li   a0, 0x40000 + MARCA
2:  addi a1, sp, 16
    li   a2, 1
    jal  ra, le             # through the flash, not the mapped address, which may be cached
    lbu  t0, 16(sp)
    addi t0, t0, -ATIVO
    seqz t0, t0
    j    3f
1:  li   t0, 0
3:  lw   a2, 12(sp)
    lw   a1, 8(sp)
    lw   a0, 4(sp)
    lw   ra, 0(sp)
    ret

# ---- in place of reading the config: defaults in RAM ----
# Entered after the loop that sets the defaults for the Fn codes and the VIA-protocol shortcuts in use
# (without it the Fn key does not work) and copies the defaults into the tables in use. Then it reuses the
# last config the V0105 saved: lighting, F row and screen. It only reads flash.
padroes:
    addi a0, gp, -2048      # layers 0, 2 and 3
    addi a1, gp, -196
    jal  ra, camada
    addi a1, gp, 284
    jal  ra, camada
    addi a1, gp, 524
    jal  ra, camada
    addi a0, gp, -1808      # layer 1 (Fn)
    addi a1, gp, 44
    jal  ra, camada
    addi a0, gp, -1152      # per-key lighting
    addi a1, gp, -596
    li   a2, 384
    jal  ra, copia
    li   t0, 0xFF           # F1-F12 alone = media keys, as the user used them; with Fn = F1-F12
    sb   t0, CONFIG+27(gp)
    jal  ra, config_antiga
    li   t0, 0x200102b0     # end of the original routine, which restores the registers
    jr   t0
# ---- config_antiga: 48-byte records at 0x83000, the last one counts; free ones start with FFFFFFFF ----
config_antiga:
    addi sp, sp, -80
    sw   ra, 76(sp)
    sw   s0, 72(sp)
    sw   s1, 68(sp)
    li   s0, 0x83000
    li   s1, 0x84000 - 48
1:  bltu s1, s0, 2f
    mv   a0, s0
    mv   a1, sp
    li   a2, 4
    jal  ra, le
    lw   t0, 0(sp)
    li   t1, -1
    beq  t0, t1, 2f
    addi s0, s0, 48
    j    1b
2:  addi s0, s0, -48
    li   t0, 0x83000
    bltu s0, t0, 9f         # none
    mv   a0, s0
    mv   a1, sp
    li   a2, 48
    jal  ra, le
    # only counts if the known fields make sense
    lbu  t0, 0(sp)
    bnez t0, 9f
    lbu  t0, 1(sp)          # effect
    li   t1, 19
    bgeu t0, t1, 9f
    li   t1, 10
    lbu  t0, 2(sp)          # brightness and speed, 0-9
    bgeu t0, t1, 9f
    lbu  t0, 3(sp)
    bgeu t0, t1, 9f
    lbu  t0, 27(sp)         # F row: 0 or FF
    beqz t0, 3f
    li   t1, 0xFF
    bne  t0, t1, 9f
3:  lbu  t0, 33(sp)         # screen mode
    li   t1, 3
    bgeu t0, t1, 9f
    lbu  t0, 34(sp)         # counts: 1 or more, up to 90 in total
    lbu  t1, 46(sp)
    beqz t0, 9f
    beqz t1, 9f
    add  t0, t0, t1
    li   t1, 90
    bltu t1, t0, 9f
    lbu  t0, 43(sp)         # delay
    lbu  t1, 44(sp)
    slli t1, t1, 8
    or   t0, t0, t1
    li   t1, 60
    bltu t0, t1, 9f
    la   t2, campos
4:  lbu  t0, 0(t2)
    beqz t0, 9f
    addi t2, t2, 1
    add  t1, sp, t0
    lbu  t1, 0(t1)
    addi t3, gp, CONFIG
    add  t3, t3, t0
    sb   t1, 0(t3)
    j    4b
9:  lw   s1, 68(sp)
    lw   s0, 72(sp)
    lw   ra, 76(sp)
    addi sp, sp, 80
    ret
camada:
    li   a2, 240
copia:                      # preserves a0
    mv   t1, a0
1:  lbu  t0, 0(t1)
    sb   t0, 0(a1)
    addi t1, t1, 1
    addi a1, a1, 1
    addi a2, a2, -1
    bnez a2, 1b
    ret

# ---- VIA command 0x03; s1 = packet, ra already saved by the handler ----
le_flash:
    lbu  a0, 1(s1)
    lbu  t0, 2(s1)
    lbu  t1, 3(s1)
    slli a0, a0, 8
    or   a0, a0, t0
    slli a0, a0, 8
    or   a0, a0, t1
    lbu  a2, 4(s1)
    addi t0, a2, -1
    li   t1, 27
    bgeu t0, t1, recusa
    add  t0, a0, a2
    li   t1, 0x100000
    bltu t1, t0, recusa
    addi a1, s1, 5
    jal  ra, le
    li   t0, 0x2001b9f0     # common exit: sends the response
    jr   t0
recusa:
    li   t0, 0x2001bdc4     # "command not handled"
    jr   t0

campos:                     # lighting (1-8), F row (27), big LED (28, 29, 31, 32), screen; 0 = end
    .byte 1, 2, 3, 4, 5, 6, 7, 8, 27, 28, 29, 31, 32, 33, 34, 43, 44, 46, 0
.balign 4
esperado_rel:
    .word 0x7A1BC5FC        # CRC32 of the old firmware (monta.py may swap it for testing)
tabela:
    .word 0x00000000, 0x1db71064, 0x3b6e20c8, 0x26d930ac
    .word 0x76dc4190, 0x6b6b51f4, 0x4db26158, 0x5005713c
    .word 0xedb88320, 0xf00f9344, 0xd6d6a3e8, 0xcb61b38c
    .word 0x9b64c2b0, 0x86d3d2d4, 0xa00ae278, 0xbdbdf21c
.balign 16

.globl volta_gancho
.globl le_flash
.globl porta_apaga
.globl porta_grava
.globl padroes
.globl pede_confirma
.globl pede_volta
.globl esperado_rel
"#
);
