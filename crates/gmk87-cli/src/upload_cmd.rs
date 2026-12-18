//! `gmk87 upload`: prepares the images before opening the keyboard and uploads with a progress bar.

use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{bail, Context, Result};
use chrono::Local;
use clap::Args;
use gmk87_proto::image::{count_frames, suggested_delay_ms, FRAME_BYTES};
use gmk87_proto::upload::{build_upload_buffer, packet_count, split_frame_budget};
use gmk87_proto::{
    Animation, DisplayMode, Fit, Keyboard, LoadOptions, Progress, Transport, UploadRequest,
    DEFAULT_FRAME_DELAY_MS, MAX_TOTAL_FRAMES, MIN_FRAME_DELAY_MS,
};

#[derive(Args)]
pub struct UploadArgs {
    /// Imagem ou GIF do slot 0.
    #[arg(long)]
    slot0: Option<PathBuf>,

    /// Imagem ou GIF do slot 1.
    #[arg(long)]
    slot1: Option<PathBuf>,

    /// Delay entre quadros em ms (mínimo 60). Padrão: o do GIF, ou 100.
    #[arg(long)]
    delay: Option<u16>,

    /// Encaixe na tela: cover (preenche e corta), contain (faixas pretas) ou stretch.
    #[arg(long, default_value = "cover", value_parser = parse_fit)]
    fit: Fit,

    /// O que mostrar ao terminar: clock, slot0 ou slot1. Padrão: o primeiro slot enviado.
    #[arg(long, value_parser = crate::parse_mode)]
    show: Option<DisplayMode>,

    /// Se passar de 90 quadros, reduz os quadros (espaçados por igual) em vez de recusar.
    #[arg(long)]
    fit_frames: bool,

    /// Só salva os quadros convertidos como PNG nesta pasta; não envia nada.
    #[arg(long, value_name = "PASTA")]
    preview: Option<PathBuf>,

    /// Não pede confirmação.
    #[arg(short, long)]
    yes: bool,
}

fn parse_fit(s: &str) -> std::result::Result<Fit, String> {
    s.parse().map_err(|e: gmk87_proto::Error| e.to_string())
}

/// Images ready to upload.
pub struct Prepared {
    slot0: Animation,
    slot1: Animation,
    delay_ms: u16,
    show: DisplayMode,
}

fn load(path: &Path, fit: Fit, max_frames: Option<usize>) -> Result<Animation> {
    Animation::load(path, LoadOptions { fit, max_frames })
        .with_context(|| format!("falha ao carregar {}", path.display()))
}

/// Loads and validates everything. Returns `None` if it is preview-only.
pub fn prepare(args: &UploadArgs) -> Result<Option<Prepared>> {
    if args.slot0.is_none() && args.slot1.is_none() {
        bail!("informe --slot0 e/ou --slot1");
    }

    let count = |p: &Option<PathBuf>| -> Result<usize> {
        p.as_deref().map_or(Ok(1), |p| {
            count_frames(p).with_context(|| format!("falha ao ler {}", p.display()))
        })
    };
    let (c0, c1) = (count(&args.slot0)?, count(&args.slot1)?);
    let (b0, b1) = if c0 + c1 > MAX_TOTAL_FRAMES {
        if !args.fit_frames {
            bail!(
                "{} quadros no total (slot 0: {c0}, slot 1: {c1}); o máximo é {MAX_TOTAL_FRAMES}. \
                 Use --fit-frames para reduzir automaticamente.",
                c0 + c1
            );
        }
        let b = split_frame_budget(c0, c1);
        println!(
            "Reduzindo quadros: slot 0 {c0} → {}, slot 1 {c1} → {}",
            b.0, b.1
        );
        b
    } else {
        (c0, c1)
    };

    let empty = || Animation::solid([0, 0, 0]);
    let slot0 = match &args.slot0 {
        Some(p) => load(p, args.fit, Some(b0))?,
        None => empty(),
    };
    let slot1 = match &args.slot1 {
        Some(p) => load(p, args.fit, Some(b1))?,
        None => empty(),
    };
    // Check the limit before opening the keyboard.
    build_upload_buffer(&slot0, &slot1)?;

    let delay_ms = match args.delay {
        Some(d) if d < MIN_FRAME_DELAY_MS => bail!("delay mínimo é {MIN_FRAME_DELAY_MS} ms"),
        Some(d) => d,
        None => suggested_delay_ms(&[&slot0, &slot1]).unwrap_or(DEFAULT_FRAME_DELAY_MS),
    };
    let show = args.show.unwrap_or(if args.slot0.is_some() {
        DisplayMode::Slot0
    } else {
        DisplayMode::Slot1
    });

    let describe = |name: &str, path: &Option<PathBuf>, a: &Animation| match path {
        Some(p) => println!(
            "{name}: {} ({} quadro{})",
            p.display(),
            a.len(),
            if a.len() == 1 { "" } else { "s" }
        ),
        None => println!("{name}: vazio (1 quadro preto)"),
    };
    describe("Slot 0", &args.slot0, &slot0);
    describe("Slot 1", &args.slot1, &slot1);
    println!(
        "Delay: {delay_ms} ms   Ajuste: {}   Mostrar: {show}",
        args.fit
    );

    if let Some(dir) = &args.preview {
        save_preview(dir, &slot0, &slot1)?;
        return Ok(None);
    }

    Ok(Some(Prepared {
        slot0,
        slot1,
        delay_ms,
        show,
    }))
}

