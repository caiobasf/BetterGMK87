//! Rollback routine to the old firmware + flash read over VIA, for the V0111 image.
//! Built by `../build_image.py`; only works with the V0111 of CRC32 0xB8904DD7.
//!
//! `rollback`: runs every time the keyboard powers on, right after `sys_init`. It reactivates the old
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
//! Since v8 the rollback is generic: any intact firmware in the other bank qualifies (size at 0x18
//! between 0x2000 and 0x30000, CRC32 in the last 4 bytes, with the marker counted as 0x4B), stock
//! (V0104, V0105, V0111…) or project. If the other bank holds nothing intact, no rollback is possible:
//! this image stays active (it never deactivates itself without an intact firmware in the other bank)
//! and considers itself confirmed, to avoid redoing the check on every power-on. v7 and earlier
//! (`../v7/`) only accepted the V0105 with CRC32 0x7A1BC5FC.
//!
//! v8 also stores the settings (config, per-key color, layers, macros) in two sectors of its own,
//! `0xC0000` and `0xC1000`, which no known firmware uses (V0105 and V0111: config, keys and macros at
//! 0x82000–0x8BFFF; pairings and radio data at 0xFA000–0xFFFFF). See `save` and `load_saved`.
//! VIA requests `04 23`–`04 26` (`settings_via`) and macros/keys read from RAM (`macro_read` etc.).
//!
//! v9: `04 28` reads the battery, using the same two variables as the V0111's battery-icon routine
//! (0x2001CA60): the level in % at `gp+1068` and the charge state at `gp+1502` (0 discharging,
//! 1 charging, 2 full).
//!
//! `read_flash`: VIA command 0x03 (free in the V0111). Request: 03, address (3 bytes, high byte first),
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
.equ MARKER, 0x20            # position of the active marker
.equ ACTIVE, 0x4B
.equ SPARE, 0x30000       # inside our bank, after the image
.equ CONFIRM_REC, 0x31000      # this image's CRC written here = confirmed
.equ CONFIG, -736           # config in use, relative to gp
.equ STACK_FRAME, 0x1000         # 1st sector on the stack

# ---- hook: replaces "lb s5, 1402(gp)" + "jal clock" in main ----
rollback_hook:
    addi sp, sp, -16
    sw   ra, 12(sp)
    lb   s5, 1402(gp)
    li   t0, 0x93000        # STATE of image.rs: no upload in progress
    sw   zero, 0(t0)
    jal  ra, confirmed
    bnez a0, 1f
    jal  ra, rollback
1:
    li   t0, 0x51b4         # clock routine (0x20005264, runs in RAM)
    jalr ra, 0(t0)
    lw   ra, 12(sp)
    addi sp, sp, 16
    ret

# ---- rollback() ----
# s0 = our bank, s1 = old bank, s2 = source of the 1st sector, s3 = buffer, s4 = page
rollback:
    addi sp, sp, -32
    sw   ra, 28(sp)
    sw   s0, 24(sp)
    sw   s1, 20(sp)
    sw   s2, 16(sp)
    sw   s3, 12(sp)
    sw   s4, 8(sp)
    li   t0, STACK_FRAME
    sub  sp, sp, t0
    mv   s3, sp

    jal  ra, unlock
    j    has_old
# ---- unlocks the flash; uses s4 ----
unlock:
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
    beqz s4, unlocked
    li   t0, 0x2000ac1c     # flash model, which the unlock routine consults
    jalr ra, 0(t0)
    sw   a0, 0x17c(zero)
    li   t0, 0x1868         # unlock (0x20001918, runs in RAM)
    jalr ra, 0(t0)
unlocked:
    lw   ra, 12(sp)
    addi sp, sp, 16
    ret
# ---- s0 = our bank, s1 = the other one ----
banks:
    li   t0, 0x80140104     # remapping: 0 = running from bank 0
    lhu  t1, 0(t0)
    li   s1, 0x40000
    li   s0, 0
    beqz t1, 1f
    li   s0, 0x40000
    li   s1, 0
1:  ret

has_old:
    jal  ra, banks
    mv   s2, s1
    mv   a0, s1
    mv   a1, s1
    jal  ra, verify
    bnez a0, old_ok
    li   t0, SPARE
    add  s2, s0, t0
    mv   a0, s2
    mv   a1, s1
    jal  ra, verify
    beqz a0, no_old     # there is no old image to roll back to
    mv   a0, s2             # the spare already has the right marker
    mv   a1, s3
    li   a2, 0x1000
    jal  ra, flash_read
    j    rewrite

old_ok:
    mv   a0, s1             # whole 1st sector, with the marker as it is in flash
    mv   a1, s3
    li   a2, 0x1000
    jal  ra, flash_read
    lbu  t0, MARKER(s3)
    li   t1, ACTIVE
    beq  t0, t1, deactivate   # already reactivated on an earlier boot
    sb   t1, MARKER(s3)
    li   t0, SPARE
    add  s2, s0, t0
    mv   a0, s2
    jal  ra, write_sector
    mv   a0, s2
    mv   a1, s1
    jal  ra, verify
    beqz a0, finish
    mv   a0, s2
    jal  ra, activate
    beqz a0, finish

rewrite:
    mv   a0, s1
    jal  ra, write_sector
    mv   a0, s1
    mv   a1, s1
    jal  ra, verify
    beqz a0, finish
    mv   a0, s1
    jal  ra, activate
    beqz a0, finish

    j    deactivate
