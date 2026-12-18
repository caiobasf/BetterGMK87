//! Rotina de volta ao firmware antigo + leitura da flash pelo VIA, para a imagem V0111.
//! Montada por `../monta.py`; só serve para o V0111 de CRC32 0xB8904DD7.
//!
//! `volta`: roda a cada vez que o teclado liga, logo depois do `sys_init`. Reativa o firmware antigo
//! no outro banco e desativa este, que continua rodando até desligar. Ordem (energia pode faltar
//! em qualquer ponto):
//!   1. confere o CRC do antigo inteiro; se o 1º setor dele não servir, usa a cópia reserva;
//!   2. grava a reserva do 1º setor (já com a marca 0x4B) e confere;
//!   3. apaga e regrava o 1º setor do antigo com a marca em branco, confere o CRC e só então grava
//!      a marca, sozinha (nunca há marca válida com conteúdo pela metade);
//!   4. zera a marca deste firmware.
//! Antes, desliga a trava de gravação da flash se ela estiver ligada (o firmware a liga ao iniciar).
//! Se algo não conferir, não mexe na própria marca e o teclado segue ligando com esta imagem.
//!
//! Esta volta automática vale até a imagem ser **confirmada** (VIA `04 02 'S' 'I' 'M'`): aí ela se
//! reativa, desativa o antigo sem apagá-lo e passa a ficar ao religar. `04 03 'V' 'O' 'L'` faz a volta
//! na hora em que for pedida. Nos dois, sempre há um firmware inteiro e ativo.
//!
//! Desde a v8 a volta é genérica: vale qualquer firmware íntegro no outro banco (tamanho em 0x18 entre
//! 0x2000 e 0x30000, CRC32 nos 4 últimos bytes, com a marca contada como 0x4B), de fábrica (V0104,
//! V0105, V0111…) ou do projeto. Se o outro banco não tiver nada íntegro, não há volta possível: esta
//! imagem continua ativa (nunca se desativa sem um firmware inteiro no outro banco) e se dá por
//! confirmada, para não refazer a conferência a cada vez que liga. A v7 e as anteriores (`../v7/`)
//! só aceitavam o V0105 de CRC32 0x7A1BC5FC.
//!
//! A v8 também guarda os ajustes (config, cor por tecla, camadas, macros) em dois setores próprios,
//! `0xC0000` e `0xC1000`, que nenhum firmware conhecido usa (V0105 e V0111: config, teclas e macros em
//! 0x82000–0x8BFFF; pareamentos e dados do rádio em 0xFA000–0xFFFFF). Ver `salva` e `carrega_salvo`.
//! Pedidos VIA `04 23`–`04 26` (`ajustes_via`) e macros/teclas lidas da RAM (`macro_le` etc.).
//!
//! v9: `04 28` lê a bateria, as mesmas duas variáveis que a rotina do ícone de bateria do V0111 usa
//! (0x2001CA60): o nível em % em `gp+1068` e a carga em `gp+1502` (0 descarregando, 1 carregando,
//! 2 cheia).
//!
//! `le_flash`: comando VIA 0x03 (livre no V0111). Pedido: 03, endereço (3 bytes, alto primeiro),
//! tamanho 1–27. Resposta: os mesmos 5 bytes e os dados. Só lê.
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
.equ MARCA, 0x20            # posição da marca de ativo
.equ ATIVO, 0x4B
.equ RESERVA, 0x30000       # dentro do nosso banco, depois da imagem
.equ CONFIRMA, 0x31000      # CRC desta imagem gravado aqui = confirmada
.equ CONFIG, -736           # config em uso, relativa ao gp
.equ QUADRO, 0x1000         # 1º setor na pilha

# ---- gancho: substitui "lb s5, 1402(gp)" + "jal relogio" no main ----
volta_gancho:
    addi sp, sp, -16
    sw   ra, 12(sp)
    lb   s5, 1402(gp)
    li   t0, 0x93000        # ESTADO de imagem.rs: nenhum envio em andamento
    sw   zero, 0(t0)
    jal  ra, confirmada
    bnez a0, 1f
    jal  ra, volta
1:
    li   t0, 0x51b4         # relogio (0x20005264, roda em RAM)
    jalr ra, 0(t0)
    lw   ra, 12(sp)
    addi sp, sp, 16
    ret

