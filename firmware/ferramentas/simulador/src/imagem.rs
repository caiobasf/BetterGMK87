//! Image upload and readback (`04 10`–`04 1B`): the app's upload code against the image firmware,
//! with an 8 MB memory that enforces the rules of the real one and a radio that drops packets.

use std::time::Duration;

use gmk87_proto::frame_codec::FRAME_BYTES;
use gmk87_proto::project_upload::{upload_frames, FrameWrite};
use gmk87_proto::via::ViaPort;

use gravador::copia::PortaVia;
use gravador::desenhos::{self, le_imagens, ABERTURA, SISTEMA};

use crate::cpu::{Cpu, Parada};
use crate::flash::sorteia;
use crate::ESPERA;

const VOLTA: u32 = 0x1_FFF0;
const OCUPADA: u32 = 0x2001_4A88;
const PERMITE: u32 = 0x2001_4A64;
const SELECIONA: u32 = 0x2001_49D8;
const COMANDO: u32 = 0x2001_5C44;
const GRAVA_DMA: u32 = 0x2000_FA74;
const LE_DMA: u32 = 0x2001_60AC;
const FIM_DMA: u32 = 0x2000_FD5C;
const BUFFER: u32 = 0x8_189C;
const QUADRO: u32 = 0x8_251C;
const DMA: u32 = 0x8_0800 + 1452;
const ANIMA: u32 = 0x767C;
const USUARIO: std::ops::Range<usize> = 0x26_0000..0x80_0000;
/// System images (clock, icons): only `04 21`/`04 22` touch these.
const SISTEMA_: std::ops::Range<usize> = 0..0x4_0000;

pub struct Teclado<'a, 'b> {
    cpu: &'a mut Cpu<'b>,
    pub externa: Vec<u8>,
    ocupada: u32,
    permitido: bool,
    leitura: Option<usize>,
    /// Chance in a thousand of losing the request, and the same of losing the response.
    perdas: u64,
    semente: u64,
    resposta: Option<Vec<u8>>,
    pedidos: usize,
    /// The keyboard powers off at this request.
    desliga_em: Option<usize>,
    /// The screen corrupts the frame in RAM at this request.
    suja_em: Option<usize>,
    apagados: usize,
    /// Allows erasing and writing the system images (only in their own test).
    sistema: bool,
}

impl<'a, 'b> Teclado<'a, 'b> {
    fn novo(cpu: &'a mut Cpu<'b>) -> Result<Self, Parada> {
        cpu.solto = true;
        cpu.grava8(0x8_0800 + 1362, 0x5E)?; // image memory model
        cpu.grava8(0x8_0800 + 1363, 0x16)?;
        let mut s = 4242;
        Ok(Teclado {
            cpu,
            externa: (0..0x80_0000).map(|_| sorteia(&mut s) as u8).collect(),
            ocupada: 0,
            permitido: false,
            leitura: None,
            perdas: 0,
            semente: 1,
            resposta: None,
            pedidos: 0,
            desliga_em: None,
            suja_em: None,
            apagados: 0,
            sistema: false,
        })
    }

    fn endereco(&mut self) -> Result<usize, Parada> {
        let b = |t: &mut Self, i| t.cpu.le8(BUFFER + i).map(usize::from);
        Ok(b(self, 1)? << 16 | b(self, 2)? << 8 | b(self, 3)?)
    }

