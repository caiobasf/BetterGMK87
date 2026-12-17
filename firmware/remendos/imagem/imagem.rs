//! Envio e leitura de imagens pelo VIA (`04 10` a `04 1B`), no cabo ou no 2.4G. Formato em
//! `firmware/README.md`; o compressor é `crates/gmk87-proto/src/frame_codec.rs`.
//!
//! O computador conduz: o teclado monta o quadro na RAM, confere, e o grava em pedaços curtos. Só
//! grava nos 90 quadros do usuário (páginas 0x26–0x7F), um de cada vez. Enquanto isso a animação fica
//! parada; ela volta no fim, ou sozinha depois de 10 s sem pedidos.
//!
//! Resposta: bytes 0–3 iguais aos do pedido; byte 4 = 0 feito, 1 recusado, 2 memória ocupada.
//! Todo pedido pode ser repetido.
//!
//! `04 1A` e `04 1B` só leem: trazem um trecho de qualquer lugar da memória de imagens (inclusive os
//! desenhos do sistema) para a RAM e o entregam em pedaços de 27 bytes.
//!
//! `04 1C` a `04 1E` são as luzes: cor por tecla, ajuste e leitura. Só mudam a RAM.
//!
//! Versão 7:
//! - `04 1F`/`04 20`: LED lateral (3 LEDs RGB embaixo do Page Down, números 85–87), ajuste e leitura.
//!   Só mudam a RAM (bytes 28, 29, 31 e 32 da config).
//! - `04 21`/`04 22`: apagam e gravam os desenhos do sistema (relógio, ícones; páginas 0–3), um
//!   pedaço de 4 KB de cada vez, a partir da RAM. Exigem `'S' 'Y' 'S'` nos bytes 5–7.
//! - `04 12` aceita, nos bytes 2–3, quantos bytes do começo da RAM somar (0 = os 64 800).
//! - `guarda_desenho`: o relógio só desenha um item se o cabeçalho couber na tela. Com uma gravação
//!   interrompida, um cabeçalho estragado deixaria a tela presa.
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
# RAM entre o fim das variáveis do firmware (0x926e8) e a pilha, que desce de 0xa0000
.equ ESTADO, 0x93000        # +0 pausada, +4 hora do último pedido (volta.rs zera ao ligar)
.equ PALETA, 0x93100        # 256 cores
.equ QUADRO_RAM, 0x8251c    # gp + 7452: o quadro que a animação usa
.equ COMANDO, 0x8189c       # gp + 4252: buffer de comandos da memória de imagens
.equ PIXELS, 32400
.equ BYTES, 64800
.equ RELOGIO, 0x80140200    # 16 MHz
.equ DMA, 1452              # gp: 0 livre, 0xFE/0xFD em uso, 0xFF leitura terminou

# ---- no começo da rotina que anima a tela (0x2000772c, roda em RAM) ----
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
    sw   zero, 0(t0)        # o envio sumiu: a tela volta
    addi sp, sp, -16
    sw   ra, 12(sp)
    li   t0, 0x2001d1fc
    jalr ra, 0(t0)
    lw   ra, 12(sp)
    addi sp, sp, 16
1:  lbu  a5, 1381(gp)       # as instruções que o gancho substituiu
    bnez a5, 2f
    addi sp, sp, -32
    li   t0, 0x7684
    jr   t0
2:  ret

# ---- pedidos 04 10 a 04 1B: s1 = pacote; s2-s4 e ra já salvos pelo tratador ----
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
    beqz t0, recusa         # só durante um envio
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

# ---- paleta: 2 = primeira cor, 3 = quantas (1-14), 4.. = cores ----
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

# ---- pixels: 2-3 = primeiro pixel, 4-31 = operações; 0x18 usa a paleta ----
# a0 = leitura, a1 = fim do pacote, a2 = pixel, a3 = total, a4 = destino, a5 = bytes por pixel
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
2:  sub  t2, a3, a2         # t1 pixels têm de caber no quadro
    bltu t2, t1, recusa
    add  a2, a2, t1
    beqz t0, literais
    li   t2, 1
    beq  t0, t2, mantem
    li   t2, 2
    beq  t0, t2, repete
    # copiar de trás
    addi t2, a0, 2
    bltu a1, t2, recusa
    lbu  t2, 0(a0)
    lbu  t3, 1(a0)
    slli t3, t3, 8
    or   t2, t2, t3
    addi a0, a0, 2
    beqz t2, recusa
    sub  t3, a2, t1         # não pode ir antes do começo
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
cor:                        # t3 = próximo pixel; volta por t6; usa t4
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

# ---- soma: CRC32 (sem inversão no fim) do quadro na RAM, nos bytes 5-8 ----
# 2-3 = quantos bytes do começo somar (0 = todos)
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

# ---- página do quadro do byte 2 -> s4 (só 0-89); não volta se for inválido ----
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

# ---- página do sistema (0-3) do byte 2 -> s4, com 'S' 'Y' 'S' nos bytes 5-7 ----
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

apaga_sis:                  # 04 21 página 0 0 'S' 'Y' 'S'
    jal  ra, pagina_sis
    j    apaga_s4