# ---- volta() ----
# s0 = nosso banco, s1 = banco antigo, s2 = origem do 1º setor, s3 = buffer, s4 = página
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
# ---- destrava a flash; usa s4 ----
destrava:
    addi sp, sp, -16
    sw   ra, 12(sp)
    li   a0, 0x05           # trava: bits BP do 1º registrador ou CMP do 2º
    li   t0, 0x2000abec     # lê registrador de estado
    jalr ra, 0(t0)
    andi s4, a0, 0x7C
    li   a0, 0x35
    li   t0, 0x2000abec
    jalr ra, 0(t0)
    andi a0, a0, 0x40
    or   s4, s4, a0
    beqz s4, destravada
    li   t0, 0x2000ac1c     # modelo da flash, que a rotina de destravar consulta
    jalr ra, 0(t0)
    sw   a0, 0x17c(zero)
    li   t0, 0x1868         # destrava (0x20001918, roda em RAM)
    jalr ra, 0(t0)
destravada:
    lw   ra, 12(sp)
    addi sp, sp, 16
    ret
# ---- s0 = nosso banco, s1 = o outro ----
bancos:
    li   t0, 0x80140104     # remapeamento: 0 = rodando do banco 0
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
    beqz a0, sem_antigo     # não há antigo para voltar
    mv   a0, s2             # a reserva já tem a marca certa
    mv   a1, s3
    li   a2, 0x1000
    jal  ra, le
    j    regrava

antigo_ok:
    mv   a0, s1             # 1º setor inteiro, com a marca como está na flash
    mv   a1, s3
    li   a2, 0x1000
    jal  ra, le
    lbu  t0, MARCA(s3)
    li   t1, ATIVO
    beq  t0, t1, desativa   # já reativado numa vez anterior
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

    j    desativa
sem_antigo:                 # nada íntegro no outro banco: esta imagem fica (está ativa) e se confirma
    jal  ra, marca_confirmada
    j    fim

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

# ---- confirmada -> a0 = 1 se o CRC desta imagem está em CONFIRMA; a1 = esse CRC ----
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
    addi a0, s0, 0x18       # tamanho da imagem
    addi a1, sp, 4
    li   a2, 4
    jal  ra, le
    lw   a0, 4(sp)
    add  a0, a0, s0
    addi a0, a0, -4         # CRC no fim dela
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

# ---- confirma() -> a0 = 1 se deu certo. Só durante o teste: o antigo ativo e conferido ----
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
    # o antigo tem de estar inteiro e com a marca: é ele que liga se faltar energia aqui
    mv   a0, s1
    mv   a1, s1
    jal  ra, confere
    beqz a0, so_marca
    addi a0, s1, MARCA
    mv   a1, s3
    li   a2, 1
    jal  ra, le
    lbu  t0, 0(s3)
    li   t1, ATIVO
    bne  t0, t1, so_marca
    # registro de confirmação
    jal  ra, marca_confirmada
    beqz a0, 9f
    # nosso 1º setor, com a marca em branco; confere; marca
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
    # agora os dois valem; desativa o antigo, sem apagar
    sb   zero, 0(s3)
    addi a0, s1, MARCA
    mv   a1, s3
    li   a2, 1
    jal  ra, programa
    li   a0, 1
    j    9f
so_marca:                   # sem antigo ativo para garantir: basta esta imagem estar ativa
    addi a0, s0, MARCA
    mv   a1, s3
    li   a2, 1
    jal  ra, le
    lbu  t0, 0(s3)
    li   t1, ATIVO
    bne  t0, t1, 8f
    jal  ra, marca_confirmada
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

# ---- marca_confirmada: grava o CRC desta imagem em CONFIRMA -> a0 = confirmada() ----
marca_confirmada:
    addi sp, sp, -16
    sw   ra, 12(sp)
    sw   s2, 8(sp)
    sw   s0, 4(sp)
    sw   s1, 0(sp)
    addi sp, sp, -16
    jal  ra, bancos
    jal  ra, confirmada
    sw   a1, 0(sp)
    li   t0, CONFIRMA
    add  s2, s0, t0
    mv   a1, s2
    li   a0, 0x20
    li   a2, 1
    li   a3, 0
    li   a4, 0
    jal  ra, envia
    mv   a0, s2
    mv   a1, sp
    li   a2, 4
    jal  ra, programa
    jal  ra, confirmada
    addi sp, sp, 16
    lw   s1, 0(sp)
    lw   s0, 4(sp)
    lw   s2, 8(sp)
    lw   ra, 12(sp)
    addi sp, sp, 16
    ret