    /// Runs a firmware routine, standing in for the image memory.
    fn chama(&mut self, pc: u32) -> Result<Option<u32>, Parada> {
        let mut buscou = None;
        self.cpu.pc = pc;
        self.cpu.x[1] = VOLTA;
        let paradas = [
            VOLTA, OCUPADA, PERMITE, SELECIONA, COMANDO, GRAVA_DMA, LE_DMA, FIM_DMA, 0x7504,
        ];
        loop {
            let onde = self.cpu.roda_ate(&paradas, &[ESPERA])?;
            let (a0, a1, a2) = (self.cpu.x[10], self.cpu.x[11], self.cpu.x[12]);
            match onde {
                VOLTA => return Ok(buscou),
                OCUPADA => {
                    self.cpu.x[10] = u32::from(self.ocupada > 0);
                    self.ocupada = self.ocupada.saturating_sub(1);
                }
                PERMITE => {
                    assert_eq!(self.ocupada, 0, "permissão com a memória ocupada");
                    self.permitido = true;
                }
                SELECIONA => assert_eq!((a0, a1), (2, 0x140)),
                COMANDO => {
                    assert_eq!((self.ocupada, a1, a2), (0, 0, 1));
                    match (self.cpu.le8(BUFFER)?, a0) {
                        (6, 1) => self.permitido = true,
                        (0xD8, 4) => {
                            let a = self.endereco()?;
                            let lugar = USUARIO.contains(&a) || self.sistema && SISTEMA_.contains(&a);
                            assert!(
                                self.permitido && a % 0x1_0000 == 0 && lugar,
                                "apagar {a:#x}"
                            );
                            self.externa[a..a + 0x1_0000].fill(0xFF);
                            (self.permitido, self.ocupada) = (false, 12);
                            self.apagados += 1;
                        }
                        c => panic!("comando {c:?}"),
                    }
                }
                GRAVA_DMA => {
                    assert_eq!(
                        (self.ocupada, a0, a1, self.cpu.le8(BUFFER)?),
                        (0, 1, BUFFER, 2)
                    );
                    let (a, n) = (self.endereco()?, a2 as usize - 4);
                    let lugar = USUARIO.contains(&a) || self.sistema && SISTEMA_.contains(&a);
                    assert!(
                        self.permitido && lugar && a % 256 + n <= 256,
                        "gravar {a:#x}"
                    );
                    for i in 0..n {
                        self.externa[a + i] &= self.cpu.le8(BUFFER + 4 + i as u32)?;
                    }
                    (self.permitido, self.ocupada) = (false, 2);
                    self.cpu.grava8(DMA, 0)?;
                }
                LE_DMA => {
                    assert_eq!(
                        (self.ocupada, self.cpu.le8(DMA)?),
                        (0, 0),
                        "leitura com a memória em uso"
                    );
                    assert_eq!(a1 as usize, FRAME_BYTES);
                    self.cpu.grava8(DMA, 0xFE)?;
                    self.leitura = Some(a0 as usize);
                    buscou = Some(a0);
                }
                FIM_DMA => assert_eq!(a0, 0x8_0800 + 836),
                _ => self.cpu.x[10] = 0,
            }
            self.cpu.pc = self.cpu.x[1];
        }
    }

    /// The DMA read finishes between one request and the next.
    fn termina_leitura(&mut self) -> Result<(), Parada> {
        if let Some(a) = self.leitura.take() {
            for i in 0..FRAME_BYTES {
                self.cpu.grava8(QUADRO + i as u32, self.externa[a + i])?;
            }
            self.cpu.grava8(DMA, 0xFF)?;
        }
        Ok(())
    }

    fn pede(&mut self, p: &[u8]) -> Result<Vec<u8>, Parada> {
        for i in 0..32 {
            self.cpu
                .grava8(0x9_2244 + i as u32, p.get(i).copied().unwrap_or(0))?;
        }
        self.cpu.grava8(0x8_0C0F, 1)?;
        self.cpu.grava8(0x8_0DC2, 1)?;
        let antes = (
            self.cpu.x[2],
            self.cpu.x[8],
            self.cpu.x[9],
            self.cpu.x[18..28].to_vec(),
        );
        self.chama(0x2001_B88C)?;
        let depois = (
            self.cpu.x[2],
            self.cpu.x[8],
            self.cpu.x[9],
            self.cpu.x[18..28].to_vec(),
        );
        assert_eq!(antes, depois, "registradores salvos mudaram");
        let r = (0..32).map(|i| self.cpu.le8(0x9_2244 + i)).collect();
        self.termina_leitura()?;
        r
    }

    fn passa_tempo(&mut self, segundos: u32) {
        self.cpu.relogio = self.cpu.relogio.wrapping_add(segundos * 16_000_000);
    }

