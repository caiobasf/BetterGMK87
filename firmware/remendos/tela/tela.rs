//! Comando VIA 0x04 (livre no V0111): identifica o firmware do projeto e troca de tela, por cabo ou
//! 2.4G. Só muda a RAM: nada é gravado, e ao religar vale a última config salva.
//!
//! Identificar: pedido `04 00`. Resposta `04 00 'K' 'S' versão recursos conexão modo q0 q1 atraso(2)`.
//!   recursos: bit 0 = troca de tela, bit 1 = leitura da flash (0x03), bit 2 = confirmar/voltar,
//!   bit 3 = envio de imagens, bit 4 = leitura da memória de imagens,
//!   bit 5 = luzes, bit 6 = vídeo pelo cabo, bit 7 = LED lateral e gravação dos desenhos do
//!   sistema (v7). conexão: 2 cabo, 1 2.4G.
//!   Byte 12 (v8), recursos 2: bit 0 = volta genérica (atualizar sem o V0105), bit 1 = salvar
//!   ajustes (04 23-04 25), bit 2 = acertar a hora (04 26), bit 3 = macros e teclas lidas da RAM,
//!   bit 4 = estado do firmware e dos bancos (04 27), bit 5 (v9) = bateria (04 28). Pedidos 04 23 em
//!   diante: volta.rs.
//! Trocar: pedido `04 01 modo q0 q1 atraso(2)`, campos como na config da tela (PROTOCOLO.md §6 e
//!   §7.1), atraso em ms com o byte baixo primeiro. Resposta: o byte 2 vira 0 = feito, 1 = recusado.
//!   Aceita modo 0–2, contagens de 1 ou mais somando até 90 e atraso de 60 ms ou mais.
//!
//! Firmware sem este remendo responde `01 xx 09` ("comando não tratado").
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
.equ CONFIG, -736           # config da tela, relativa ao gp
.equ MODO, 0x21
.equ QUADROS0, 0x22
.equ ATRASO, 0x2B
.equ QUADROS1, 0x2E

# s1 = pacote; s2-s4 e ra já salvos pelo tratador VIA
tela_via:
    addi s2, gp, CONFIG
    lbu  t0, 1(s1)
    beqz t0, identifica
    li   t1, 1
    beq  t0, t1, troca
    li   t1, 2              # confirmar e voltar ficam em volta.rs
    beq  t0, t1, vai_confirma
    li   t1, 3
    beq  t0, t1, vai_volta
    li   t1, 0x23           # ajustes salvos e hora: volta.rs
    bgeu t0, t1, vai_ajustes
    li   t1, 0x10           # envio de imagens: imagem.rs
    bgeu t0, t1, vai_imagem
    li   t0, 0x2001bdc4     # "comando não tratado"
    jr   t0

vai_confirma:
    .option push
    .option norvc
    lui  t0, 0              # monta.py põe aqui o endereço de pede_confirma
    addi t0, t0, 0
    .option pop
    jr   t0
vai_volta:
    .option push
    .option norvc
    lui  t0, 0              # e aqui o de pede_volta
    addi t0, t0, 0
    .option pop
    jr   t0
vai_ajustes:
    .option push
    .option norvc
    lui  t0, 0              # e aqui o de ajustes_via
    addi t0, t0, 0
    .option pop
    jr   t0
vai_imagem:
    .option push
    .option norvc
    lui  t0, 0              # e aqui o de imagem_via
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
    li   t0, 0x2001d1fc     # redesenha, como nas teclas Fn e no comando 0x06
    jalr ra, 0(t0)
    sb   zero, 2(s1)
    j    responde
recusa:
    li   t0, 1
    sb   t0, 2(s1)
responde:
    li   t0, 0x2001b9f0     # fim comum: envia a resposta, em qualquer conexão
    jr   t0
.balign 16

.globl tela_via
.globl vai_confirma
.globl vai_volta
.globl vai_imagem
.globl vai_ajustes
"#
);