# ---- compara(a0 = setor) -> a0 = 1 se é igual ao buffer s3, fora a marca ----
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

# ---- VIA 04 02 e 04 03: s1 = pacote; a palavra evita acionar sem querer ----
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
palavra:                    # a0 = 0 se os bytes 2-4 são t1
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
voltou:                     # a0 = 0 se esta imagem ficou desativada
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

# ---- grava_setor(a0 = endereço), dados em s3; a marca fica em branco (0xFF) ----
grava_setor:
    addi sp, sp, -16
    sw   ra, 12(sp)
    sw   s0, 8(sp)
    mv   s0, a0
    mv   a1, a0
    li   a0, 0x20           # apagar setor de 4 KB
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

# ---- ativa(a0 = base do setor) grava a marca -> a0 = 1 se ficou 0x4B ----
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

# ---- confere(a0 = onde está o 1º setor, a1 = banco) -> a0 = 1 se o CRC32 é o esperado ----
# A marca conta como 0x4B, como no firmware. s0 setor, s1 banco, s2 posição, s3 fim, s4 crc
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
    addi a0, a0, 0x18       # tamanho da imagem, CRC incluído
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
    sw   t0, 272(sp)        # o CRC guardado na própria imagem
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
    sub  t0, s3, s2         # bytes desta página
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
    lw   t0, 272(sp)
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

# ---- primitivas, pelas rotinas do próprio firmware que já rodam em RAM ----
# Não usam as de cima (0x2000ace0/0x2000ad44): essas podem esperar o rádio.
le:                         # (endereço, destino, tamanho)
    mv   a5, a2
    mv   a4, a1
    li   a3, 1
    li   a2, 1
    mv   a1, a0
    li   a0, 0x3B
    li   t0, 0x1294
    j    chama
programa:                   # (endereço, origem, tamanho), sem cruzar página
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

# ---- portas na entrada de "apagar setor" e "gravar página" do firmware ----
# Só deixam passar atualização de firmware (abaixo de 0x80000) e só se esta imagem ainda é a ativa,
# ou seja, se não houve volta. Assim a config nunca muda, o antigo reativado não pode ser apagado e,
# sem volta possível, ainda dá para instalar outro firmware pelo cabo.
porta_apaga:
    addi sp, sp, -32
    sw   ra, 28(sp)
    jal  ra, pode
    lw   ra, 28(sp)
    addi sp, sp, 32
    beqz t0, 1f
    addi sp, sp, -16        # as duas instruções que a porta substituiu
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

# ---- pode: a0 = endereço -> t0 = 1 se passa; preserva a0-a2; usa 0-23(sp) de quem chama ----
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
    jal  ra, le             # pela flash, não pelo endereço mapeado, que pode estar em cache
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

# ---- no lugar de ler a config: padrões na RAM ----
# Entra depois do laço que põe nos padrões os códigos de Fn e dos atalhos do protocolo VIA em uso
# (sem ele a tecla Fn não funciona) e copia os padrões para as tabelas em uso. Depois aproveita a última
# config que o V0105 salvou: luzes, fileira F e tela. Só lê a flash.
padroes:
    addi a0, gp, -2048      # camadas 0, 2 e 3
    addi a1, gp, -196
    jal  ra, camada
    addi a1, gp, 284
    jal  ra, camada
    addi a1, gp, 524
    jal  ra, camada
    addi a0, gp, -1808      # camada 1 (Fn)
    addi a1, gp, 44
    jal  ra, camada
    addi a0, gp, -1152      # luz por tecla
    addi a1, gp, -596
    li   a2, 384
    jal  ra, copia
    li   t0, 0xFF           # F1-F12 sozinhas = multimídia, como o usuário usava; com Fn = F1-F12
    sb   t0, CONFIG+27(gp)
    jal  ra, config_antiga
    jal  ra, carrega_salvo
    li   t0, 0x200102b0     # fim da rotina original, que devolve os registradores
    jr   t0