    /// One animation step; returns the frame it went to fetch.
    fn anima(&mut self) -> Result<Option<u32>, Parada> {
        self.cpu.grava8(0x8_0C29, 0x7F)?;
        let envio = self.cpu.le8(0x8_0E10)?;
        self.cpu.grava8(0x8_0E10, envio & !0x10)?;
        let r = self.chama(ANIMA)?;
        self.termina_leitura()?;
        Ok(r.map(|a| (a >> 16) - 0x26))
    }
}

impl ViaPort for Teclado<'_, '_> {
    fn write(&mut self, p: &[u8; 32]) -> gmk87_proto::Result<()> {
        self.resposta = None;
        self.pedidos += 1;
        if self.desliga_em.is_some_and(|n| self.pedidos >= n) {
            return Ok(());
        }
        if sorteia(&mut self.semente) % 1000 < self.perdas {
            return Ok(());
        }
        let r = self.pede(p).unwrap_or_else(|e| panic!("{e:?}"));
        if sorteia(&mut self.semente) % 1000 >= self.perdas {
            self.resposta = Some(r);
        }
        Ok(())
    }

    fn read(&mut self, _: Duration) -> gmk87_proto::Result<Option<Vec<u8>>> {
        Ok(self.resposta.take())
    }
}

/// The system-image copy program talks to this keyboard.
impl PortaVia for Teclado<'_, '_> {
    fn envia(&mut self, p: &[u8; 32]) -> Result<(), String> {
        ViaPort::write(self, p).map_err(|e| e.to_string())?;
        // The screen draws something in the middle of the read: it changes the frame in RAM.
        if self.suja_em == Some(self.pedidos) {
            let b = self.cpu.le8(QUADRO + 60_000).unwrap();
            self.cpu.grava8(QUADRO + 60_000, b ^ 1).unwrap();
        }
        Ok(())
    }
    fn recebe(&mut self, _: Duration) -> Result<Option<Vec<u8>>, String> {
        Ok(self.resposta.take())
    }
}

/// Copies the system images and the boot animation, and checks byte by byte that nothing changed.
fn copia_desenhos(t: &mut Teclado) -> Result<(), String> {
    let antes = t.externa.clone();
    (t.perdas, t.pedidos, t.apagados) = (0, 0, 0);
    assert_eq!(desenhos::identifica(t)?, 9);
    let mut ultimo = 0;
    let abertura = le_imagens(t, ABERTURA, |n| ultimo = n)?;
    assert!(abertura == antes[ABERTURA] && ultimo == ABERTURA.len());
    println!(
        "cópia da abertura: {} bytes iguais, {} pacotes",
        abertura.len(),
        t.pedidos
    );
    for (nome, perdas, suja) in [
        ("rádio perfeito", 0, None),
        ("5% de perda", 50, None),
        ("tela desenhando no meio", 0, Some(1000)),
    ] {
        (t.perdas, t.pedidos, t.suja_em) = (perdas, 0, suja);
        let sistema = le_imagens(t, SISTEMA, |_| {})?;
        assert!(sistema == antes[SISTEMA], "{nome}: cópia diferente");
        println!(
            "cópia dos desenhos, {nome}: {} bytes iguais, {} pacotes",
            sistema.len(),
            t.pedidos
        );
    }
    (t.perdas, t.suja_em) = (0, None);
    // Last accepted region: ends within the 8 MB.
    t.pede(&[4, 0x10]).map_err(|e| format!("{e:?}"))?;
    assert_eq!(
        t.pede(&[4, 0x1A, 0xF0, 0x07])
            .map_err(|e| format!("{e:?}"))?[4],
        0
    );
    // Before the read finishes, no chunk is delivered.
    t.cpu.grava8(DMA, 0xFE).map_err(|e| format!("{e:?}"))?;
    assert_eq!(t.pede(&[4, 0x1B]).map_err(|e| format!("{e:?}"))?[4], 2);
    t.cpu.grava8(DMA, 0xFF).map_err(|e| format!("{e:?}"))?;
    t.pede(&[4, 0x17]).map_err(|e| format!("{e:?}"))?;
    assert!(
        t.externa == antes && t.apagados == 0,
        "a cópia mudou a memória"
    );
    Ok(())
}

