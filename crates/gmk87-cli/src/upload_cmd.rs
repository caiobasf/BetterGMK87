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
    /// Image or GIF for slot 0.
    #[arg(long)]
    slot0: Option<PathBuf>,

    /// Image or GIF for slot 1.
    #[arg(long)]
    slot1: Option<PathBuf>,

    /// Delay between frames in ms (minimum 60). Default: the GIF's, or 100.
    #[arg(long)]
    delay: Option<u16>,

    /// Screen fit: cover (fills and crops), contain (black bars) or stretch.
    #[arg(long, default_value = "cover", value_parser = parse_fit)]
    fit: Fit,

    /// What to show when done: clock, slot0 or slot1. Default: the first slot uploaded.
    #[arg(long, value_parser = crate::parse_mode)]
    show: Option<DisplayMode>,

    /// If over 90 frames, evenly drops frames instead of refusing.
    #[arg(long)]
    fit_frames: bool,

    /// Only saves the converted frames as PNG in this folder; uploads nothing.
    #[arg(long, value_name = "FOLDER")]
    preview: Option<PathBuf>,

    /// Does not ask for confirmation.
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
        .with_context(|| format!("failed to load {}", path.display()))
}

/// Loads and validates everything. Returns `None` if it is preview-only.
pub fn prepare(args: &UploadArgs) -> Result<Option<Prepared>> {
    if args.slot0.is_none() && args.slot1.is_none() {
        bail!("pass --slot0 and/or --slot1");
    }

    let count = |p: &Option<PathBuf>| -> Result<usize> {
        p.as_deref().map_or(Ok(1), |p| {
            count_frames(p).with_context(|| format!("failed to read {}", p.display()))
        })
    };
    let (c0, c1) = (count(&args.slot0)?, count(&args.slot1)?);
    let (b0, b1) = if c0 + c1 > MAX_TOTAL_FRAMES {
        if !args.fit_frames {
            bail!(
                "{} frames in total (slot 0: {c0}, slot 1: {c1}); the maximum is {MAX_TOTAL_FRAMES}. \
                 Use --fit-frames to reduce automatically.",
                c0 + c1
            );
        }
        let b = split_frame_budget(c0, c1);
        println!(
            "Reducing frames: slot 0 {c0} -> {}, slot 1 {c1} -> {}",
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
        Some(d) if d < MIN_FRAME_DELAY_MS => bail!("minimum delay is {MIN_FRAME_DELAY_MS} ms"),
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
            "{name}: {} ({} frame{})",
            p.display(),
            a.len(),
            if a.len() == 1 { "" } else { "s" }
        ),
        None => println!("{name}: empty (1 black frame)"),
    };
    describe("Slot 0", &args.slot0, &slot0);
    describe("Slot 1", &args.slot1, &slot1);
    println!("Delay: {delay_ms} ms   Fit: {}   Show: {show}", args.fit);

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
    std::fs::create_dir_all(dir).with_context(|| format!("failed to create {}", dir.display()))?;
    for (slot, anim) in [(0, slot0), (1, slot1)] {
        for (i, frame) in anim.frames().iter().enumerate() {
            let path = dir.join(format!("slot{slot}_{i:03}.png"));
            frame
                .save(&path)
                .with_context(|| format!("failed to save {}", path.display()))?;
        }
    }
    println!(
        "Preview saved to {} ({} files). Nothing was uploaded.",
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
        bail!("the upload erases the images in both slots; use --yes to confirm without asking");
    }
    print!("The upload erases the current images in BOTH slots. Continue? [y/N] ");
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().lock().read_line(&mut answer)?;
    if !matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
        bail!("cancelled");
    }
    Ok(())
}

pub fn execute<T: Transport>(kb: &mut Keyboard<T>, p: &Prepared) -> Result<()> {
    let total_frames = p.slot0.len() + p.slot1.len();
    let packets = packet_count(total_frames * FRAME_BYTES);
    println!("Uploading {total_frames} frames ({packets} packets)...");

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
            eprint!("\r  {pct:3}%  {elapsed:5.1} s  (~{eta:.0} s left)   ");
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
    let config = result.context("upload failed")?;

    let secs = started.elapsed().as_secs_f32();
    tracing::info!(total_frames, packets, secs, "upload finished");
    println!(
        "Done in {secs:.1} s. Screen: {}, delay {} ms, frames {} + {}.",
        p.show,
        config.frame_delay_ms(),
        config.slot0_frames(),
        config.slot1_frames()
    );
    Ok(())
}