# ---- config_antiga: registros de 48 bytes em 0x83000, o último vale; livres começam com FFFFFFFF ----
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
    bltu s0, t0, 9f         # nenhum
    mv   a0, s0
    mv   a1, sp
    li   a2, 48
    jal  ra, le
    # só vale se os campos conhecidos fizerem sentido
    lbu  t0, 0(sp)
    bnez t0, 9f
    lbu  t0, 1(sp)          # efeito
    li   t1, 19
    bgeu t0, t1, 9f
    li   t1, 10
    lbu  t0, 2(sp)          # brilho e velocidade, 0-9
    bgeu t0, t1, 9f
    lbu  t0, 3(sp)
    bgeu t0, t1, 9f
    lbu  t0, 27(sp)         # fileira F: 0 ou FF
    beqz t0, 3f
    li   t1, 0xFF
    bne  t0, t1, 9f
3:  lbu  t0, 33(sp)         # modo da tela
    li   t1, 3
    bgeu t0, t1, 9f
    lbu  t0, 34(sp)         # contagens: 1 ou mais, até 90 no total
    lbu  t1, 46(sp)
    beqz t0, 9f
    beqz t1, 9f
    add  t0, t0, t1
    li   t1, 90
    bltu t1, t0, 9f
    lbu  t0, 43(sp)         # atraso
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
copia:                      # preserva a0
    mv   t1, a0
1:  lbu  t0, 0(t1)
    sb   t0, 0(a1)
    addi t1, t1, 1
    addi a1, a1, 1
    addi a2, a2, -1
    bnez a2, 1b
    ret

# ---- comando VIA 0x03; s1 = pacote, ra já salvo pelo tratador ----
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
    li   t0, 0x2001b9f0     # fim comum: envia a resposta
    jr   t0
recusa:
    li   t0, 0x2001bdc4     # "comando não tratado"
    jr   t0

# ==== Ajustes salvos (v8) ====
# Dois setores alternados. Registro: 'G' '8' '7' 'S', versão 1, 0, tamanho (2), sequência (4), CRC32 (4),
# e os dados (os trechos da tabela, em ordem). CRC sobre os bytes 4-11 e os dados, sem inversão no fim.
# O cabeçalho é gravado por último: corte no meio = setor sem cabeçalho = ignorado.
.equ SALVO_A, 0xC0000
.equ SALVO_B, 0xC1000
.equ DADOS, 1920
.equ MAGICO, 0x53373847     # 'G' '8' '7' 'S'
.equ FORMATO, 0x07800001    # versão 1, 0, tamanho 1920
.equ ESTADO_ENVIO, 0x93000  # imagem.rs: envio de imagens em andamento
.equ MACROS, 0x80E94        # gp + 1684, 512 bytes
.equ TECLAS, 0x8073C        # gp - 196, 4 camadas de 240 bytes
.equ RAM_CONFIG, 0x80520    # gp - 736

# ---- crc_ram(a0 = início, a1 = tamanho, a2 = crc) -> a0 ----
crc_ram:
    la   t4, tabela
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

# ---- crc_flash(a0 = endereço, a1 = tamanho, a2 = crc) -> a0 ----
crc_flash:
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
    jal  ra, le
    lw   t0, 268(sp)
    add  s0, s0, t0
    sub  s1, s1, t0
    mv   a0, sp
    mv   a1, t0
    mv   a2, s2
    jal  ra, crc_ram
    mv   s2, a0
    j    1b
3:  mv   a0, s2
    lw   s2, 272(sp)
    lw   s1, 276(sp)
    lw   s0, 280(sp)
    lw   ra, 284(sp)
    addi sp, sp, 288
    ret

# ---- valida(a0 = setor) -> a0 = 1 se o registro é íntegro, a1 = sequência ----
valida:
    addi sp, sp, -32
    sw   ra, 28(sp)
    sw   s0, 24(sp)
    mv   s0, a0
    mv   a1, sp
    li   a2, 16
    jal  ra, le
    lw   t0, 0(sp)
    li   t1, MAGICO
    bne  t0, t1, 8f
    lw   t0, 4(sp)
    li   t1, FORMATO
    bne  t0, t1, 8f
    addi a0, s0, 4
    li   a1, 8
    li   a2, -1
    jal  ra, crc_flash
    mv   a2, a0
    addi a0, s0, 16
    li   a1, DADOS
    jal  ra, crc_flash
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

# ---- acha_salvo -> a0 = setor do registro íntegro mais novo (0 = nenhum), a1 = sequência ----
acha_salvo:
    addi sp, sp, -16
    sw   ra, 12(sp)
    sw   s0, 8(sp)
    sw   s1, 4(sp)
    li   s0, 0
    li   s1, 0
    li   a0, SALVO_A
    jal  ra, valida
    beqz a0, 1f
    li   s0, SALVO_A
    mv   s1, a1
