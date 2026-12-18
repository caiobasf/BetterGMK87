//! Commands `04 02` (confirm) and `04 03` (roll back): at any power cut, the bank the chip
//! picks must hold a complete firmware, and the old one must be able to come back.

use crate::cpu::{Cpu, Parada};
use crate::flash::{sorteia, Fase, Flash};
use crate::{antigo_falso, via, Cenario, BANCO, MARCA, RELOGIO, SYS_INIT};

pub(crate) const CONFIRMAR: [u8; 5] = [4, 2, b'S', b'I', b'M'];
pub(crate) const VOLTAR: [u8; 5] = [4, 3, b'V', b'O', b'L'];

impl Cenario {
    /// Boots the new image, sends the request (with an optional cut) and returns the flash and the response.
    pub(crate) fn pede(
        &self,
        f: Flash,
        pedido: &[u8],
        corte: Option<(usize, Fase, u64)>,
    ) -> Result<(Flash, Option<u8>), String> {
        let (mem, estado) = (f.mem, f.estado);
        let mut f = Flash::nova(mem);
        f.estado = estado;
        let (n, a) = (self.novo_em, self.antigo_em());
        f.permitido = vec![n..n + 0x1000, n + 0x3_0000..n + 0x3_2000, a..a + 0x1000];
        let mut cpu = Cpu::nova(&mut f, n as u32);
        cpu.roda(RELOGIO, &[SYS_INIT])
            .map_err(|e| format!("{e:?}"))?;
        cpu.flash.operacoes = 0;
        cpu.flash.corte = corte;
        match via(&mut cpu, pedido) {
            Ok(r) => {
                assert_eq!(r[..2], pedido[..2]);
                Ok((f, Some(r[2])))
            }
            Err(Parada::Corte) => Ok((f, None)),
            Err(Parada::Erro(e)) => Err(e),
        }
    }

    pub(crate) fn novo_inteiro(&self, f: &Flash) -> bool {
        let m = &f.mem[self.novo_em..][..self.nova.len()];
        m[..MARCA] == self.nova[..MARCA] && m[MARCA + 1..] == self.nova[MARCA + 1..]
    }

    /// Where the chip would boot, with the guarantee that a complete firmware is there.
    pub(crate) fn liga_inteiro(&self, f: &Flash) -> Result<usize, String> {
        let b = self.banco_de_boot(f).ok_or("MORTO: nenhum banco ativo")?;
        let ok = if b == self.novo_em {
            self.novo_inteiro(f)
        } else {
            self.antigo_perfeito(f)
        };
        // The only undefended case, same as the automatic rollback: marker read as 0x4B in the middle of the erase.
        if ok || f.meio_apagado == Some(b) {
            Ok(b)
        } else {
            Err(format!("banco {b:#x} ativo e incompleto"))
        }
    }

    /// From any state in which the new one boots, requesting the rollback must yield the old one, intact.
    fn volta_de(&self, f: Flash) -> Result<(), String> {
        let (f, r) = self.pede(f, &VOLTAR, None)?;
        if r != Some(0) || !self.antigo_perfeito(&f) || f.mem[self.novo_em + MARCA] == 0x4B {
            return Err(format!("a volta pedida falhou: {r:?}"));
        }
        Ok(())
    }
}

pub fn testa(nova: &[u8], novo_em: usize, prefere: usize) -> Result<(), String> {
    let c = Cenario {
        nova: nova.to_vec(),
        antigo: antigo_falso(0x3A34, 11),
        novo_em,
        prefere,
    };
    let mut s = 0xBEEF ^ (novo_em + prefere / 2) as u64;

    // A wrong keyword does nothing.
    for ruim in [
        [4, 2, b'V', b'O', b'L'],
        [4, 3, b'S', b'I', b'M'],
        [4, 2, 0, 0, 0],
    ] {
        let (f, r) = c.pede(c.recem_atualizado(), &ruim, None)?;
        assert_eq!((r, f.operacoes), (Some(1), 0));
    }
    // Confirm, reboot three times, roll back.
    let (mut f, r) = c.pede(c.recem_atualizado(), &CONFIRMAR, None)?;
    assert_eq!(r, Some(0));
    let ops_confirma = f.operacoes;
    let mut guardado = c.antigo.clone();
    guardado[MARCA] = 0;
    for _ in 0..3 {
        assert_eq!(c.liga_inteiro(&f)?, novo_em);
        assert!(
            f.mem[c.antigo_em()..][..guardado.len()] == guardado,
            "antigo não preservado"
        );
        f = c.liga(f, None)?.0;
        assert_eq!(f.operacoes, 0, "gravou ao ligar depois de confirmada");
    }
    let confirmado = || Ok::<_, String>(c.pede(c.recem_atualizado(), &CONFIRMAR, None)?.0);
    let (f, r) = c.pede(f, &VOLTAR, None)?;
    assert_eq!(r, Some(0));
    let ops_volta = f.operacoes;
    assert!(c.antigo_perfeito(&f) && c.liga_inteiro(&f)? == c.antigo_em());

    // Cuts at every operation of both commands.
    let mut cortes = 0;
    for (pedido, total) in [(&CONFIRMAR, ops_confirma), (&VOLTAR, ops_volta)] {
        for op in 0..total {
            for fase in [Fase::Antes, Fase::Durante, Fase::Durante, Fase::Depois] {
                let inicio = if pedido == &CONFIRMAR {
                    c.recem_atualizado()
                } else {
                    confirmado()?
                };
                let (f, r) = c.pede(inicio, pedido, Some((op, fase, sorteia(&mut s))))?;
                assert_eq!(r, None);
                let onde = |e| format!("{pedido:?} operação {op} {fase:?}: {e}");
                if c.liga_inteiro(&f).map_err(onde)? == novo_em {
                    // The new one boots: either confirmed, or still on trial (and then it rolls back on its own).
                    let (f, _) = c.liga(f, None).map_err(onde)?;
                    if c.liga_inteiro(&f).map_err(onde)? == novo_em {
                        c.volta_de(f).map_err(onde)?;
                    }
                }
                cortes += 1;
            }
        }
    }
    println!("confirmar/voltar, nova em {novo_em:#x}, chip prefere {prefere:#x}: {ops_confirma}+{ops_volta} operações, {cortes} cortes; sempre um firmware inteiro, e a volta funciona");
    Ok(())
}

