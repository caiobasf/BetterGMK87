//! Simula a atualização pelo cabo com o tratador `FFEF` real do V0111, no formato do atualizador
//! oficial, e confere o que sobra na flash quando algo dá errado.

use std::collections::VecDeque;
use std::time::Duration;

use gravador::{crc_do_teclado, envia_imagem, pacotes, Porta};

use crate::cpu::{Cpu, Parada};
use crate::flash::{sorteia, Fase, Flash};
use crate::{BANCO, CONFIRMA, ESPERA, MARCA, RELOGIO, SYS_INIT};

const TRATADOR: u32 = 0x2001_C508;
const PACOTE: u32 = 0x9_2504;
const ENVIA_USB: u32 = 0x2001_B768;
const DESLIGA_RADIO: u32 = 0x2000_FE88;
/// Fim da atualização: recebe o código do resultado e reinicia.
const FIM: u32 = 0x2001_C3DC;
const VOLTA: u32 = 0x1_FFF0;

#[derive(Debug, PartialEq)]
pub enum Fim {
    /// O firmware terminou e vai reiniciar; 0 = deu certo.
    Codigo(u32),
    FaltouEnergia,
    /// Os pacotes acabaram e o teclado continua esperando.
    Esperando,
}

/// O que uma atualização a partir de `banco` pode mudar.
fn permitido(banco: usize) -> Vec<std::ops::Range<usize>> {
    let destino = BANCO - banco;
    vec![
        destino..destino + 0x3_F000,
        banco + MARCA..banco + MARCA + 1,
        // v8 sem firmware íntegro no outro banco: ao ligar, só grava o próprio registro de confirmação
        banco + CONFIRMA..banco + CONFIRMA + 0x1000,
    ]
}

/// Teclado simulado no cabo: cada pacote passa pelo tratador real do firmware ligado.
struct Teclado<'a> {
    cpu: Cpu<'a>,
    respostas: VecDeque<Vec<u8>>,
    fim: Option<Fim>,
    /// Some a partir deste pacote (cabo solto).
    solta_em: Option<usize>,
    recebidos: usize,
}

impl<'a> Teclado<'a> {
    fn liga(f: &'a mut Flash, banco: usize) -> Result<Self, Parada> {
        let mut cpu = Cpu::nova(f, banco as u32);
        cpu.roda(RELOGIO, &[SYS_INIT])?;
        // O que o sys_init faria: endereço do outro banco (0x200154B4).
        for (i, b) in ((BANCO - banco) as u32)
            .to_le_bytes()
            .into_iter()
            .enumerate()
        {
            cpu.grava8(0xAF8 + i as u32, b)?;
        }
        // CRC que o main calcula ao ligar, para a consulta de versão.
        let tam = (0..4).try_fold(0, |v, i| {
            Ok::<_, Parada>(v | u32::from(cpu.le8(0x2000_0018 + i)?) << (8 * i))
        })?;
        for i in 0..4 {
            let b = cpu.le8(0x2000_0000 + tam - 4 + i)?;
            cpu.grava8(0x8_0C34 + i, b)?;
        }
        cpu.grava8(0x8_0C0F, 2)?; // modo cabo
        cpu.solto = true;
        cpu.pc = 0x191C; // liga a trava da flash, como no boot
        cpu.x[1] = VOLTA;
        cpu.roda(VOLTA, &[SYS_INIT, ESPERA])?;
        Ok(Teclado {
            cpu,
            respostas: VecDeque::new(),
            fim: None,
            solta_em: None,
            recebidos: 0,
        })
    }

    fn pacote(&mut self, p: &[u8; 64]) -> Result<(), Parada> {
        let cpu = &mut self.cpu;
        for (i, &b) in p.iter().enumerate() {
            cpu.grava8(PACOTE + i as u32, b)?;
        }
        cpu.x[10] = 1; // há dados
        cpu.x[12] = 64;
        cpu.x[1] = VOLTA;
        cpu.pc = TRATADOR;
        loop {
            match cpu.roda_ate(&[VOLTA, FIM, ENVIA_USB], &[ESPERA, DESLIGA_RADIO])? {
                ENVIA_USB => {
                    assert_eq!((cpu.x[10], cpu.x[12]), (2, 64));
                    let de = cpu.x[11];
                    let r = (0..64).map(|i| cpu.le8(de + i)).collect::<Result<_, _>>()?;
                    self.respostas.push_back(r);
                    cpu.x[10] = 0; // enviado (1 seria "ocupado")
                    cpu.pc = cpu.x[1];
                }
                FIM => {
                    let c = cpu.x[10];
                    self.respostas.push_back(vec![5, 2, 3, 0, 6, 0xFF, c as u8]);
                    self.fim = Some(Fim::Codigo(c));
                    return Ok(());
                }
                _ => return Ok(()),
            }
        }
    }
}

