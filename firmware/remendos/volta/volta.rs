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
    beqz a0, fim            # não há antigo para voltar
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
    beqz a0, 9f
    addi a0, s1, MARCA
    mv   a1, s3
    li   a2, 1
    jal  ra, le
    lbu  t0, 0(s3)
    li   t1, ATIVO
    bne  t0, t1, 8f
    # registro de confirmação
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

campos:                     # luzes (1-8), fileira F (27), LED grande (28, 29, 31, 32), tela; 0 = fim
    .byte 1, 2, 3, 4, 5, 6, 7, 8, 27, 28, 29, 31, 32, 33, 34, 43, 44, 46, 0
.balign 4
esperado_rel:
    .word 0x7A1BC5FC        # CRC32 do firmware antigo (monta.py pode trocar para teste)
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
