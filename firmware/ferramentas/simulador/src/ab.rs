//! v8: volta genérica com os firmwares reais no outro banco, atualização A/B (a imagem do projeto
//! grava a seguinte pelo `FFEF`, sem passar pelo V0105) e gravação de um firmware de fábrica.

use gravador::pacotes;

use crate::atualiza::{atualiza, Fim};
use crate::confirma::{CONFIRMAR, VOLTAR};
use crate::flash::{sorteia, Fase, Flash};
use crate::cpu::Cpu;
use crate::{outra_versao, via, Cenario, BANCO, CONFIRMA, MARCA, RELOGIO, SYS_INIT};

fn le(caminho: &std::path::Path) -> Result<Vec<u8>, String> {
    std::fs::read(caminho).map_err(|e| format!("{}: {e}", caminho.display()))
}

/// CRC32 guardado no fim da imagem.
fn crc_de(img: &[u8]) -> [u8; 4] {
    img[img.len() - 4..].try_into().unwrap()
}

/// Volta, confirmar e voltar com cada firmware real no outro banco, nos dois bancos.
fn reais(nova: &[u8], antigos: &[(&str, Vec<u8>)]) -> Result<(), String> {
    for (nome, antigo) in antigos {
        for novo_em in [0, BANCO] {
            let c = Cenario {
                nova: nova.to_vec(),
                antigo: antigo.clone(),
                novo_em,
                prefere: novo_em,
            };
            let onde = |e: String| format!("{nome}, nova em {novo_em:#x}: {e}");
            // Ao ligar a nova: o antigo volta a ser o ativo, inteiro; a nova se desativa.
            let (f, _) = c.liga(c.recem_atualizado(), None).map_err(onde)?;
            assert!(c.antigo_perfeito(&f), "{nome}: antigo não ficou inteiro");
            assert_eq!(f.mem[novo_em + MARCA], 0, "{nome}: nova continuou ativa");
            assert_eq!(c.banco_de_boot(&f), Some(c.antigo_em()));
            // Confirmar: a nova fica, o antigo é guardado (só a marca zerada).
            let (f, r) = c.pede(c.recem_atualizado(), &CONFIRMAR, None).map_err(onde)?;
            assert_eq!(r, Some(0), "{nome}: confirmar");
            assert_eq!(c.liga_inteiro(&f).map_err(onde)?, novo_em);
            let mut guardado = antigo.clone();
            guardado[MARCA] = 0;
            assert!(f.mem[c.antigo_em()..][..antigo.len()] == guardado[..]);
            let (f, _) = c.liga(f, None).map_err(onde)?;
            assert_eq!(f.operacoes, 0, "{nome}: gravou ao religar confirmada");
            // Voltar: o antigo, inteiro, volta a ser o ativo.
            let (f, r) = c.pede(f, &VOLTAR, None).map_err(onde)?;
            assert_eq!(r, Some(0), "{nome}: voltar");
            assert!(c.antigo_perfeito(&f) && c.banco_de_boot(&f) == Some(c.antigo_em()));
        }
    }
    let nomes: Vec<_> = antigos.iter().map(|(n, _)| *n).collect();
    println!(
        "volta genérica com firmwares reais no outro banco ({}), nos dois bancos: volta, confirmar e voltar certos",
        nomes.join(", ")
    );
    Ok(())
}

/// Liga a imagem do cenário e manda um pedido VIA; devolve a flash e a resposta inteira.
fn pergunta(c: &Cenario, f: Flash, q: &[u8]) -> Result<(Flash, Vec<u8>), String> {
    let mut f = Flash::nova(f.mem);
    f.permitido = c.permitido();
    let r = {
        let mut cpu = Cpu::nova(&mut f, c.novo_em as u32);
        cpu.roda(RELOGIO, &[SYS_INIT]).map_err(|e| format!("{e:?}"))?;
        let ops = cpu.flash.operacoes;
        let r = via(&mut cpu, q).map_err(|e| format!("{e:?}"))?;
        assert_eq!(cpu.flash.operacoes, ops, "04 27 gravou");
        r
    };
    Ok((f, r))
}

/// `04 27`: estado, banco, CRC desta e do outro.
fn estado(c: &Cenario, f: Flash) -> Result<(Flash, u8, u8, [u8; 4], [u8; 4]), String> {
    let (f, r) = pergunta(c, f, &[4, 0x27])?;
    assert_eq!((r[0], r[1], r[4]), (4, 0x27, 0));
    Ok((f, r[5], r[6], r[7..11].try_into().unwrap(), r[11..15].try_into().unwrap()))
}