1:  li   a0, SALVO_B
    jal  ra, valida
    beqz a0, 2f
    beqz s0, 3f
    bgeu s1, a1, 2f
3:  li   s0, SALVO_B
    mv   s1, a1
2:  mv   a0, s0
    mv   a1, s1
    lw   s1, 4(sp)
    lw   s0, 8(sp)
    lw   ra, 12(sp)
    addi sp, sp, 16
    ret

# ---- grava_trecho(a0 = destino, a1 = origem na RAM, a2 = tamanho), sem cruzar página ----
grava_trecho:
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
    jal  ra, programa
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

# ---- igual_salvo(a0 = setor) -> a0 = 1 se os dados salvos ali são iguais aos da RAM agora ----
igual_salvo:
    addi sp, sp, -352
    sw   ra, 284(sp)
    sw   s0, 280(sp)
    sw   s1, 276(sp)
    sw   s2, 272(sp)
    sw   s3, 268(sp)
    addi s0, a0, 16         # posição na flash
    addi a0, sp, 288        # a config como se salva: só os campos de ajuste
    jal  ra, config_mascarada
    la   s1, trechos
1:  lw   s2, 0(s1)          # posição na RAM
    beqz s2, 7f
    li   t0, RAM_CONFIG
    bne  s2, t0, 6f
    addi s2, sp, 288
6:  lw   s3, 4(s1)          # bytes que faltam deste trecho
    addi s1, s1, 8
2:  beqz s3, 1b
    li   a2, 256
    bleu a2, s3, 3f
    mv   a2, s3
3:  sw   a2, 264(sp)
    mv   a0, s0
    mv   a1, sp
    jal  ra, le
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

# ---- config_mascarada(a0 = destino de 64 bytes): a config da RAM só com os campos de ajuste ----
# (os que carrega_salvo pode aplicar); os outros vão como 0. Assim hora, protocolo VIA e bytes
# desconhecidos nem entram no registro, e "igual ao salvo" não depende deles.
config_mascarada:
    addi t3, gp, CONFIG
    li   t4, 0
    lw   t5, mascara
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
    lw   t5, mascara+4
3:  li   t1, 64
    bltu t4, t1, 1b
    ret

# ---- salva -> a0 = 0 feito / 3 não conferiu; a1 = sequência; a2 = 1 se já estava salvo ----
# Se a RAM é igual ao registro mais novo, não grava nada (poupa a flash). Senão grava no outro setor;
# o mais novo continua valendo até este conferir. Ordem: apaga, dados, cabeçalho por último.
salva:
    addi sp, sp, -112
    sw   ra, 44(sp)
    sw   s0, 40(sp)
    sw   s1, 36(sp)
    sw   s2, 32(sp)
    sw   s3, 28(sp)
    sw   s4, 24(sp)
    addi a0, sp, 48         # sp+48..111: a config como se salva
    jal  ra, config_mascarada
    jal  ra, acha_salvo
    mv   s0, a0             # setor do mais novo, 0 = nenhum
    mv   s1, a1             # sequência dele
    beqz s0, 1f
    mv   a0, s0
    jal  ra, igual_salvo
    beqz a0, 1f
    li   a0, 0
    mv   a1, s1
    li   a2, 1
    j    9f
1:  jal  ra, destrava       # usa s4
    li   t0, SALVO_A
    beq  s0, t0, 2f
    li   s0, SALVO_A        # o mais novo é o B, ou não há: grava no A
    j    3f
2:  li   s0, SALVO_B
3:  addi s1, s1, 1
    mv   a1, s0
    li   a0, 0x20           # apagar o setor
    li   a2, 1
    li   a3, 0
    li   a4, 0
    jal  ra, envia
    li   t0, MAGICO
    sw   t0, 0(sp)
    li   t0, FORMATO
    sw   t0, 4(sp)
    sw   s1, 8(sp)
    addi a0, sp, 4
    li   a1, 8
    li   a2, -1
    jal  ra, crc_ram
    mv   s2, a0
    addi t0, s0, 16
    sw   t0, 20(sp)
    la   s3, trechos
4:  lw   s4, 0(s3)          # origem na RAM (a config vem da cópia mascarada)
    beqz s4, 5f
    li   t0, RAM_CONFIG
    bne  s4, t0, 6f
    addi s4, sp, 48