grava_sis:                  # 04 22 página pedaço(0-15) origem(0-14) 'S' 'Y' 'S': 4 KB da RAM
    jal  ra, pagina_sis
    lbu  t0, 3(s1)
    li   t1, 16
    bgeu t0, t1, recusa
    lbu  t2, 4(s1)
    li   t1, 15             # 15 x 4 KB cabem nos 64 800 bytes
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

apaga:                      # só começa; quem chama pergunta com 04 14
    jal  ra, pagina
apaga_s4:
    li   t0, 0x20014a64     # permite gravar
    jalr ra, 0(t0)
    li   a0, 2
    li   a1, 0x140
    li   t0, 0x200149d8     # seleciona a memória
    jalr ra, 0(t0)
    li   t1, COMANDO        # 0xD8 = apagar 64 KB, e o endereço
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

grava:                      # 3 = pedaço de 4 KB (0-15)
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

rele:                       # traz o quadro gravado para a RAM; pronto quando 04 14 disser
    jal  ra, pagina
    slli a0, s4, 16
    li   a1, BYTES
    li   t0, 0x200160ac
    jalr ra, 0(t0)
    j    feito

# ---- le_externa: 2-3 = posição em unidades de 4 KB; traz 64800 bytes; pronto quando 04 14 disser ----
le_externa:
    lbu  s4, 2(s1)
    lbu  t0, 3(s1)
    slli t0, t0, 8
    or   s4, s4, t0
    li   t0, 0x7F1          # o trecho tem de caber nos 8 MB
    bgeu s4, t0, recusa
    jal  ra, livre
    beqz a0, espere
    slli a0, s4, 12
    li   a1, BYTES
    li   t0, 0x200160ac
    jalr ra, 0(t0)
    j    feito

# ---- entrega: 2-3 = pedaço (0-2399) de 27 bytes do quadro na RAM, nos bytes 5-31 ----
entrega:
    lbu  t0, 2(s1)
    lbu  t1, 3(s1)
    slli t1, t1, 8
    or   t0, t0, t1
    li   t1, BYTES / 27
    bgeu t0, t1, recusa
    lbu  t1, DMA(gp)        # leitura ainda em andamento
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

# ---- luz_tecla: 2 = primeiro LED, 3 = quantos (1-9), 5.. = RGB de cada um ----
.equ COR_TECLA, -596        # gp: 3 bytes por LED, usada pelo efeito 0x55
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

# ---- luz_ajusta: 5 efeito, 6 brilho, 7 intervalo, 8 arco-íris, 9 cor (tabela), 10 branco ----
luz_ajusta:
    lbu  t0, 5(s1)
    li   t1, 0x55           # cor por tecla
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
    li   t1, 0x200211a4     # as 256 cores do firmware, como no VIA 07
    add  t0, t0, t1
    lbu  t1, 0(t0)
    sb   t1, 6(t4)
    lbu  t1, 1(t0)
    sb   t1, 7(t4)
    lbu  t1, 2(t0)
    sb   t1, 8(t4)
    lbu  t0, 10(s1)
    sb   t0, 0x2f(t4)
    li   t0, 0x2000cf70     # recomeça o efeito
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

# ---- LED lateral: 5 modo (0-6), 6 brilho (0-9), 7 arco-íris (0/1), 8 cor (índice da tabela) ----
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
    neg  t2, t2             # 1 -> 0xFF, como o Fn+Page Down grava
    sb   t2, 31(t4)
    lbu  t0, 8(s1)
    sb   t0, 32(t4)
    li   t0, 0x2000cf2c     # recomeça a animação do LED lateral (o mesmo que o Fn faz)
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

# ---- no desenho de cada item do relógio (0x20007670, roda em RAM) ----
# Substitui "addi a4, gp, 7460" + "jal 0x20007514". a0-a3 = x0, y0, x1, y1 já com o deslocamento.
# Só desenha se 0 <= x0 < x1 <= 240 e 0 <= y0 < y1 <= 135; senão não desenha nada.
guarda_desenho:
    li   a4, QUADRO_RAM + 8  # gp + 7460: os pixels, depois do cabeçalho
    bgeu a0, a2, 1f
    bgeu a1, a3, 1f
    li   t0, 240
    bltu t0, a2, 1f
    li   t0, 135
    bltu t0, a3, 1f
    li   t0, 0x7464         # 0x20007514 (leva o retângulo ao LCD), em RAM
    jr   t0
1:  ret

# ---- livre -> a0 = 1 se não há transferência em andamento e a memória está pronta ----
livre:
    addi sp, sp, -16
    sw   ra, 12(sp)
    lbu  t0, DMA(gp)
    beqz t0, 1f
    li   t1, 0xFF
    li   a0, 0
    bne  t0, t1, 2f
    addi a0, gp, 836        # fim de leitura: o que a animação faria (0x200077c0)
    li   t0, 0x2000fd5c
    jalr ra, 0(t0)
    sb   zero, DMA(gp)
1:  li   t0, 0x20014a88     # estado da memória: bit 0 = ocupada
    jalr ra, 0(t0)
    andi a0, a0, 1
    xori a0, a0, 1
2:  lw   ra, 12(sp)
    addi sp, sp, 16
    ret

# ---- grava_ext(a0 = endereço, a1 = tamanho, a2 = origem) ----
# A rotina do firmware (0x200161b4) só grava do buffer dela. Este é o começo dela, com outra origem.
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