/// Estado com `a` ativa e confirmada em `x` e `velho` guardado (marca zero) no outro banco.
fn instalada(a: &[u8], velho: &[u8], x: usize) -> Flash {
    let y = BANCO - x;
    let mut m = vec![0xFF; 0x10_0000];
    let mut s = 4242;
    m[0x8_0000..].fill_with(|| sorteia(&mut s) as u8);
    m[x..][..a.len()].copy_from_slice(a);
    m[x + CONFIRMA..][..4].copy_from_slice(&crc_de(a));
    m[y..][..velho.len()].copy_from_slice(velho);
    m[y + MARCA] = 0;
    let mut f = Flash::nova(m);
    // Atualizar escreve só no outro banco e na marca deste; a volta da nova, no 1º setor deste.
    f.permitido = vec![y..y + 0x4_0000, x..x + 0x1000];
    f
}

/// Liga a imagem de `banco` (sem pedido nenhum) e devolve a flash.
fn liga_em(f: Flash, img: &[u8], outro: &[u8], banco: usize) -> Result<Flash, String> {
    let c = Cenario {
        nova: img.to_vec(),
        antigo: outro.to_vec(),
        novo_em: banco,
        prefere: banco,
    };
    Ok(c.liga(f, None)?.0)
}

/// Depois de um corte: liga quantas vezes for preciso, sempre no banco ativo, e devolve onde ficou.
/// Em qualquer momento, o banco ativo tem de ter um firmware inteiro.
fn resolve(
    mut f: Flash,
    a: &[u8],
    b: &[u8],
    x: usize,
    prefere: usize,
) -> Result<(usize, Flash), String> {
    let y = BANCO - x;
    for _ in 0..4 {
        let ativo = |b: usize| f.mem[b + MARCA] == 0x4B;
        let banco = [prefere, BANCO - prefere]
            .into_iter()
            .find(|&b| ativo(b))
            .ok_or("MORTO: nenhum banco ativo")?;
        let (img, outro) = if banco == x { (a, b) } else { (b, a) };
        let inteiro = {
            let m = &f.mem[banco..][..img.len()];
            m[..MARCA] == img[..MARCA] && m[MARCA + 1..] == img[MARCA + 1..]
        };
        if !inteiro {
            return Err(format!("banco {banco:#x} ativo e incompleto"));
        }
        let confirmada = f.mem[banco + CONFIRMA..][..4] == crc_de(img);
        if banco == x || confirmada {
            return Ok((banco, f));
        }
        // A nova, ainda em teste: liga e devolve o lugar ao antigo.
        f = liga_em(f, img, outro, y)?;
    }
    Err("não parou num firmware".into())
}