6:  mv   a1, s4
    lw   a2, 4(s3)
    lw   a0, 20(sp)
    add  t0, a0, a2
    sw   t0, 20(sp)
    jal  ra, grava_trecho
    mv   a0, s4
    lw   a1, 4(s3)
    mv   a2, s2
    jal  ra, crc_ram
    mv   s2, a0
    addi s3, s3, 8
    j    4b
5:  sw   s2, 12(sp)
    mv   a0, s0             # cabeçalho por último
    mv   a1, sp
    li   a2, 16
    jal  ra, programa
    jal  ra, acha_salvo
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

# ---- ao ligar (no fim de padroes): aplica o registro salvo, se houver ----
# Config: só os campos conhecidos e com valor válido (aplica_config); o resto da config salva (hora,
# protocolo VIA no byte 49, bytes desconhecidos) nunca volta para a RAM. Os outros trechos vão inteiros:
# o CRC garante que são os que foram salvos. Sem registro íntegro, tudo fica como nas versões anteriores.
carrega_salvo:
    addi sp, sp, -96
    sw   ra, 92(sp)
    sw   s0, 88(sp)
    sw   s1, 84(sp)
    jal  ra, acha_salvo
    beqz a0, 5f
    addi s0, a0, 16
    mv   a0, s0
    mv   a1, sp
    li   a2, 64
    jal  ra, le
    mv   a0, sp
    jal  ra, aplica_config
    addi s0, s0, 64
    la   s1, trechos+8
1:  lw   a1, 0(s1)
    beqz a1, 9f
    lw   a2, 4(s1)
    mv   a0, s0
    add  s0, s0, a2
    jal  ra, le
    addi s1, s1, 8
    j    1b
5:  li   a0, 0x8A000        # nada salvo: as macros que estão na flash (o 1º registro, como antes)
    li   a1, MACROS
    li   a2, 512
    jal  ra, le
9:  lw   s1, 84(sp)
    lw   s0, 88(sp)
    lw   ra, 92(sp)
    addi sp, sp, 96
    ret

# ---- aplica_config(a0 = os 64 bytes salvos): campo a campo, só o que for válido ----
aplica_config:
    addi t3, gp, CONFIG
    la   t2, limites
1:  lbu  t0, 0(t2)          # posição; 0 = fim
    beqz t0, 3f
    lbu  t1, 1(t2)          # maior valor aceito
    addi t2, t2, 2
    add  t4, a0, t0
    lbu  t4, 0(t4)
    bltu t1, t4, 1b
    add  t5, t3, t0
    sb   t4, 0(t5)
    j    1b
3:  lbu  t4, 1(a0)          # efeito: 0-18 ou 0x55 (cor por tecla)
    li   t1, 19
    bltu t4, t1, 4f
    li   t1, 0x55
    bne  t4, t1, 5f
4:  sb   t4, 1(t3)
5:  lbu  t4, 27(a0)         # fileira F: 0 ou FF
    beqz t4, 6f
    li   t1, 0xFF
    bne  t4, t1, 7f
6:  sb   t4, 27(t3)
7:  lbu  t4, 33(a0)         # tela: modo, contagens e atraso, só juntos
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

# ---- VIA 04 23 a 04 26 (tela.rs manda para cá); s1 = pacote, s2-s4 e ra já salvos ----
ajustes_via:
    lbu  t0, 1(s1)
    li   t1, 0x23
    beq  t0, t1, pede_salva
    li   t1, 0x24
    beq  t0, t1, pede_estado
    li   t1, 0x25
    beq  t0, t1, pede_apaga
    li   t1, 0x26
    beq  t0, t1, pede_hora
    li   t1, 0x27
    beq  t0, t1, pede_firmware
    li   t1, 0x28
    beq  t0, t1, pede_bateria
    li   t0, 0x2001bdc4     # "comando não tratado"
    jr   t0
aj_recusa:
    li   a0, 1
aj_resp:
    sb   a0, 4(s1)
    li   t0, 0x2001b9f0
    jr   t0

# 04 28 -> 5 bateria em % (0-100), 6 carga: 0 descarregando, 1 carregando, 2 cheia. Só lê.
pede_bateria:
    lbu  t0, 1068(gp)
    sb   t0, 5(s1)
    lbu  t0, 1502(gp)
    sb   t0, 6(s1)
    li   a0, 0
    j    aj_resp