no_old:                 # nothing intact in the other bank: this image stays (it is active) and confirms itself
    jal  ra, marker_confirmed
    j    finish

deactivate:
    sb   zero, 0(s3)
    addi a0, s0, MARKER
    mv   a1, s3
    li   a2, 1
    jal  ra, flash_program
finish:
    li   t0, STACK_FRAME
    add  sp, sp, t0
    lw   s4, 8(sp)
    lw   s3, 12(sp)
    lw   s2, 16(sp)
    lw   s1, 20(sp)
    lw   s0, 24(sp)
    lw   ra, 28(sp)
    addi sp, sp, 32
    ret

# ---- confirmed -> a0 = 1 if this image's CRC is in CONFIRM_REC; a1 = that CRC ----
confirmed:
    addi sp, sp, -32
    sw   ra, 28(sp)
    sw   s0, 24(sp)
    sw   s1, 20(sp)
    jal  ra, banks
    li   t0, CONFIRM_REC
    add  a0, s0, t0
    mv   a1, sp
    li   a2, 4
    jal  ra, flash_read
    addi a0, s0, 0x18       # image size
    addi a1, sp, 4
    li   a2, 4
    jal  ra, flash_read
    lw   a0, 4(sp)
    add  a0, a0, s0
    addi a0, a0, -4         # CRC at its end
    addi a1, sp, 4
    li   a2, 4
    jal  ra, flash_read
    lw   a1, 4(sp)
    lw   a0, 0(sp)
    xor  a0, a0, a1
    seqz a0, a0
    lw   s1, 20(sp)
    lw   s0, 24(sp)
    lw   ra, 28(sp)
    addi sp, sp, 32
    ret

# ---- confirm() -> a0 = 1 on success. Only during the trial: the old image active and verified ----
confirm:
    addi sp, sp, -32
    sw   ra, 28(sp)
    sw   s0, 24(sp)
    sw   s1, 20(sp)
    sw   s2, 16(sp)
    sw   s3, 12(sp)
    sw   s4, 8(sp)
    li   t0, STACK_FRAME
    sub  sp, sp, t0
    mv   s3, sp
    jal  ra, banks
    jal  ra, unlock
    # the old image must be intact and carry the marker: it is what boots if power fails here
    mv   a0, s1
    mv   a1, s1
    jal  ra, verify
    beqz a0, only_marker
    addi a0, s1, MARKER
    mv   a1, s3
    li   a2, 1
    jal  ra, flash_read
    lbu  t0, 0(s3)
    li   t1, ACTIVE
    bne  t0, t1, only_marker
    # confirmation record
    jal  ra, marker_confirmed
    beqz a0, 9f
    # our 1st sector, with a blank marker; verify; mark
    mv   a0, s0
    mv   a1, s3
    li   a2, 0x1000
    jal  ra, flash_read
    mv   a0, s0
    jal  ra, write_sector
    mv   a0, s0
    jal  ra, compare
    beqz a0, 9f
    mv   a0, s0
    jal  ra, activate
    beqz a0, 9f
    # now both are valid; deactivate the old one, without erasing
    sb   zero, 0(s3)
    addi a0, s1, MARKER
    mv   a1, s3
    li   a2, 1
    jal  ra, flash_program
    li   a0, 1
    j    9f
only_marker:                   # no active old image to guarantee: it is enough for this image to be active
    addi a0, s0, MARKER
    mv   a1, s3
    li   a2, 1
    jal  ra, flash_read
    lbu  t0, 0(s3)
    li   t1, ACTIVE
    bne  t0, t1, 8f
    jal  ra, marker_confirmed
    j    9f
8:  li   a0, 0
9:  li   t0, STACK_FRAME
    add  sp, sp, t0
    lw   s4, 8(sp)
    lw   s3, 12(sp)
    lw   s2, 16(sp)
    lw   s1, 20(sp)
    lw   s0, 24(sp)
    lw   ra, 28(sp)
    addi sp, sp, 32
    ret

# ---- marker_confirmed: writes this image's CRC to CONFIRM_REC -> a0 = confirmed() ----
marker_confirmed:
    addi sp, sp, -16
    sw   ra, 12(sp)
    sw   s2, 8(sp)
    sw   s0, 4(sp)
    sw   s1, 0(sp)
    addi sp, sp, -16
    jal  ra, banks
    jal  ra, confirmed
    sw   a1, 0(sp)
    li   t0, CONFIRM_REC
    add  s2, s0, t0
    mv   a1, s2
    li   a0, 0x20
    li   a2, 1
    li   a3, 0
    li   a4, 0
    jal  ra, flash_cmd
    mv   a0, s2
    mv   a1, sp
    li   a2, 4
    jal  ra, flash_program
    jal  ra, confirmed
    addi sp, sp, 16
    lw   s1, 0(sp)
    lw   s0, 4(sp)
    lw   s2, 8(sp)
    lw   ra, 12(sp)
    addi sp, sp, 16
    ret

# ---- compare(a0 = sector) -> a0 = 1 if equal to buffer s3, marker aside ----
compare:
    addi sp, sp, -288
    sw   ra, 284(sp)
    sw   s0, 280(sp)
    mv   s0, a0
    li   s4, 0
1:  add  a0, s0, s4
    mv   a1, sp
    li   a2, 256
    jal  ra, flash_read
    li   t3, 0