/// Lights and keys through the app's modules: what gets written is what the firmware starts using.
fn luzes_e_teclas(t: &mut Teclado) -> Result<(), String> {
    use gmk87_proto::lighting::{self, Lighting, COLORS, LEDS, PER_KEY};
    let erro = |e: gmk87_proto::Error| e.to_string();
    t.perdas = 30;
    let config = |t: &mut Teclado, i: u32| t.cpu.le8(0x8_0520 + i).unwrap();
    for effect in (0..19).chain([PER_KEY]) {
        let l = Lighting {
            effect,
            brightness: effect % 10,
            speed: effect % 5,
            rainbow: effect % 2 == 0,
            color: COLORS[usize::from(effect) + 100],
        };
        lighting::apply(t, &l).map_err(erro)?;
        assert_eq!(lighting::read(t).map_err(erro)?, l);
        assert_eq!(std::array::from_fn(|i| config(t, 6 + i as u32)), l.color);
    }
    let cores: [[u8; 3]; LEDS] = std::array::from_fn(|i| [i as u8, 200 - i as u8, 7 * i as u8]);
    lighting::set_key_colors(t, &cores).map_err(erro)?;
    for (i, c) in cores.iter().flatten().enumerate() {
        assert_eq!(t.cpu.le8(0x8_0800 - 596 + i as u32).unwrap(), *c);
    }
    t.perdas = 0;
    for ruim in [
        &[4, 0x1C, 80, 6][..],
        &[4, 0x1C, 0, 0],
        &[4, 0x1C, 0, 10],
        &[4, 0x1D, 0, 0, 0, 19, 0, 0, 0],
        &[4, 0x1D, 0, 0, 0, 1, 10, 0, 0],
        &[4, 0x1D, 0, 0, 0, 1, 0, 5, 0],
        &[4, 0x1D, 0, 0, 0, 1, 0, 0, 2],
    ] {
        assert_eq!(
            t.pede(ruim).map_err(|e| format!("{e:?}"))?[4],
            1,
            "{ruim:?}"
        );
    }
    // The path of the old versions: V0111 light commands.
    t.cpu.grava8(0x8_0551, 11).map_err(|e| format!("{e:?}"))?;
    let l = Lighting {
        effect: 6,
        brightness: 5,
        speed: 3,
        rainbow: false,
        color: [255, 0, 0],
    };
    lighting::apply_via(t, &l).map_err(erro)?;
    assert_eq!([1, 2, 3, 9, 47].map(|i| config(t, i)), [6, 5, 1, 0, 0]);
    assert_eq!([6, 7, 8].map(|i| config(t, i)), [255, 0, 0]);
    // Keys of the 4 layers.
    for (camada, base) in [(0u8, -196i32), (1, 44), (2, 284), (3, 524)] {
        lighting::set_key(t, camada, 46, 0x1234).map_err(erro)?;
        let a = (0x8_0800 + base) as u32 + 92;
        assert_eq!(
            [t.cpu.le8(a).unwrap(), t.cpu.le8(a + 1).unwrap()],
            [0x12, 0x34]
        );
        lighting::set_key(t, camada, 46, 0x0004).map_err(erro)?;
    }
    println!("luzes e teclas: 20 ajustes, 85 cores e as 4 camadas conferidos na RAM; 7 pedidos inválidos recusados");
    Ok(())
}

/// Frames resembling real ones: flat background, a moving block and, in the last one, noise (a photo).
fn quadros() -> Vec<Vec<u8>> {
    let mut v: Vec<Vec<u8>> = (0..3)
        .map(|k| {
            (0..32400)
                .flat_map(|i| {
                    let (x, y) = (i % 240, i / 240);
                    let dentro = (60 + k * 9..110 + k * 9).contains(&x) && (40..90).contains(&y);
                    if dentro {
                        [0xD3, (x ^ y) as u8 & 7]
                    } else {
                        [0x10, 0x82]
                    }
                })
                .collect()
        })
        .collect();
    let mut s = 9;
    v.push((0..FRAME_BYTES).map(|_| sorteia(&mut s) as u8).collect());
    v
}