pede_salva:                 # 04 23 'S' 'A' 'V'
    li   t1, 0x564153
    jal  ra, palavra
    bnez a0, aj_recusa
    li   t0, ESTADO_ENVIO
    lw   t0, 0(t0)
    bnez t0, aj_recusa
    jal  ra, salva
    sb   a2, 9(s1)
    sb   a1, 5(s1)
    srli a1, a1, 8
    sb   a1, 6(s1)
    srli a1, a1, 8
    sb   a1, 7(s1)
    srli a1, a1, 8
    sb   a1, 8(s1)
    j    aj_resp

pede_estado:                # 04 24 -> 5 = 0 nada / 1 setor A / 2 setor B, 6-9 sequência, 10 formato,
    jal  ra, acha_salvo     #   11-12 tamanho dos dados, 13 = 1 se a RAM é igual ao salvo
    mv   s2, a0
    li   t0, 0
    beqz a0, 1f
    li   t0, 1
    li   t1, SALVO_A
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
    li   t0, DADOS & 0xFF
    sb   t0, 11(s1)
    li   t0, DADOS >> 8
    sb   t0, 12(s1)
    li   a0, 0
    beqz s2, 2f
    mv   a0, s2
    jal  ra, igual_salvo
2:  sb   a0, 13(s1)
    li   a0, 0
    j    aj_resp

pede_apaga:                 # 04 25 'A' 'P' 'G': apaga os dois setores; ao religar, os padrões
    li   t1, 0x475041
    jal  ra, palavra
    bnez a0, aj_recusa
    li   t0, ESTADO_ENVIO
    lw   t0, 0(t0)
    bnez t0, aj_recusa
    jal  ra, destrava       # usa s4 (o tratador o devolve)
    jal  ra, acha_salvo     # o mais velho primeiro: um corte no meio deixa o mais novo, nunca o velho
    li   s2, SALVO_A
    li   s3, SALVO_B
    bne  a0, s2, 1f
    li   s2, SALVO_B
    li   s3, SALVO_A
1:  mv   a1, s2
    li   a0, 0x20
    li   a2, 1
    li   a3, 0
    li   a4, 0
    jal  ra, envia
    mv   a1, s3
    li   a0, 0x20
    li   a2, 1
    li   a3, 0
    li   a4, 0
    jal  ra, envia
    li   a0, 0
    j    aj_resp

# 04 27 -> 5 estado: bit 0 esta imagem ativa, bit 1 confirmada, bit 2 outro banco com firmware íntegro,
#   bit 3 outro banco ativo; 6 banco desta (0 ou 4 = 0x40000); 7-10 CRC32 desta; 11-14 CRC32 do outro
#   (0 se não íntegro). Só lê. Atualizar só faz efeito com o bit 0; e só é seguro com o bit 1 ou sem o 2.
pede_firmware:
    addi sp, sp, -16
    mv   s3, s1             # pacote (bancos muda s0 e s1)
    li   s4, 0
    jal  ra, bancos
    srli t0, s0, 16
    sb   t0, 6(s3)
    addi a0, s0, MARCA
    mv   a1, sp
    li   a2, 1
    jal  ra, le
    lbu  t0, 0(sp)
    li   t1, ATIVO
    bne  t0, t1, 1f
    ori  s4, s4, 1
1:  jal  ra, confirmada
    beqz a0, 2f
    ori  s4, s4, 2
2:  addi a0, s3, 7
    jal  ra, poe32
    addi a0, s1, MARCA
    mv   a1, sp
    li   a2, 1
    jal  ra, le
    lbu  t0, 0(sp)
    li   t1, ATIVO
    bne  t0, t1, 3f
    ori  s4, s4, 8
3:  sw   zero, 4(sp)
    mv   a0, s1
    mv   a1, s1
    jal  ra, confere
    beqz a0, 4f
    ori  s4, s4, 4
    addi a0, s1, 0x18
    mv   a1, sp
    li   a2, 4
    jal  ra, le
    lw   a0, 0(sp)
    add  a0, a0, s1
    addi a0, a0, -4
    addi a1, sp, 4
    li   a2, 4
    jal  ra, le
4:  lw   a1, 4(sp)
    addi a0, s3, 11
    jal  ra, poe32
    sb   s4, 5(s3)
    mv   s1, s3
    addi sp, sp, 16
    li   a0, 0
    j    aj_resp