2:  add  t0, sp, t3
    lbu  t0, 0(t0)
    add  t1, s4, t3
    add  t2, s3, t1
    lbu  t2, 0(t2)
    beq  t0, t2, 3f
    li   t0, MARKER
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
request_confirm:
    li   t1, 0x4D4953       # 'S' 'I' 'M'
    jal  ra, check_keyword
    bnez a0, 1f
    jal  ra, confirm
    seqz a0, a0
    j    1f
request_rollback:
    li   t1, 0x4C4F56       # 'V' 'O' 'L'
    jal  ra, check_keyword
    bnez a0, 1f
    jal  ra, rollback
    jal  ra, rolled_back
1:  sb   a0, 2(s1)
    li   t0, 0x2001b9f0
    jr   t0
check_keyword:                    # a0 = 0 if bytes 2-4 equal t1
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
rolled_back:                     # a0 = 0 if this image ended up deactivated
    addi sp, sp, -32
    sw   ra, 28(sp)
    sw   s0, 24(sp)
    sw   s1, 20(sp)
    jal  ra, banks
    addi a0, s0, MARKER
    mv   a1, sp
    li   a2, 1
    jal  ra, flash_read
    lbu  a0, 0(sp)
    snez a0, a0
    lw   s1, 20(sp)
    lw   s0, 24(sp)
    lw   ra, 28(sp)
    addi sp, sp, 32
    ret

# ---- write_sector(a0 = address), data in s3; the marker is left blank (0xFF) ----
write_sector:
    addi sp, sp, -16
    sw   ra, 12(sp)
    sw   s0, 8(sp)
    mv   s0, a0
    mv   a1, a0
    li   a0, 0x20           # erase 4 KB sector
    li   a2, 1
    li   a3, 0
    li   a4, 0
    jal  ra, flash_cmd
    li   t0, 0xFF
    sb   t0, MARKER(s3)
    li   s4, 0x1000
1:
    addi s4, s4, -256
    add  a0, s0, s4
    add  a1, s3, s4
    li   a2, 256
    jal  ra, flash_program
    bnez s4, 1b
    li   t0, ACTIVE
    sb   t0, MARKER(s3)
    lw   s0, 8(sp)
    lw   ra, 12(sp)
    addi sp, sp, 16
    ret

# ---- activate(a0 = sector base) writes the marker -> a0 = 1 if it ended up 0x4B ----
activate:
    addi sp, sp, -16
    sw   ra, 12(sp)
    addi a0, a0, MARKER
    sw   a0, 8(sp)
    addi a1, s3, MARKER
    li   a2, 1
    jal  ra, flash_program
    lw   a0, 8(sp)
    addi a1, sp, 4
    li   a2, 1
    jal  ra, flash_read
    lbu  a0, 4(sp)
    addi a0, a0, -ACTIVE
    seqz a0, a0
    lw   ra, 12(sp)
    addi sp, sp, 16
    ret

# ---- verify(a0 = where the 1st sector is, a1 = bank) -> a0 = 1 if the CRC32 is the expected one ----
# The marker counts as 0x4B, as in the firmware. s0 sector, s1 bank, s2 position, s3 end, s4 crc
verify:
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
    jal  ra, flash_read
    lw   s3, 0(sp)
    li   t0, 0x2000
    bltu s3, t0, not_ok
    li   t0, SPARE
    bltu t0, s3, not_ok
    addi s3, s3, -4
    add  a0, s1, s3
    mv   a1, sp
    li   a2, 4
    jal  ra, flash_read
    lw   t0, 0(sp)
    sw   t0, 272(sp)        # the CRC stored in the image itself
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
    jal  ra, flash_read
    bnez s2, 4f
    li   t0, ACTIVE
    sb   t0, MARKER(sp)
4:
    sub  t0, s3, s2         # bytes in this page
    li   t1, 256
    bleu t0, t1, 5f
    mv   t0, t1
5:
    add  s2, s2, t0
    mv   t2, sp
    add  t3, sp, t0
    la   t4, table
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
    lw   t0, 272(sp)
    xor  a0, s4, t0
    seqz a0, a0
    j    7f
not_ok:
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
flash_read:                         # (address, destination, size)
    mv   a5, a2
    mv   a4, a1
    li   a3, 1
    li   a2, 1
    mv   a1, a0
    li   a0, 0x3B
    li   t0, 0x1294
    j    flash_call
flash_program:                   # (address, source, size), without crossing a page
    mv   a4, a2
    mv   a3, a1
    li   a2, 1
    mv   a1, a0
    li   a0, 2
flash_cmd:
    li   t0, 0x1790
flash_call:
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
gate_erase:
    addi sp, sp, -32
    sw   ra, 28(sp)
    jal  ra, is_allowed
    lw   ra, 28(sp)
    addi sp, sp, 32
    beqz t0, 1f
    addi sp, sp, -16        # the two instructions the gate replaced
    sw   s0, 8(sp)
    li   t0, 0x2000ad48
    jr   t0
1:  ret
gate_write:
    addi sp, sp, -32
    sw   ra, 28(sp)
    jal  ra, is_allowed
    lw   ra, 28(sp)
    addi sp, sp, 32
    beqz t0, 1f
    addi sp, sp, -32
    sw   s1, 20(sp)
    li   t0, 0x2000ace4
    jr   t0
1:  ret

# ---- is_allowed: a0 = address -> t0 = 1 if allowed; preserves a0-a2; uses 0-23(sp) of the caller ----
is_allowed:
    sw   ra, 0(sp)
    sw   a0, 4(sp)
    sw   a1, 8(sp)
    sw   a2, 12(sp)
    li   t0, 0x80000
    bgeu a0, t0, 1f
    li   t0, 0x80140104
    lhu  t1, 0(t0)
    li   a0, MARKER
    beqz t1, 2f
    li   a0, 0x40000 + MARKER