/// v8: without an intact firmware in the other bank, the image never deactivates itself. At
/// power-up it just considers itself confirmed (writes its own CRC to the confirmation record);
/// confirm does the same; roll back is refused.
pub fn sem_antigo(nova: &[u8]) -> Result<(), String> {
    let mut quebrado = antigo_falso(0x3A34, 13);
    quebrado[0x2345] ^= 4;
    let mut s = 0xC0FFEE;
    let mut lixo = vec![0u8; 0x3A34];
    lixo.iter_mut().for_each(|b| *b = sorteia(&mut s) as u8);
    lixo[0x18..0x1C].copy_from_slice(&0x3A34u32.to_le_bytes());
    let mut casos = 0;
    for (nome, outro) in [
        ("apagado", vec![0xFF; 0x3A34]),
        ("um bit trocado", quebrado),
        ("lixo com tamanho certo", lixo),
    ] {
        for novo_em in [0, BANCO] {
            let c = Cenario {
                nova: nova.to_vec(),
                antigo: outro.clone(),
                novo_em,
                prefere: novo_em,
            };
            let a = c.antigo_em();
            let inicio = c.recem_atualizado();
            let outro_antes = inicio.mem[a..a + 0x4_0000].to_vec();
            let (f, _) = c.liga(c.recem_atualizado(), None)?;
            assert_eq!(f.mem[novo_em + MARCA], 0x4B, "{nome}: desativou sem ter para onde voltar");
            assert!(f.mem[a..a + 0x4_0000] == outro_antes[..], "{nome}: mexeu no outro banco");
            assert_eq!(f.operacoes, 2, "{nome}: só o registro de confirmação");
            let total = f.operacoes;
            let (f, _) = c.liga(f, None)?;
            assert_eq!(f.operacoes, 0, "{nome}: gravou de novo ao religar");
            assert_eq!(c.banco_de_boot(&f), Some(novo_em));
            // Cuts in the confirmation record: the image stays active and confirms itself later.
            for op in 0..total {
                for fase in [Fase::Antes, Fase::Durante, Fase::Depois] {
                    let (f, cortou) =
                        c.liga(c.recem_atualizado(), Some((op, fase, sorteia(&mut s))))?;
                    assert!(cortou && f.mem[novo_em + MARCA] == 0x4B);
                    let (f, _) = c.liga(f, None)?;
                    let (f, _) = c.liga(f, None)?;
                    assert_eq!((f.operacoes, c.banco_de_boot(&f)), (0, Some(novo_em)));
                    casos += 1;
                }
            }
            // Confirm: succeeds and doesn't touch the other bank; roll back: refused.
            let (f, r) = c.pede(c.recem_atualizado(), &CONFIRMAR, None)?;
            assert_eq!(r, Some(0), "{nome}: confirmar");
            assert!(f.mem[a..a + 0x4_0000] == outro_antes[..] && f.mem[novo_em + MARCA] == 0x4B);
            let (f, r) = c.pede(c.recem_atualizado(), &VOLTAR, None)?;
            assert_eq!(r, Some(1), "{nome}: voltar sem ter para onde");
            assert!(f.mem[a..a + 0x4_0000] == outro_antes[..] && f.mem[novo_em + MARCA] == 0x4B);
        }
    }
    println!("sem firmware íntegro no outro banco (apagado, 1 bit trocado, lixo), nos dois bancos: nunca se desativa, só se dá por confirmada; {casos} cortes; confirmar aceito, voltar recusado");
    Ok(())
}