poe32:                      # a1 -> 4 bytes em a0, o baixo primeiro
    sb   a1, 0(a0)
    srli a1, a1, 8
    sb   a1, 1(a0)
    srli a1, a1, 8
    sb   a1, 2(a0)
    srli a1, a1, 8
    sb   a1, 3(a0)
    ret

pede_hora:                  # 04 26 seg min hora dia_semana dia mês ano (BCD, como na config 35-41)
    la   t2, hora_min
    la   t3, hora_max
    li   t4, 0
1:  add  t0, s1, t4
    lbu  t0, 2(t0)
    andi t1, t0, 15
    li   t5, 9
    bltu t5, t1, aj_recusa
    add  t1, t2, t4
    lbu  t1, 0(t1)
    bltu t0, t1, aj_recusa
    add  t1, t3, t4
    lbu  t1, 0(t1)
    bltu t1, t0, aj_recusa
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
    li   t0, 0x20011cb8     # grava a hora da config no relógio do chip, como o firmware faz
    jalr ra, 0(t0)
    li   a0, 0
    j    aj_resp

# ---- VIA 0x0E, 0x0F, 0x10 (macros) e 0x12 (teclas) pela RAM, que é o que vale e o que se salva ----
# Pedido: 1-2 posição (byte alto primeiro), 3 tamanho (até 28), dados a partir do byte 4.
via_fim:
    li   t0, 0x2001b9f0
    jr   t0
posicao:                    # a4 = limite -> a0 posição, a1 tamanho; fora do limite, só responde
    lbu  a0, 1(s1)
    lbu  t0, 2(s1)
    slli a0, a0, 8
    or   a0, a0, t0
    lbu  a1, 3(s1)
    li   t0, 28
    bltu t0, a1, via_fim
    add  t0, a0, a1
    bltu a4, t0, via_fim
    ret
macro_le:
    li   a3, MACROS
    li   a4, 512
    j    le_trecho
teclas_le:
    li   a3, TECLAS
    li   a4, 960
le_trecho:
    jal  ra, posicao
    add  a3, a3, a0
    addi a2, s1, 4
1:  beqz a1, via_fim
    lbu  t0, 0(a3)
    sb   t0, 0(a2)
    addi a3, a3, 1
    addi a2, a2, 1
    addi a1, a1, -1
    j    1b
macro_grava:
    li   a3, MACROS
    li   a4, 512
    jal  ra, posicao
    add  a3, a3, a0
    addi a2, s1, 4
1:  beqz a1, via_fim
    lbu  t0, 0(a2)
    sb   t0, 0(a3)
    addi a3, a3, 1
    addi a2, a2, 1
    addi a1, a1, -1
    j    1b
macro_zera:
    li   a3, MACROS
    li   a1, 512
1:  sb   zero, 0(a3)
    addi a3, a3, 1
    addi a1, a1, -1
    bnez a1, 1b
    j    via_fim

hora_min:
    .byte 0, 0, 0, 0, 1, 1, 0
hora_max:
    .byte 0x59, 0x59, 0x23, 6, 0x31, 0x12, 0x99
assinatura:                 # marca no arquivo: imagem com volta genérica (para quem for gravar conferir)
    .ascii "GMK87-AB1"
.balign 4
trechos:                    # o que se salva: endereço na RAM e tamanho
    .word RAM_CONFIG, 64    # config (gp - 736), só os campos de ajuste (config_mascarada)
    .word 0x805AC, 384      # cor por tecla (gp - 596)
    .word TECLAS, 960       # 4 camadas
    .word MACROS, 512       # macros
    .word 0, 0

campos:                     # luzes (1-8), fileira F (27), LED grande (28, 29, 31, 32), tela; 0 = fim
    .byte 1, 2, 3, 4, 5, 6, 7, 8, 27, 28, 29, 31, 32, 33, 34, 43, 44, 46, 0
.balign 4
mascara:                    # campos de ajuste da config: 1-9, 27-29, 31-34, 43, 44, 46, 47
    .word 0xB80003FE, 0x0000D807
limites:                    # aplica_config: posição e maior valor aceito; 0 = fim
    .byte 2, 9, 3, 9, 4, 255, 5, 255, 6, 255, 7, 255, 8, 255, 9, 255
    .byte 28, 6, 29, 9, 31, 255, 32, 255, 47, 255, 0
.balign 4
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
.globl ajustes_via
.globl macro_le
.globl macro_grava
.globl macro_zera
.globl teclas_le
.globl pede_confirma
.globl pede_volta
"#
);