2:  addi a1, sp, 16
    li   a2, 1
    jal  ra, flash_read             # through the flash, not the mapped address, which may be cached
    lbu  t0, 16(sp)
    addi t0, t0, -ACTIVE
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
defaults:
    addi a0, gp, -2048      # layers 0, 2 and 3
    addi a1, gp, -196
    jal  ra, layer
    addi a1, gp, 284
    jal  ra, layer
    addi a1, gp, 524
    jal  ra, layer
    addi a0, gp, -1808      # layer 1 (Fn)
    addi a1, gp, 44
    jal  ra, layer
    addi a0, gp, -1152      # per-key lighting
    addi a1, gp, -596
    li   a2, 384
    jal  ra, copy_bytes
    li   t0, 0xFF           # F1-F12 alone = media keys, as the user used them; with Fn = F1-F12
    sb   t0, CONFIG+27(gp)
    jal  ra, old_config
    jal  ra, load_saved
    li   t0, 0x200102b0     # end of the original routine, which restores the registers
    jr   t0
# ---- old_config: 48-byte records at 0x83000, the last one counts; free ones start with FFFFFFFF ----
old_config:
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
    jal  ra, flash_read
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
    jal  ra, flash_read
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
    la   t2, fields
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
layer:
    li   a2, 240
copy_bytes:                      # preserves a0
    mv   t1, a0
1:  lbu  t0, 0(t1)
    sb   t0, 0(a1)
    addi t1, t1, 1
    addi a1, a1, 1
    addi a2, a2, -1
    bnez a2, 1b
    ret

# ---- VIA command 0x03; s1 = packet, ra already saved by the handler ----
read_flash:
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
    bgeu t0, t1, refuse
    add  t0, a0, a2
    li   t1, 0x100000
    bltu t1, t0, refuse
    addi a1, s1, 5
    jal  ra, flash_read
    li   t0, 0x2001b9f0     # common exit: sends the response
    jr   t0
refuse:
    li   t0, 0x2001bdc4     # "command not handled"
    jr   t0

# ==== Saved settings (v8) ====
# Two alternating sectors. Record: 'G' '8' '7' 'S', version 1, 0, size (2), sequence (4), CRC32 (4),
# and the data (the table's chunks, in order). CRC over bytes 4-11 and the data, without final inversion.
# The header is written last: a cut in the middle = sector without a header = ignored.
.equ SAVED_A, 0xC0000
.equ SAVED_B, 0xC1000
.equ DATA_SIZE, 1920
.equ MAGIC, 0x53373847     # 'G' '8' '7' 'S'
.equ FORMAT, 0x07800001    # version 1, 0, size 1920
.equ UPLOAD_STATE, 0x93000  # image.rs: image upload in progress
.equ MACROS, 0x80E94        # gp + 1684, 512 bytes
.equ KEYS, 0x8073C        # gp - 196, 4 layers of 240 bytes
.equ RAM_CONFIG, 0x80520    # gp - 736

# ---- ram_crc(a0 = start, a1 = size, a2 = crc) -> a0 ----
ram_crc:
    la   t4, table
    add  a1, a1, a0
1:  bgeu a0, a1, 2f
    lbu  t2, 0(a0)
    xor  a2, a2, t2
    andi t2, a2, 15
    slli t2, t2, 2
    add  t2, t2, t4
    lw   t2, 0(t2)
    srli a2, a2, 4
    xor  a2, a2, t2
    andi t2, a2, 15
    slli t2, t2, 2
    add  t2, t2, t4
    lw   t2, 0(t2)
    srli a2, a2, 4
    xor  a2, a2, t2
    addi a0, a0, 1
    j    1b
2:  mv   a0, a2
    ret

# ---- flash_crc(a0 = address, a1 = size, a2 = crc) -> a0 ----
flash_crc:
    addi sp, sp, -288
    sw   ra, 284(sp)
    sw   s0, 280(sp)
    sw   s1, 276(sp)
    sw   s2, 272(sp)
    mv   s0, a0
    mv   s1, a1
    mv   s2, a2
1:  beqz s1, 3f
    li   t0, 256
    mv   a2, s1
    bleu s1, t0, 2f
    mv   a2, t0
2:  sw   a2, 268(sp)
    mv   a0, s0
    mv   a1, sp
    jal  ra, flash_read
    lw   t0, 268(sp)
    add  s0, s0, t0
    sub  s1, s1, t0
    mv   a0, sp
    mv   a1, t0
    mv   a2, s2
    jal  ra, ram_crc
    mv   s2, a0
    j    1b
3:  mv   a0, s2
    lw   s2, 272(sp)
    lw   s1, 276(sp)
    lw   s0, 280(sp)
    lw   ra, 284(sp)
    addi sp, sp, 288
    ret

# ---- validate(a0 = sector) -> a0 = 1 if the record is intact, a1 = sequence ----
validate:
    addi sp, sp, -32
    sw   ra, 28(sp)
    sw   s0, 24(sp)
    mv   s0, a0
    mv   a1, sp
    li   a2, 16
    jal  ra, flash_read
    lw   t0, 0(sp)
    li   t1, MAGIC
    bne  t0, t1, 8f
    lw   t0, 4(sp)
    li   t1, FORMAT
    bne  t0, t1, 8f
    addi a0, s0, 4
    li   a1, 8
    li   a2, -1
    jal  ra, flash_crc
    mv   a2, a0
    addi a0, s0, 16
    li   a1, DATA_SIZE
    jal  ra, flash_crc
    lw   t0, 12(sp)
    bne  a0, t0, 8f
    lw   a1, 8(sp)
    li   a0, 1
    j    9f