fn save_preview(dir: &Path, slot0: &Animation, slot1: &Animation) -> Result<()> {
    std::fs::create_dir_all(dir).with_context(|| format!("falha ao criar {}", dir.display()))?;
    for (slot, anim) in [(0, slot0), (1, slot1)] {
        for (i, frame) in anim.frames().iter().enumerate() {
            let path = dir.join(format!("slot{slot}_{i:03}.png"));
            frame
                .save(&path)
                .with_context(|| format!("falha ao salvar {}", path.display()))?;
        }
    }
    println!(
        "Prévia salva em {} ({} arquivos). Nada foi enviado.",
        dir.display(),
        slot0.len() + slot1.len()
    );
    Ok(())
}

/// Asks for confirmation, because the upload erases what is in both slots.
pub fn confirm(args: &UploadArgs) -> Result<()> {
    if args.yes {
        return Ok(());
    }
    if !std::io::stdin().is_terminal() {
        bail!("o envio apaga as imagens dos dois slots; use --yes para confirmar sem perguntar");
    }
    print!("O envio apaga as imagens atuais dos DOIS slots. Continuar? [s/N] ");
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().lock().read_line(&mut answer)?;
    if !matches!(
        answer.trim().to_lowercase().as_str(),
        "s" | "sim" | "y" | "yes"
    ) {
        bail!("cancelado");
    }
    Ok(())
}

pub fn execute<T: Transport>(kb: &mut Keyboard<T>, p: &Prepared) -> Result<()> {
    let total_frames = p.slot0.len() + p.slot1.len();
    let packets = packet_count(total_frames * FRAME_BYTES);
    println!("Enviando {total_frames} quadros ({packets} pacotes)…");

    let started = Instant::now();
    let mut last_pct = usize::MAX;
    let mut on_progress = |pr: Progress| {
        let pct = pr.sent * 100 / pr.total.max(1);
        if pct != last_pct {
            last_pct = pct;
            let elapsed = started.elapsed().as_secs_f32();
            let eta = if pr.sent > 0 {
                elapsed * (pr.total - pr.sent) as f32 / pr.sent as f32
            } else {
                0.0
            };
            eprint!("\r  {pct:3}%  {elapsed:5.1} s  (faltam ~{eta:.0} s)   ");
        }
    };

    let request = UploadRequest {
        slot0: &p.slot0,
        slot1: &p.slot1,
        delay_ms: p.delay_ms,
        show: p.show,
    };
    let result = kb.upload(&request, Local::now().naive_local(), &mut on_progress);
    eprintln!();
    let config = result.context("falha no envio")?;

    let secs = started.elapsed().as_secs_f32();
    tracing::info!(total_frames, packets, secs, "envio concluído");
    println!(
        "Pronto em {secs:.1} s. Tela: {}, delay {} ms, quadros {} + {}.",
        p.show,
        config.frame_delay_ms(),
        config.slot0_frames(),
        config.slot1_frames()
    );
    Ok(())
}