/// A (confirmada em `x`) grava B pelo `FFEF`; B liga, devolve o lugar a A; confirmar e voltar.
fn atualizacao(a: &[u8], b: &[u8], velho: &[u8], x: usize) -> Result<(), String> {
    let y = BANCO - x;
    let pb = pacotes(b);
    let mut s = 0xAB ^ x as u64;

    // Caminho normal.
    let mut f = instalada(a, velho, x);
    assert_eq!(atualiza(&mut f, x, &pb)?, Fim::Codigo(0));
    assert!(f.mem[y..][..b.len()] == *b, "B não foi gravada inteira");
    let mut a_guardada = a.to_vec();
    a_guardada[MARCA] = 0;
    assert!(f.mem[x..][..a.len()] == a_guardada[..], "A mudou além da marca");
    let atualizado = f.mem.clone();
    let novo = || {
        let mut f = Flash::nova(atualizado.clone());
        f.permitido = vec![y..y + 0x4_0000, x..x + 0x1000];
        f
    };
    let cb = Cenario {
        nova: b.to_vec(),
        antigo: a.to_vec(),
        novo_em: y,
        prefere: y,
    };
    // 04 27 em cada fase: B em teste (desativada, A ativa e íntegra), B confirmada, e A.
    let (crc_a, crc_b) = (crc_de(a), crc_de(b));
    let banco_y = (y >> 16) as u8;
    let (f, e, bn, c1, c2) = estado(&cb, novo())?;
    assert_eq!((e, bn, c1, c2), (0b1100, banco_y, crc_b, crc_a), "04 27 com B em teste");
    let (f, _) = cb.pede(f, &CONFIRMAR, None)?;
    let (_, e, _, _, c2) = estado(&cb, f)?;
    assert_eq!((e, c2), (0b0111, crc_a), "04 27 com B confirmada");
    let ca = Cenario { nova: a.to_vec(), antigo: b.to_vec(), novo_em: x, prefere: x };
    let (_, e, bn, c1, c2) = estado(&ca, instalada(a, &vec![0xFF; 0x3000], x))?;
    assert_eq!((e, bn, c1, c2), (0b0011, (x >> 16) as u8, crc_a, [0; 4]), "04 27 sem nada no outro banco");
    // B liga em teste e devolve o lugar a A; religar dá A, que não grava nada.
    let f = liga_em(novo(), b, a, y)?;
    assert!(cb.antigo_perfeito(&f) && f.mem[y + MARCA] == 0);
    let f = liga_em(f, a, b, x)?;
    assert_eq!(f.operacoes, 0, "A gravou ao ligar");
    assert!(cb.antigo_perfeito(&f));
    // B em teste não aceita outra atualização (apagaria A, a única volta).
    let mut f = liga_em(novo(), b, a, y)?;
    f.permitido = vec![y..y + 0x4_0000, x..x + 0x1000];
    atualiza(&mut f, y, &pacotes(velho))?;
    assert!(cb.antigo_perfeito(&f) && cb.banco_de_boot(&f) == Some(x));
    // Confirmar B: fica B; A guardada; religar B não grava.
    let (f, r) = cb.pede(novo(), &CONFIRMAR, None)?;
    assert_eq!(r, Some(0));
    assert_eq!(cb.liga_inteiro(&f)?, y);
    assert!(f.mem[x..][..a.len()] == a_guardada[..]);
    let f = liga_em(f, b, a, y)?;
    assert_eq!(f.operacoes, 0, "B gravou ao ligar depois de confirmada");
    // Voltar de B confirmada: A de novo, que já estava confirmada e não grava nada.
    let (f, r) = cb.pede(f, &VOLTAR, None)?;
    assert_eq!(r, Some(0));
    assert!(cb.antigo_perfeito(&f) && cb.banco_de_boot(&f) == Some(x));
    let f = liga_em(f, a, b, x)?;
    assert_eq!(f.operacoes, 0);

    // Cortes na atualização: começo, fim e pontos ao acaso; os dois bancos preferidos.
    let mut total = instalada(a, velho, x);
    atualiza(&mut total, x, &pb)?;
    let total = total.operacoes;
    let pontos: Vec<usize> = (0..4)
        .chain((0..30).map(|_| sorteia(&mut s) as usize % total))
        .chain(total - 4..total)
        .collect();
    let mut cortes = 0;
    for &op in &pontos {
        for fase in [Fase::Antes, Fase::Durante, Fase::Depois] {
            for prefere in [x, y] {
                let mut f = instalada(a, velho, x);
                f.corte = Some((op, fase, sorteia(&mut s)));
                assert_eq!(atualiza(&mut f, x, &pb)?, Fim::FaltouEnergia);
                let (banco, f) = resolve(f, a, b, x, prefere)
                    .map_err(|e| format!("atualização, operação {op} {fase:?}: {e}"))?;
                assert_eq!(banco, x, "operação {op} {fase:?}: não terminou em A");
                assert!(f.mem[x..][..a.len()] == *a, "A não ficou inteira");
                cortes += 1;
            }
        }
    }
    // Cortes em B ligando pela 1ª vez (a volta para A).
    let ops_volta = liga_em(novo(), b, a, y)?.operacoes;
    let (mut cortes_volta, mut sem_defesa) = (0, 0);
    for op in 0..ops_volta {
        for fase in [Fase::Antes, Fase::Durante, Fase::Depois] {
            for prefere in [x, y] {
                let c = Cenario { prefere, ..cb.clone() };
                let (f, cortou) = c.liga(novo(), Some((op, fase, sorteia(&mut s))))?;
                assert!(cortou);
                let meio = f.meio_apagado;
                let (banco, f) = match resolve(f, a, b, x, prefere) {
                    Ok(v) => v,
                    // O caso sem defesa de sempre: a marca de A leu 0x4B no meio do apagamento.
                    Err(e) if e.contains("incompleto") && meio == Some(x) => {
                        sem_defesa += 1;
                        cortes_volta += 1;
                        continue;
                    }
                    Err(e) => return Err(format!("volta, operação {op} {fase:?}: {e}")),
                };
                assert_eq!(banco, x);
                assert!(f.mem[x..][..a.len()] == *a);
                cortes_volta += 1;
            }
        }
    }
    // Cortes ao confirmar B: sempre um firmware inteiro ativo; e A ou B confirmada no fim.
    let ops_confirma = cb.pede(novo(), &CONFIRMAR, None)?.0.operacoes;
    let mut cortes_confirma = 0;
    for op in 0..ops_confirma {
        for fase in [Fase::Antes, Fase::Durante, Fase::Depois] {
            for prefere in [x, y] {
                let c = Cenario { prefere, ..cb.clone() };
                let (f, r) = c.pede(novo(), &CONFIRMAR, Some((op, fase, sorteia(&mut s))))?;
                assert_eq!(r, None);
                let onde = |e| format!("confirmar, operação {op} {fase:?}: {e}");
                let banco = c.liga_inteiro(&f).map_err(onde)?;
                if banco == y {
                    // B ligou: confirmada (fica) ou ainda em teste (volta sozinha para A).
                    let (fim, _) = resolve(f, a, b, x, prefere).map_err(onde)?;
                    assert!(fim == x || fim == y);
                }
                cortes_confirma += 1;
            }
        }
    }
    println!(
        "A/B a partir de {x:#x}: v8 grava outra v8 pelo FFEF ({total} operações), a nova volta para a anterior até confirmar; em teste recusa atualizar; {cortes} cortes na gravação, {cortes_volta} na volta ({sem_defesa} sem defesa), {cortes_confirma} ao confirmar; nunca sem firmware inteiro"
    );
    Ok(())
}