8:  li   a0, 0
    li   a1, 0
9:  lw   s0, 24(sp)
    lw   ra, 28(sp)
    addi sp, sp, 32
    ret

# ---- find_saved -> a0 = sector of the newest intact record (0 = none), a1 = sequence ----
find_saved:
    addi sp, sp, -16
    sw   ra, 12(sp)
    sw   s0, 8(sp)
    sw   s1, 4(sp)
    li   s0, 0
    li   s1, 0
    li   a0, SAVED_A
    jal  ra, validate
    beqz a0, 1f
    li   s0, SAVED_A
    mv   s1, a1
1:  li   a0, SAVED_B
    jal  ra, validate
    beqz a0, 2f
    beqz s0, 3f
    bgeu s1, a1, 2f
3:  li   s0, SAVED_B
    mv   s1, a1
2:  mv   a0, s0
    mv   a1, s1
    lw   s1, 4(sp)
    lw   s0, 8(sp)
    lw   ra, 12(sp)
    addi sp, sp, 16
    ret

# ---- write_region(a0 = destination, a1 = source in RAM, a2 = size), without crossing a page ----
write_region:
    addi sp, sp, -32
    sw   ra, 28(sp)
    sw   s0, 24(sp)
    sw   s1, 20(sp)
    sw   s2, 16(sp)
    mv   s0, a0
    mv   s1, a1
    mv   s2, a2
1:  beqz s2, 9f
    andi t0, s0, 0xFF
    li   t1, 256
    sub  t1, t1, t0
    mv   a2, s2
    bleu s2, t1, 2f
    mv   a2, t1
2:  sw   a2, 12(sp)
    mv   a0, s0
    mv   a1, s1
    jal  ra, flash_program
    lw   t0, 12(sp)
    add  s0, s0, t0
    add  s1, s1, t0
    sub  s2, s2, t0
    j    1b
9:  lw   s2, 16(sp)
    lw   s1, 20(sp)
    lw   s0, 24(sp)
    lw   ra, 28(sp)
    addi sp, sp, 32
    ret

# ---- same_as_saved(a0 = sector) -> a0 = 1 if the data saved there equals the current RAM data ----
same_as_saved:
    addi sp, sp, -352
    sw   ra, 284(sp)
    sw   s0, 280(sp)
    sw   s1, 276(sp)
    sw   s2, 272(sp)
    sw   s3, 268(sp)
    addi s0, a0, 16         # position in flash
    addi a0, sp, 288        # the config as it is saved: only the adjustable fields
    jal  ra, masked_config
    la   s1, regions
1:  lw   s2, 0(s1)          # position in RAM
    beqz s2, 7f
    li   t0, RAM_CONFIG
    bne  s2, t0, 6f
    addi s2, sp, 288
6:  lw   s3, 4(s1)          # bytes remaining in this chunk
    addi s1, s1, 8
2:  beqz s3, 1b
    li   a2, 256
    bleu a2, s3, 3f
    mv   a2, s3
3:  sw   a2, 264(sp)
    mv   a0, s0
    mv   a1, sp
    jal  ra, flash_read
    lw   t0, 264(sp)
    add  s0, s0, t0
    sub  s3, s3, t0
    mv   t1, sp
    add  t2, sp, t0
4:  lbu  t3, 0(t1)
    lbu  t4, 0(s2)
    bne  t3, t4, 8f
    addi t1, t1, 1
    addi s2, s2, 1
    bltu t1, t2, 4b
    j    2b
7:  li   a0, 1
    j    9f
8:  li   a0, 0
9:  lw   s3, 268(sp)
    lw   s2, 272(sp)
    lw   s1, 276(sp)
    lw   s0, 280(sp)
    lw   ra, 284(sp)
    addi sp, sp, 352
    ret

# ---- masked_config(a0 = 64-byte destination): the RAM config with only the adjustable fields ----
# (the ones load_saved may apply); the others go as 0. This way time, the VIA protocol and unknown
# bytes never enter the record, and "equal to saved" does not depend on them.
masked_config:
    addi t3, gp, CONFIG
    li   t4, 0
    lw   t5, mask
1:  srl  t1, t5, t4
    andi t1, t1, 1
    li   t0, 0
    beqz t1, 2f
    add  t0, t3, t4
    lbu  t0, 0(t0)
2:  add  t1, a0, t4
    sb   t0, 0(t1)
    addi t4, t4, 1
    li   t1, 32
    bne  t4, t1, 3f
    lw   t5, mask+4
3:  li   t1, 64
    bltu t4, t1, 1b
    ret

# ---- save -> a0 = 0 done / 3 failed verification; a1 = sequence; a2 = 1 if already saved ----
# If RAM equals the newest record, nothing is written (saves flash wear). Otherwise it writes to the other
# sector; the newest keeps counting until this one verifies. Order: erase, data, header last.
save:
    addi sp, sp, -112
    sw   ra, 44(sp)
    sw   s0, 40(sp)
    sw   s1, 36(sp)
    sw   s2, 32(sp)
    sw   s3, 28(sp)
    sw   s4, 24(sp)
    addi a0, sp, 48         # sp+48..111: the config as it is saved
    jal  ra, masked_config
    jal  ra, find_saved
    mv   s0, a0             # sector of the newest, 0 = none
    mv   s1, a1             # its sequence
    beqz s0, 1f
    mv   a0, s0
    jal  ra, same_as_saved
    beqz a0, 1f
    li   a0, 0
    mv   a1, s1
    li   a2, 1
    j    9f