pub fn testa(cpu: &mut Cpu) -> Result<(), String> {
    let texto = |e: Parada| format!("{e:?}");
    let flash = cpu.flash.mem.clone();
    let quadros = quadros();
    let mut t = Teclado::novo(cpu).map_err(texto)?;
    let original = t.externa.clone();

    // Outside an upload, everything is refused except starting one.
    for sub in 0x11..=0x1B {
        assert_eq!(t.pede(&[4, sub, 1, 1]).map_err(texto)?[4], 1);
    }
    t.pede(&[4, 1, 2, 3, 2, 60, 0]).map_err(texto)?;
    assert!(t.anima().map_err(texto)?.is_some());

    for (nome, perdas) in [("rádio perfeito", 0), ("5% de perda em cada sentido", 50)] {
        t.externa.copy_from_slice(&original);
        (t.perdas, t.pedidos) = (perdas, 0);
        let posicoes = [0u8, 41, 42, 89];
        let lista: Vec<FrameWrite> = posicoes
            .iter()
            .zip(&quadros)
            .map(|(&index, q)| FrameWrite { index, pixels: q })
            .collect();
        let mut ultimo = 0.0;
        upload_frames(&mut t, &lista, |p| {
            assert!(p >= ultimo, "progresso voltou");
            ultimo = p;
        })
        .map_err(|e| e.to_string())?;
        assert_eq!(ultimo, 4.0);
        let mut certo = original.clone();
        for f in &lista {
            let a = USUARIO.start + usize::from(f.index) * 0x1_0000;
            certo[a..a + 0x1_0000].fill(0xFF);
            certo[a..a + FRAME_BYTES].copy_from_slice(f.pixels);
        }
        assert!(t.externa == certo, "{nome}: memória diferente do esperado");
        println!(
            "envio, {nome}: 4 quadros certos, os outros 86 e os do sistema intactos, {} pacotes",
            t.pedidos
        );
    }
    t.perdas = 0;
    assert!(t.anima().map_err(texto)?.is_some(), "a animação não voltou");

    copia_desenhos(&mut t)?;
    desenhos_do_sistema(&mut t)?;
    luzes_e_teclas(&mut t)?;

    // Invalid positions and chunks.
    t.pede(&[4, 0x10]).map_err(texto)?;
    let antes = t.externa.clone();
    let ram = |t: &mut Teclado| {
        (0..FRAME_BYTES as u32)
            .map(|i| t.cpu.le8(QUADRO + i))
            .collect::<Result<Vec<_>, _>>()
    };
    let quadro = ram(&mut t).map_err(texto)?;
    for ruim in [
        &[4, 0x13, 90][..],
        &[4, 0x13, 255],
        &[4, 0x15, 90, 0],
        &[4, 0x15, 0, 16],
        &[4, 0x16, 200],
        &[4, 0x11, 0x90, 0x7E, 0x40],       // pixel 32400
        &[4, 0x11, 0x8F, 0x7E, 0x81, 1, 2], // runs past the end
        &[4, 0x11, 5, 0, 0xC0, 6, 0],       // copies from before the start
        &[4, 0x11, 5, 0, 0xC0, 0, 0],
        &[4, 0x11, 0, 0, 0x3F, 0xFF, 0x7E], // literals larger than the packet
        &[4, 0x11, 0, 0, 0xBF, 0xFF, 0xFF],
        &[4, 0x19, 0, 15],
        &[4, 0x19, 250, 7],
        &[4, 0x19, 0, 0],
        &[4, 0x1A, 0xF1, 0x07], // runs past the end of the 8 MB
        &[4, 0x1A, 0xFF, 0xFF],
        &[4, 0x1B, 0x60, 0x09], // chunk 2400
        &[4, 0x1B, 0xFF, 0xFF],
    ] {
        assert_eq!(t.pede(ruim).map_err(texto)?[4], 1, "aceitou {ruim:02x?}");
    }
    assert!(t.externa == antes && ram(&mut t).map_err(texto)? == quadro);

    // Pure garbage packets: they may or may not be accepted, but never write outside the frame and palette.
    let mut s = 31337;
    let fora = |t: &mut Teclado| {
        [
            0x8_0000..0x8_0C00,
            0x9_2264..0x9_3000,
            0x9_3008..0x9_3100,
            0x9_3300..0x9_6000,
        ]
        .into_iter()
        .flatten()
        .map(|a| t.cpu.le8(a))
        .collect::<Result<Vec<_>, _>>()
    };
    let vizinhos = fora(&mut t).map_err(texto)?;
    for i in 0..20_000 {
        let mut p: Vec<u8> = (0..32).map(|_| sorteia(&mut s) as u8).collect();
        p[0] = 4;
        p[1] = [0x11, 0x18, 0x19][i % 3];
        if p[1] != 0x19 {
            p[3] &= 0x7F;
        }
        t.pede(&p).map_err(texto)?;
    }
    assert!(
        fora(&mut t).map_err(texto)? == vizinhos,
        "lixo escreveu fora do lugar"
    );

    // The computer vanishes midway: the screen freezes, and resumes after 10 s.
    t.passa_tempo(9);
    assert_eq!(t.anima().map_err(texto)?, None);
    t.passa_tempo(2);
    t.anima().map_err(texto)?;
    assert!(
        t.anima().map_err(texto)?.is_some(),
        "a tela não voltou sozinha"
    );
    assert_eq!(t.pede(&[4, 0x13, 0]).map_err(texto)?[4], 1);

    // The keyboard powers off at different points: only the frame in progress may come out corrupted.
    for corte in [3, 8, 30, 45, 60, 90] {
        t.externa.copy_from_slice(&original);
        (t.pedidos, t.desliga_em) = (0, Some(corte));
        let lista = [
            FrameWrite {
                index: 10,
                pixels: &quadros[0],
            },
            FrameWrite {
                index: 11,
                pixels: &quadros[3],
            },
        ];
        assert!(upload_frames(&mut t, &lista, |_| {}).is_err());
        let a = USUARIO.start + 10 * 0x1_0000;
        assert!(
            t.externa[..a] == original[..a]
                && t.externa[a + 0x2_0000..] == original[a + 0x2_0000..]
        );
        (t.desliga_em, t.ocupada, t.permitido) = (None, 0, false);
        t.cpu.grava8(DMA, 0).map_err(texto)?;
    }
    assert!(t.cpu.flash.mem == flash, "mexeu na flash do chip");
    println!("envio: 18 pedidos inválidos recusados, 20 mil pacotes de lixo contidos, tela volta sozinha, 6 quedas sem afetar os outros quadros");
    Ok(())
}