impl Porta for Teclado<'_> {
    fn envia(&mut self, p: &[u8; 64]) -> Result<(), String> {
        if self.fim.is_some() {
            return Err("teclado desconectado".into());
        }
        let n = self.recebidos;
        self.recebidos += 1;
        if self.solta_em.is_some_and(|s| n >= s) {
            return Ok(());
        }
        match self.pacote(p) {
            Err(Parada::Corte) => {
                self.fim = Some(Fim::FaltouEnergia);
                Ok(())
            }
            Err(Parada::Erro(e)) => panic!("{e}"),
            Ok(()) => Ok(()),
        }
    }

    fn recebe(&mut self, _: Duration) -> Result<Option<Vec<u8>>, String> {
        Ok(self.respostas.pop_front())
    }
}

/// Liga o firmware de `banco` e manda os pacotes sem olhar as respostas.
pub fn atualiza(f: &mut Flash, banco: usize, pacotes: &[[u8; 64]]) -> Result<Fim, String> {
    let mut t = match Teclado::liga(f, banco) {
        Ok(t) => t,
        Err(Parada::Corte) => return Ok(Fim::FaltouEnergia),
        Err(Parada::Erro(e)) => return Err(e),
    };
    for p in pacotes {
        t.envia(p)?;
        if let Some(f) = t.fim.take() {
            return Ok(f);
        }
    }
    Ok(Fim::Esperando)
}

/// O programa de envio de verdade (`gravador`) contra o firmware simulado.
fn testa_gravador(
    inicio: impl Fn() -> Flash,
    banco: usize,
    antigo: &[u8],
    nova: &[u8],
) -> Result<(), String> {
    let texto = |p| format!("{p:?}");
    let destino = BANCO - banco;
    let total = pacotes(nova).len();

    let mut f = inicio();
    let mut t = Teclado::liga(&mut f, banco).map_err(texto)?;
    let crc = u32::from_le_bytes(antigo[antigo.len() - 4..].try_into().unwrap());
    assert_eq!(crc_do_teclado(&mut t)?, crc);
    let mut vistos = 0;
    envia_imagem(&mut t, nova, |_, _| vistos += 1)?;
    assert_eq!(vistos, total - 1);
    assert!(t.respostas.is_empty(), "sobrou resposta");
    assert!(f.mem[destino..][..nova.len()] == *nova && f.mem[banco + MARCA] == 0);

    // Cabo solto: o programa para no primeiro silêncio e não manda mais nada.
    for s in [0, 1, 500, total - 1] {
        let mut f = inicio();
        let mut t = Teclado::liga(&mut f, banco).map_err(texto)?;
        t.solta_em = Some(s);
        let e = envia_imagem(&mut t, nova, |_, _| {}).unwrap_err();
        assert!(e.contains("parou de responder"), "{e}");
        assert_eq!(t.recebidos, s + 1);
        assert!(f.mem[banco..][..antigo.len()] == *antigo && f.mem[destino + MARCA] != 0x4B);
    }
    // Falta de energia no meio: também para, e o antigo continua.
    let mut f = inicio();
    f.corte = Some((5000, Fase::Durante, 1));
    let mut t = Teclado::liga(&mut f, banco).map_err(texto)?;
    envia_imagem(&mut t, nova, |_, _| {}).unwrap_err();
    assert!(f.mem[banco..][..antigo.len()] == *antigo && f.mem[destino + MARCA] != 0x4B);
    // Imagem corrompida: nem começa.
    let mut ruim = nova.to_vec();
    ruim[0x5000] ^= 1;
    let mut f = inicio();
    let mut t = Teclado::liga(&mut f, banco).map_err(texto)?;
    assert!(envia_imagem(&mut t, &ruim, |_, _| {})
        .unwrap_err()
        .contains("CRC32"));
    assert_eq!(t.recebidos, 0);
    println!(
        "a partir de {banco:#x}: gravador envia certo ({total} pacotes) e para na primeira falha"
    );
    Ok(())
}