1:  jal  ra, unlock       # usa s4
    li   t0, SAVED_A
    beq  s0, t0, 2f
    li   s0, SAVED_A        # the newest is B, or there is none: write to A
    j    3f
2:  li   s0, SAVED_B
3:  addi s1, s1, 1
    mv   a1, s0
    li   a0, 0x20           # erase the sector
    li   a2, 1
    li   a3, 0
    li   a4, 0
    jal  ra, flash_cmd
    li   t0, MAGIC
    sw   t0, 0(sp)
    li   t0, FORMAT
    sw   t0, 4(sp)
    sw   s1, 8(sp)
    addi a0, sp, 4
    li   a1, 8
    li   a2, -1
    jal  ra, ram_crc
    mv   s2, a0
    addi t0, s0, 16
    sw   t0, 20(sp)
    la   s3, regions
4:  lw   s4, 0(s3)          # source in RAM (the config comes from the masked copy)
    beqz s4, 5f
    li   t0, RAM_CONFIG
    bne  s4, t0, 6f
    addi s4, sp, 48
6:  mv   a1, s4
    lw   a2, 4(s3)
    lw   a0, 20(sp)
    add  t0, a0, a2
    sw   t0, 20(sp)
    jal  ra, write_region
    mv   a0, s4
    lw   a1, 4(s3)
    mv   a2, s2
    jal  ra, ram_crc
    mv   s2, a0
    addi s3, s3, 8
    j    4b
5:  sw   s2, 12(sp)
    mv   a0, s0             # header last
    mv   a1, sp
    li   a2, 16
    jal  ra, flash_program
    jal  ra, find_saved
    bne  a0, s0, 8f
    bne  a1, s1, 8f
    li   a0, 0
    mv   a1, s1
    li   a2, 0
    j    9f
8:  li   a0, 3
    li   a1, 0
    li   a2, 0
9:  lw   s4, 24(sp)
    lw   s3, 28(sp)
    lw   s2, 32(sp)
    lw   s1, 36(sp)
    lw   s0, 40(sp)
    lw   ra, 44(sp)
    addi sp, sp, 112
    ret

# ---- at power-on (at the end of defaults): applies the saved record, if any ----
# Config: only known fields with a valid value (apply_config); the rest of the saved config (time,
# VIA protocol at byte 49, unknown bytes) never goes back to RAM. The other chunks go in whole:
# the CRC guarantees they are what was saved. With no intact record, everything stays as in earlier versions.
load_saved:
    addi sp, sp, -96
    sw   ra, 92(sp)
    sw   s0, 88(sp)
    sw   s1, 84(sp)
    jal  ra, find_saved
    beqz a0, 5f
    addi s0, a0, 16
    mv   a0, s0
    mv   a1, sp
    li   a2, 64
    jal  ra, flash_read
    mv   a0, sp
    jal  ra, apply_config
    addi s0, s0, 64
    la   s1, regions+8
1:  lw   a1, 0(s1)
    beqz a1, 9f
    lw   a2, 4(s1)
    mv   a0, s0
    add  s0, s0, a2
    jal  ra, flash_read
    addi s1, s1, 8
    j    1b
5:  li   a0, 0x8A000        # nothing saved: the macros that are in flash (the 1st record, as before)
    li   a1, MACROS
    li   a2, 512
    jal  ra, flash_read
9:  lw   s1, 84(sp)
    lw   s0, 88(sp)
    lw   ra, 92(sp)
    addi sp, sp, 96
    ret

# ---- apply_config(a0 = the 64 saved bytes): field by field, only what is valid ----
apply_config:
    addi t3, gp, CONFIG
    la   t2, limits
1:  lbu  t0, 0(t2)          # position; 0 = end
    beqz t0, 3f
    lbu  t1, 1(t2)          # highest accepted value
    addi t2, t2, 2
    add  t4, a0, t0
    lbu  t4, 0(t4)
    bltu t1, t4, 1b
    add  t5, t3, t0
    sb   t4, 0(t5)
    j    1b
3:  lbu  t4, 1(a0)          # effect: 0-18 or 0x55 (per-key color)
    li   t1, 19
    bltu t4, t1, 4f
    li   t1, 0x55
    bne  t4, t1, 5f
4:  sb   t4, 1(t3)
5:  lbu  t4, 27(a0)         # F row: 0 or FF
    beqz t4, 6f
    li   t1, 0xFF
    bne  t4, t1, 7f
6:  sb   t4, 27(t3)
7:  lbu  t4, 33(a0)         # screen: mode, counts and delay, only together
    li   t1, 3
    bgeu t4, t1, 9f
    lbu  t0, 34(a0)
    lbu  t1, 46(a0)
    beqz t0, 9f
    beqz t1, 9f
    add  t5, t0, t1
    li   t6, 90
    bltu t6, t5, 9f
    lbu  t5, 43(a0)
    lbu  t6, 44(a0)
    slli t6, t6, 8
    or   t5, t5, t6
    li   t6, 60
    bltu t5, t6, 9f
    sb   t4, 33(t3)
    sb   t0, 34(t3)
    sb   t1, 46(t3)
    lbu  t5, 43(a0)
    sb   t5, 43(t3)
    lbu  t5, 44(a0)
    sb   t5, 44(t3)