// ---- System images (v7): the procedure the app should follow, as a reference ----

/// Sends a request and waits for the response to that same request (bytes 0-3), retrying if it doesn't come.
fn pedido(t: &mut Teclado, p: &[u8]) -> Result<[u8; 32], String> {
    let mut q = [0u8; 32];
    q[..p.len()].copy_from_slice(p);
    for _ in 0..8 {
        ViaPort::write(t, &q).map_err(|e| e.to_string())?;
        if let Some(r) = ViaPort::read(t, Duration::from_millis(50)).map_err(|e| e.to_string())? {
            if r[..4] == q[..4] {
                return Ok(r.try_into().unwrap());
            }
        }
    }
    Err(format!("sem resposta a {:02x?}", &q[..4]))
}

/// Waits for the memory to become free (`04 14`) and makes the request; `2` (busy) makes it wait again.
fn quando_livre(t: &mut Teclado, p: &[u8]) -> Result<u8, String> {
    for _ in 0..1000 {
        if pedido(t, &[4, 0x14])?[4] == 0 {
            let r = pedido(t, p)?;
            if r[4] != 2 {
                return Ok(r[4]);
            }
        }
    }
    Err("memória sempre ocupada".into())
}

fn aceito(r: u8, o_que: &str) -> Result<(), String> {
    (r == 0).then_some(()).ok_or(format!("{o_que}: recusado ({r})"))
}