/// `nova` deve ter sido montada com `--crc-antigo` igual ao CRC do `antigo`.
pub fn testa(antigo: &[u8], nova: &[u8], banco: usize) -> Result<(), String> {
    let destino = BANCO - banco;
    let inicio = || {
        let mut m = vec![0xFF; 0x10_0000];
        m[banco..][..antigo.len()].copy_from_slice(antigo);
        let mut f = Flash::nova(m);
        f.permitido = permitido(banco);
        f
    };
    let certo = pacotes(nova);
    testa_gravador(inicio, banco, antigo, nova)?;

    // Caminho normal, e depois a volta.
    let mut f = inicio();
    assert_eq!(atualiza(&mut f, banco, &certo)?, Fim::Codigo(0));
    assert!(f.mem[destino..][..nova.len()] == *nova);
    let mut esperado = antigo.to_vec();
    esperado[MARCA] = 0;
    assert!(f.mem[banco..][..antigo.len()] == esperado, "antigo mudou");
    let total = f.operacoes;
    let c = crate::Cenario {
        nova: nova.to_vec(),
        antigo: antigo.to_vec(),
        novo_em: destino,
        prefere: 0,
    };
    let (f, _) = c.liga(f, None)?;
    assert!(f.mem[banco..][..antigo.len()] == *antigo && f.mem[destino + MARCA] == 0);

    // Durante o teste (volta já feita), outra atualização não pode encostar no antigo.
    let mut f = c.recem_atualizado();
    // O código devolvido não vale: sem gravar nada, o firmware confere o antigo, que é válido, e
    // responde 0. Quem atualiza tem de perguntar a versão depois.
    atualiza(&mut f, destino, &certo)?;
    assert!(
        c.antigo_perfeito(&f),
        "atualização durante o teste mexeu no antigo"
    );
    assert_eq!(c.banco_de_boot(&f), Some(banco));

    // Sem volta possível (o outro banco não tem o antigo), a imagem ainda aceita outro firmware.
    let mut m = vec![0xFF; 0x10_0000];
    m[destino..][..nova.len()].copy_from_slice(nova);
    let mut f = Flash::nova(m);
    f.permitido = permitido(destino);
    assert_eq!(atualiza(&mut f, destino, &pacotes(antigo))?, Fim::Codigo(0));
    assert!(f.mem[banco..][..antigo.len()] == *antigo && f.mem[destino + MARCA] == 0);
    println!("a partir de {banco:#x}: durante o teste o antigo fica protegido; sem volta, aceita outro firmware");

    // Arquivo ou transmissão com defeito: o antigo tem de continuar ativo e o novo, não.
    let mut s = 77 + banco as u64;
    let mut ruins: Vec<(String, Vec<[u8; 64]>)> = Vec::new();
    for pos in [0x40, 0x1_0000, nova.len() - 2] {
        let mut img = nova.to_vec();
        img[pos] ^= 1;
        ruins.push((format!("bit trocado no arquivo em {pos:#x}"), pacotes(&img)));
    }
    for _ in 0..4 {
        let i = 1 + sorteia(&mut s) as usize % (certo.len() - 2);
        let mut p = certo.clone();
        p[i][10] ^= 0x10;
        ruins.push((format!("pacote {i} alterado"), p));
        let mut p = certo.clone();
        p.remove(i);
        ruins.push((format!("pacote {i} perdido"), p));
        ruins.push((format!("cabo solto no pacote {i}"), certo[..i].to_vec()));
    }
    let n = ruins.len();
    for (nome, p) in ruins {
        let mut f = inicio();
        let fim = atualiza(&mut f, banco, &p)?;
        assert_ne!(fim, Fim::Codigo(0), "aceitou: {nome}");
        assert!(
            f.mem[banco..][..antigo.len()] == *antigo,
            "estragou o antigo: {nome}"
        );
        assert_ne!(f.mem[destino + MARCA], 0x4B, "ativou o novo: {nome}");
    }

    // Falta de energia: começo, fim (todas as operações) e pontos ao acaso.
    let pontos: Vec<usize> = (0..6)
        .chain((0..40).map(|_| sorteia(&mut s) as usize % total))
        .chain(total - 6..total)
        .collect();
    let mut cortes = 0;
    for &op in &pontos {
        for fase in [Fase::Antes, Fase::Durante, Fase::Depois] {
            let mut f = inicio();
            f.corte = Some((op, fase, sorteia(&mut s)));
            assert_eq!(atualiza(&mut f, banco, &certo)?, Fim::FaltouEnergia);
            let velho_ok = f.mem[banco..][..antigo.len()] == *antigo;
            let novo_ok = f.mem[destino..][..nova.len()] == *nova;
            let marca = |b: usize| f.mem[b + MARCA] == 0x4B;
            assert!(
                marca(banco) || marca(destino),
                "MORTO: operação {op} {fase:?}"
            );
            assert!(!marca(banco) || velho_ok, "operação {op} {fase:?}");
            assert!(!marca(destino) || novo_ok, "operação {op} {fase:?}");
            cortes += 1;
        }
    }
    println!("atualização a partir de {banco:#x}: {total} operações; volta certa; {n} transmissões ruins recusadas; {cortes} cortes sem perder o teclado");
    Ok(())
}