9:  ret

# ---- VIA 04 23 to 04 26 (screen.rs forwards here); s1 = packet, s2-s4 and ra already saved ----
settings_via:
    lbu  t0, 1(s1)
    li   t1, 0x23
    beq  t0, t1, request_save
    li   t1, 0x24
    beq  t0, t1, request_state
    li   t1, 0x25
    beq  t0, t1, request_erase
    li   t1, 0x26
    beq  t0, t1, request_time
    li   t1, 0x27
    beq  t0, t1, request_firmware
    li   t1, 0x28
    beq  t0, t1, request_battery
    li   t0, 0x2001bdc4     # "command not handled"
    jr   t0
set_refuse:
    li   a0, 1
set_respond:
    sb   a0, 4(s1)
    li   t0, 0x2001b9f0
    jr   t0

# 04 28 -> 5 battery in % (0-100), 6 charge: 0 discharging, 1 charging, 2 full. Read-only.
request_battery:
    lbu  t0, 1068(gp)
    sb   t0, 5(s1)
    lbu  t0, 1502(gp)
    sb   t0, 6(s1)
    li   a0, 0
    j    set_respond

request_save:                 # 04 23 'S' 'A' 'V'
    li   t1, 0x564153
    jal  ra, check_keyword
    bnez a0, set_refuse
    li   t0, UPLOAD_STATE
    lw   t0, 0(t0)
    bnez t0, set_refuse
    jal  ra, save
    sb   a2, 9(s1)
    sb   a1, 5(s1)
    srli a1, a1, 8
    sb   a1, 6(s1)
    srli a1, a1, 8
    sb   a1, 7(s1)
    srli a1, a1, 8
    sb   a1, 8(s1)
    j    set_respond

request_state:                # 04 24 -> 5 = 0 none / 1 sector A / 2 sector B, 6-9 sequence, 10 format,
    jal  ra, find_saved     #   11-12 data size, 13 = 1 if RAM equals the saved data
    mv   s2, a0
    li   t0, 0
    beqz a0, 1f
    li   t0, 1
    li   t1, SAVED_A
    beq  a0, t1, 1f
    li   t0, 2
1:  sb   t0, 5(s1)
    sb   a1, 6(s1)
    srli a1, a1, 8
    sb   a1, 7(s1)
    srli a1, a1, 8
    sb   a1, 8(s1)
    srli a1, a1, 8
    sb   a1, 9(s1)
    li   t0, 1
    sb   t0, 10(s1)
    li   t0, DATA_SIZE & 0xFF
    sb   t0, 11(s1)
    li   t0, DATA_SIZE >> 8
    sb   t0, 12(s1)
    li   a0, 0
    beqz s2, 2f
    mv   a0, s2
    jal  ra, same_as_saved
2:  sb   a0, 13(s1)
    li   a0, 0
    j    set_respond

request_erase:                 # 04 25 'A' 'P' 'G': erases both sectors; on power-up, the defaults
    li   t1, 0x475041
    jal  ra, check_keyword
    bnez a0, set_refuse
    li   t0, UPLOAD_STATE
    lw   t0, 0(t0)
    bnez t0, set_refuse
    jal  ra, unlock       # uses s4 (the handler restores it)
    jal  ra, find_saved     # oldest first: a cut in the middle leaves the newest, never the old one
    li   s2, SAVED_A
    li   s3, SAVED_B
    bne  a0, s2, 1f
    li   s2, SAVED_B
    li   s3, SAVED_A
1:  mv   a1, s2
    li   a0, 0x20
    li   a2, 1
    li   a3, 0
    li   a4, 0
    jal  ra, flash_cmd
    mv   a1, s3
    li   a0, 0x20
    li   a2, 1
    li   a3, 0
    li   a4, 0
    jal  ra, flash_cmd
    li   a0, 0
    j    set_respond

# 04 27 -> 5 state: bit 0 this image active, bit 1 confirmed, bit 2 other bank has intact firmware,
#   bit 3 other bank active; 6 bank of this image (0 or 4 = 0x40000); 7-10 CRC32 of this one; 11-14 CRC32
#   of the other (0 if not intact). Read-only. Updating only takes effect with bit 0; and is only safe with
#   bit 1 or without bit 2.
request_firmware:
    addi sp, sp, -16
    mv   s3, s1             # packet (banks changes s0 and s1)
    li   s4, 0
    jal  ra, banks
    srli t0, s0, 16
    sb   t0, 6(s3)
    addi a0, s0, MARKER
    mv   a1, sp
    li   a2, 1
    jal  ra, flash_read
    lbu  t0, 0(sp)
    li   t1, ACTIVE
    bne  t0, t1, 1f
    ori  s4, s4, 1
1:  jal  ra, confirmed
    beqz a0, 2f
    ori  s4, s4, 2
2:  addi a0, s3, 7
    jal  ra, put32
    addi a0, s1, MARKER
    mv   a1, sp
    li   a2, 1
    jal  ra, flash_read
    lbu  t0, 0(sp)
    li   t1, ACTIVE
    bne  t0, t1, 3f
    ori  s4, s4, 8
3:  sw   zero, 4(sp)
    mv   a0, s1
    mv   a1, s1
    jal  ra, verify
    beqz a0, 4f
    ori  s4, s4, 4
    addi a0, s1, 0x18
    mv   a1, sp
    li   a2, 4
    jal  ra, flash_read
    lw   a0, 0(sp)
    add  a0, a0, s1
    addi a0, a0, -4
    addi a1, sp, 4
    li   a2, 4
    jal  ra, flash_read