/// Puts 64,800 bytes into the keyboard's RAM (the same encoder used for frames).
fn carrega(t: &mut Teclado, dados: &[u8]) -> Result<(), String> {
    let e = gmk87_proto::frame_codec::encode(dados, None);
    if let Some(p) = &e.palette {
        for (i, cores) in p.chunks(14).enumerate() {
            let mut q = vec![4, 0x19, (i * 14) as u8, cores.len() as u8];
            cores.iter().for_each(|c| q.extend_from_slice(c));
            aceito(pedido(t, &q)?[4], "paleta")?;
        }
    }
    let sub = if e.palette.is_some() { 0x18 } else { 0x11 };
    for (inicio, ops) in &e.chunks {
        let mut q = vec![4, sub];
        q.extend_from_slice(&inicio.to_le_bytes());
        q.extend_from_slice(ops);
        aceito(pedido(t, &q)?[4], "pixels")?;
    }
    Ok(())
}

/// CRC32 (without final inversion) of the first `n` bytes of RAM, via `04 12` with a size.
fn soma_ram(t: &mut Teclado, n: u16) -> Result<u32, String> {
    let [a, b] = n.to_le_bytes();
    quando_livre(t, &[4, 0x12, a, b])?;
    let r = pedido(t, &[4, 0x12, a, b])?;
    aceito(r[4], "soma")?;
    Ok(u32::from_le_bytes([r[5], r[6], r[7], r[8]]))
}

/// Writes the 4 pages (256 KB) of system images and checks each one by re-reading it from memory.
fn grava_sistema(t: &mut Teclado, novo: &[u8]) -> Result<(), String> {
    use gmk87_proto::project_upload::checksum;
    const A: usize = 15 * 4096;
    assert_eq!(novo.len(), 0x4_0000);
    aceito(pedido(t, &[4, 0x10])?[4], "começar")?;
    for p in 0..4u8 {
        let pag = &novo[usize::from(p) * 0x1_0000..][..0x1_0000];
        // Chunks 0-14 fit together in RAM.
        carrega(t, &pag[..FRAME_BYTES])?;
        if soma_ram(t, A as u16)? != checksum(&pag[..A]) {
            return Err("RAM diferente".into());
        }
        aceito(quando_livre(t, &[4, 0x21, p, 0, 0, b'S', b'Y', b'S'])?, "apagar")?;
        for k in 0..15u8 {
            aceito(quando_livre(t, &[4, 0x22, p, k, k, b'S', b'Y', b'S'])?, "gravar")?;
        }
        // Chunk 15, from the start of RAM.
        let mut resto = pag[A..].to_vec();
        resto.resize(FRAME_BYTES, 0);
        carrega(t, &resto)?;
        if soma_ram(t, 4096)? != checksum(&pag[A..]) {
            return Err("RAM diferente (pedaço 15)".into());
        }
        aceito(quando_livre(t, &[4, 0x22, p, 15, 0, b'S', b'Y', b'S'])?, "gravar 15")?;
        // Verify by re-reading from memory: chunks 0-14 and then 15.
        for (pos, n, parte) in [(u16::from(p) * 16, A, &pag[..A]), (u16::from(p) * 16 + 15, 4096, &pag[A..])] {
            let [a, b] = pos.to_le_bytes();
            aceito(quando_livre(t, &[4, 0x1A, a, b])?, "reler")?;
            if soma_ram(t, n as u16)? != checksum(parte) {
                return Err(format!("página {p} gravada diferente"));
            }
        }
    }
    aceito(pedido(t, &[4, 0x17])?[4], "terminar")
}

