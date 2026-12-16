//! Vídeo pelo cabo: comando `0x10` da interface `FF1C`, livre no V0111. O computador manda blocos de
//! 4×4 pixels para o quadro na RAM e pede para mostrá-lo no LCD. Nada é gravado: nem na memória de
//! imagens, nem na flash. Só existe no cabo (o laço do 2.4G não lê a `FF1C`).
//!
//! Pacote de 64 bytes: 04, soma(2), 10, tamanho, operação, x, y, 56 bytes de dados.
//!   0 começa: pausa a animação e limpa o quadro (com resposta)
//!   1 paleta: x = primeira cor, tamanho = 2 bytes por cor, alto primeiro (sem resposta)
//!   2 blocos: x | y << 8 = primeiro bloco; dados = até 11 de [pular, cor0, cor1, máscara(2)];
//!     bit n da máscara = pixel n usa cor1 (sem resposta)
//!   3 mostra (com resposta)
//!   4 termina: a animação volta (com resposta)
//! Resposta: 8 bytes, o último = 0 feito, 1 recusado, 2 tela ocupada (pedir de novo).
//!
//! São 60 × 33 blocos, a partir da linha 1. Sem pacotes por 10 s, a animação volta sozinha.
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
.equ ESTADO, 0x93000        # o mesmo de imagem.rs
.equ PALETA, 0x93100
.equ QUADRO_RAM, 0x8251c
.equ BYTES, 64800
.equ RELOGIO, 0x80140200
.equ DMA, 1452              # gp
.equ PACOTE, 0x81b94       # 64 bytes recebidos
.equ BLOCOS, 60 * 33
.equ LINHA, 480             # bytes

# Entra pelo desvio do laço principal (0x20008c6c), que roda em RAM, 0xb0 abaixo. Só usa a*, t* e ra.
video:
    li   a6, PACOTE
    li   t0, ESTADO
    li   t1, RELOGIO
    lw   t1, 0(t1)
    sw   t1, 4(t0)
    lbu  t1, 5(a6)
    beqz t1, v_comeca
    lw   t2, 0(t0)
    beqz t2, v_fora         # só depois de começar
    li   t2, 1
    beq  t1, t2, v_paleta
    li   t2, 2
    beq  t1, t2, v_blocos
    li   t2, 3
    beq  t1, t2, v_mostra
    li   t2, 4
    beq  t1, t2, v_termina
v_fora:
    li   t2, 1              # paleta e blocos nunca respondem
    beq  t1, t2, v_fim
    li   t2, 2
    beq  t1, t2, v_fim
    li   a0, 1
v_responde:
    sb   a0, 7(a6)
    li   t0, 0x8bcc         # 0x20008c7c: manda os 8 primeiros bytes
    jr   t0
v_fim:
    li   t0, 0x8bf4         # 0x20008ca4: segue o laço sem responder
    jr   t0

v_comeca:
    li   t1, 1
    sw   t1, 0(t0)
    lbu  t1, DMA(gp)        # não limpa com uma transferência em andamento
    beqz t1, 1f
    li   t2, 0xFF
    bne  t1, t2, v_ocupada
1:  li   t0, QUADRO_RAM
    li   t1, BYTES
    add  t1, t1, t0
2:  sw   zero, 0(t0)
    addi t0, t0, 4
    bltu t0, t1, 2b
    li   a0, 0
    j    v_responde
v_ocupada:
    li   a0, 2
    j    v_responde

v_paleta:
    lbu  t0, 6(a6)
    lbu  t1, 4(a6)
    li   t2, 57
    bgeu t1, t2, v_fim
    srli t1, t1, 1
    beqz t1, v_fim
    add  t2, t0, t1
    li   t3, 256
    bltu t3, t2, v_fim
    slli t0, t0, 1
    li   t2, PALETA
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
    j    v_fim

# a0 = bloco, a1 = leitura, a2 = quantos faltam, a3/a4 = cores, a5 = máscara, a7 = destino
v_blocos:
    lbu  a0, 6(a6)
    lbu  t0, 7(a6)
    slli t0, t0, 8
    or   a0, a0, t0
    lbu  t0, 4(a6)
    li   t1, 5
    divu a2, t0, t1
    li   t1, 12
    bgeu a2, t1, v_fim
    addi a1, a6, 8
1:  beqz a2, v_fim
    lbu  t0, 0(a1)
    add  a0, a0, t0
    li   t1, BLOCOS
    bgeu a0, t1, v_fim
    li   t2, PALETA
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
    divu t1, a0, t0         # linha de blocos
    mul  t2, t1, t0
    sub  t2, a0, t2         # coluna
    li   t0, LINHA * 4
    mul  t1, t1, t0
    slli t2, t2, 3
    li   a7, QUADRO_RAM + LINHA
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
    addi a7, a7, LINHA - 8
    addi t1, t1, -1
    bnez t1, 2b
    addi a0, a0, 1
    addi a1, a1, 5
    addi a2, a2, -1
    j    1b

v_mostra:
    lbu  t0, DMA(gp)
    beqz t0, 1f
    li   t1, 0xFF
    bne  t0, t1, v_ocupada
    addi a0, gp, 836        # fim de leitura, como em imagem.rs
    li   t0, 0x2000fd5c
    jalr ra, 0(t0)
    sb   zero, DMA(gp)
1:  li   a0, 0
    li   a1, 0
    li   a2, 240
    li   a3, 135
    li   a4, QUADRO_RAM
    li   t0, 0x7464         # 0x20007514: retângulo da RAM para o LCD
    jalr ra, 0(t0)
    li   a6, PACOTE
    li   a0, 0
    j    v_responde

v_termina:
    sw   zero, 0(t0)
    li   t0, 0x2001d1fc
    jalr ra, 0(t0)
    li   a6, PACOTE
    li   a0, 0
    j    v_responde
.balign 16

.globl video
"#
);