4:  lw   a1, 4(sp)
    addi a0, s3, 11
    jal  ra, put32
    sb   s4, 5(s3)
    mv   s1, s3
    addi sp, sp, 16
    li   a0, 0
    j    set_respond
put32:                      # a1 -> 4 bytes at a0, low byte first
    sb   a1, 0(a0)
    srli a1, a1, 8
    sb   a1, 1(a0)
    srli a1, a1, 8
    sb   a1, 2(a0)
    srli a1, a1, 8
    sb   a1, 3(a0)
    ret

request_time:                  # 04 26 sec min hour weekday day month year (BCD, as in config 35-41)
    la   t2, time_min
    la   t3, time_max
    li   t4, 0
1:  add  t0, s1, t4
    lbu  t0, 2(t0)
    andi t1, t0, 15
    li   t5, 9
    bltu t5, t1, set_refuse
    add  t1, t2, t4
    lbu  t1, 0(t1)
    bltu t0, t1, set_refuse
    add  t1, t3, t4
    lbu  t1, 0(t1)
    bltu t1, t0, set_refuse
    addi t4, t4, 1
    li   t5, 7
    bltu t4, t5, 1b
    li   t4, 0
    li   t3, 0x80543        # config + 35
2:  add  t0, s1, t4
    lbu  t0, 2(t0)
    add  t1, t3, t4
    sb   t0, 0(t1)
    addi t4, t4, 1
    li   t5, 7
    bltu t4, t5, 2b
    li   t0, 0x20011cb8     # writes the config's time into the chip's clock, as the firmware does
    jalr ra, 0(t0)
    li   a0, 0
    j    set_respond

# ---- VIA 0x0E, 0x0F, 0x10 (macros) and 0x12 (keys) through RAM, which is what counts and what gets saved ----
# Request: 1-2 position (high byte first), 3 size (up to 28), data from byte 4.
via_end:
    li   t0, 0x2001b9f0
    jr   t0
position:                    # a4 = limit -> a0 position, a1 size; out of limit, just responds
    lbu  a0, 1(s1)
    lbu  t0, 2(s1)
    slli a0, a0, 8
    or   a0, a0, t0
    lbu  a1, 3(s1)
    li   t0, 28
    bltu t0, a1, via_end
    add  t0, a0, a1
    bltu a4, t0, via_end
    ret
macro_read:
    li   a3, MACROS
    li   a4, 512
    j    read_region
keys_read:
    li   a3, KEYS
    li   a4, 960
read_region:
    jal  ra, position
    add  a3, a3, a0
    addi a2, s1, 4
1:  beqz a1, via_end
    lbu  t0, 0(a3)
    sb   t0, 0(a2)
    addi a3, a3, 1
    addi a2, a2, 1
    addi a1, a1, -1
    j    1b
macro_write:
    li   a3, MACROS
    li   a4, 512
    jal  ra, position
    add  a3, a3, a0
    addi a2, s1, 4
1:  beqz a1, via_end
    lbu  t0, 0(a2)
    sb   t0, 0(a3)
    addi a3, a3, 1
    addi a2, a2, 1
    addi a1, a1, -1
    j    1b
macro_zero:
    li   a3, MACROS
    li   a1, 512
1:  sb   zero, 0(a3)
    addi a3, a3, 1
    addi a1, a1, -1
    bnez a1, 1b
    j    via_end

time_min:
    .byte 0, 0, 0, 0, 1, 1, 0
time_max:
    .byte 0x59, 0x59, 0x23, 6, 0x31, 0x12, 0x99
signature:                 # marker in the file: image with generic rollback (for whoever flashes to check)
    .ascii "GMK87-AB1"
.balign 4
regions:                    # what gets saved: RAM address and size
    .word RAM_CONFIG, 64    # config (gp - 736), only the adjustable fields (masked_config)
    .word 0x805AC, 384      # per-key color (gp - 596)
    .word KEYS, 960       # 4 layers
    .word MACROS, 512       # macros
    .word 0, 0

fields:                     # lighting (1-8), F row (27), big LED (28, 29, 31, 32), screen; 0 = end
    .byte 1, 2, 3, 4, 5, 6, 7, 8, 27, 28, 29, 31, 32, 33, 34, 43, 44, 46, 0
.balign 4
mask:                    # adjustable config fields: 1-9, 27-29, 31-34, 43, 44, 46, 47
    .word 0xB80003FE, 0x0000D807
limits:                    # apply_config: position and highest accepted value; 0 = end
    .byte 2, 9, 3, 9, 4, 255, 5, 255, 6, 255, 7, 255, 8, 255, 9, 255
    .byte 28, 6, 29, 9, 31, 255, 32, 255, 47, 255, 0
.balign 4
table:
    .word 0x00000000, 0x1db71064, 0x3b6e20c8, 0x26d930ac
    .word 0x76dc4190, 0x6b6b51f4, 0x4db26158, 0x5005713c
    .word 0xedb88320, 0xf00f9344, 0xd6d6a3e8, 0xcb61b38c
    .word 0x9b64c2b0, 0x86d3d2d4, 0xa00ae278, 0xbdbdf21c
.balign 16

.globl rollback_hook
.globl read_flash
.globl gate_erase
.globl gate_write
.globl defaults
.globl settings_via
.globl macro_read
.globl macro_write
.globl macro_zero
.globl keys_read
.globl request_confirm
.globl request_rollback
"#
);