fn desenhos_do_sistema(t: &mut Teclado) -> Result<(), String> {
    let texto = |e: Parada| format!("{e:?}");
    let original = t.externa.clone();
    let mut s = 777;
    let novo: Vec<u8> = (0..0x4_0000).map(|_| sorteia(&mut s) as u8).collect();
    // Without the test's permission, the simulated memory would refuse (panic on) any write to the system area.
    t.sistema = true;
    // Outside an upload, and with wrong requests, nothing happens.
    for ruim in [
        &[4, 0x21, 0, 0, 0, b'S', b'Y', b'S'][..],
        &[4, 0x22, 0, 0, 0, b'S', b'Y', b'S'],
    ] {
        assert_eq!(t.pede(ruim).map_err(texto)?[4], 1, "fora do envio: {ruim:02x?}");
    }
    t.pede(&[4, 0x10]).map_err(texto)?;
    for ruim in [
        &[4, 0x21, 4, 0, 0, b'S', b'Y', b'S'][..], // page 4 is the boot animation
        &[4, 0x21, 0, 0, 0, b'S', b'Y', b'X'],
        &[4, 0x21, 0],
        &[4, 0x22, 4, 0, 0, b'S', b'Y', b'S'],
        &[4, 0x22, 0, 16, 0, b'S', b'Y', b'S'],
        &[4, 0x22, 0, 0, 15, b'S', b'Y', b'S'], // 15 x 4 KB exceeds 64,800 bytes
        &[4, 0x22, 0, 0, 0, b'S', 0, b'S'],
        &[4, 0x12, 0x21, 0xFD], // sum of 64,801 bytes
    ] {
        assert_eq!(t.pede(ruim).map_err(texto)?[4], 1, "aceitou {ruim:02x?}");
    }
    t.pede(&[4, 0x17]).map_err(texto)?;
    assert!(t.externa == original, "pedido recusado mudou a memória");

    let mut total = 0;
    for (nome, perdas) in [("rádio perfeito", 0), ("5% de perda em cada sentido", 50)] {
        t.externa.copy_from_slice(&original);
        (t.perdas, t.pedidos, t.apagados) = (perdas, 0, 0);
        grava_sistema(t, &novo)?;
        if perdas == 0 {
            total = t.pedidos;
        }
        assert!(t.externa[..0x4_0000] == novo[..], "{nome}: desenhos diferentes");
        assert!(t.externa[0x4_0000..] == original[0x4_0000..], "{nome}: mexeu na abertura ou nos quadros");
        assert!(t.apagados >= 4); // with packet loss, an erase may be repeated (harmless: nothing written yet)
        println!("desenhos do sistema, {nome}: 256 KB gravados e conferidos, abertura e quadros intactos, {} pacotes", t.pedidos);
    }
    t.perdas = 0;

    // Power cuts at different points: only the page in progress may get corrupted, and repeating
    // the whole procedure fixes it.
    let mut cortes = 0;
    for corte in (5..total).step_by(total / 40) {
        t.externa.copy_from_slice(&original);
        (t.pedidos, t.desliga_em) = (0, Some(corte));
        assert!(grava_sistema(t, &novo).is_err());
        assert!(t.externa[0x4_0000..] == original[0x4_0000..], "corte {corte}: mexeu fora do sistema");
        let estragadas = (0..4)
            .filter(|&p| {
                let r = p * 0x1_0000..(p + 1) * 0x1_0000;
                t.externa[r.clone()] != original[r.clone()] && t.externa[r.clone()] != novo[r]
            })
            .count();
        assert!(estragadas <= 1, "corte {corte}: {estragadas} páginas pela metade");
        // Power back on: RAM is lost (no upload, no read, memory free).
        (t.desliga_em, t.ocupada, t.permitido, t.leitura) = (None, 0, false, None);
        t.cpu.grava8(DMA, 0).map_err(texto)?;
        for i in 0..8 {
            t.cpu.grava8(0x9_3000 + i, 0).map_err(texto)?;
        }
        t.pedidos = 0;
        grava_sistema(t, &novo)?;
        assert!(t.externa[..0x4_0000] == novo[..] && t.externa[0x4_0000..] == original[0x4_0000..]);
        cortes += 1;
    }
    t.externa.copy_from_slice(&original);
    t.sistema = false;
    println!("desenhos do sistema: 10 pedidos inválidos recusados; {cortes} cortes de energia, no máximo 1 página pela metade, e repetir conserta");
    Ok(())
}