/// Da v8 confirmada, gravar um firmware de fábrica (ou uma versão do projeto anterior à v8).
fn de_volta_a_fabrica(a: &[u8], b: &[u8], outro: &[(&str, Vec<u8>)], x: usize) -> Result<(), String> {
    let y = BANCO - x;
    for (nome, img) in outro {
        let mut f = instalada(a, b, x);
        assert_eq!(atualiza(&mut f, x, &pacotes(img))?, Fim::Codigo(0), "{nome}");
        assert!(f.mem[y..][..img.len()] == img[..], "{nome}: não gravou inteiro");
        assert_eq!((f.mem[y + MARCA], f.mem[x + MARCA]), (0x4B, 0), "{nome}: marcas");
    }
    println!("da v8 em {x:#x}: V0105, V0111 e v7 gravados pelo FFEF e ativos; a v8 fica guardada (marca zero)");
    Ok(())
}

/// A v7 gravada a partir da v8: a volta dela só conhece o V0105, então não grava nada (fica sem volta).
fn v7_depois_da_v8(a: &[u8], v7: &[u8]) -> Result<(), String> {
    let c = Cenario {
        nova: v7.to_vec(),
        antigo: a.to_vec(),
        novo_em: BANCO,
        prefere: BANCO,
    };
    let (f, _) = c.liga(c.recem_atualizado(), None)?;
    assert_eq!((f.operacoes, f.mem[BANCO + MARCA]), (0, 0x4B));
    println!("v7 sobre a v8: fica ativa e não volta sozinha (só conhece o V0105)");
    Ok(())
}

pub fn tudo(caminho_v0111: &str, v0111: &[u8], nova: &[u8]) -> Result<(), String> {
    let oficial = std::path::Path::new(caminho_v0111)
        .parent()
        .and_then(|p| p.parent())
        .ok_or("caminho do V0111")?;
    let v0105 = le(&oficial.join("v0105/gmk87_v0105.bin"))?;
    let v7 = le(&oficial.join("../projeto/gmk87_projeto_v7_47C153FA.bin"))?;
    let b = outra_versao(nova);
    reais(
        nova,
        &[
            ("V0105", v0105.clone()),
            ("V0111", v0111.to_vec()),
            ("v7", v7.clone()),
            ("v8", b.clone()),
        ],
    )?;
    std::thread::scope(|t| {
        let h: Vec<_> = [0, BANCO]
            .map(|x| {
                let (n, b, v) = (nova, &b, &v0105);
                t.spawn(move || atualizacao(n, b, v, x))
            })
            .into_iter()
            .collect();
        h.into_iter()
            .try_for_each(|h| h.join().map_err(|_| "teste falhou".to_string())?)
    })?;
    for x in [0, BANCO] {
        de_volta_a_fabrica(
            nova,
            &b,
            &[("V0105", v0105.clone()), ("V0111", v0111.to_vec()), ("v7", v7.clone())],
            x,
        )?;
    }
    v7_depois_da_v8(nova, &v7)
}
