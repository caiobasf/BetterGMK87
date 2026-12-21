//! How many packets each frame from a folder of PNGs would cost over 2.4G (6 ms per packet).
//! usage: cargo run --release -p gmk87-proto --example measure_compression FOLDER
use gmk87_proto::{frame_codec, image::encode_frame, Animation, LoadOptions};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::args()
        .nth(1)
        .ok_or("usage: measure_compression FOLDER")?;
    let mut files: Vec<_> = std::fs::read_dir(dir)?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "png"))
        .collect();
    files.sort();
    let mut previous: Option<Vec<u8>> = None;
    let mut groups: Vec<(String, usize, usize, usize)> = Vec::new();
    for f in files {
        let name = f
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let group = name.split('_').next().unwrap_or("").to_string();
        let frame = encode_frame(&Animation::load(&f, LoadOptions::default())?.frames()[0]);
        let frame = frame[..frame_codec::FRAME_BYTES].to_vec();
        let e = frame_codec::encode(&frame, previous.as_deref());
        let n = e.packets();
        if groups.last().is_none_or(|g| g.0 != group) {
            groups.push((group, 0, 0, 0));
        }
        let g = groups.last_mut().unwrap();
        (g.1, g.2, g.3) = (g.1 + 1, g.2 + n, g.3.max(n));
        previous = Some(frame);
    }
    for (g, frames, total, max) in groups {
        println!(
            "{g}: {frames} frames, {total} packets ({:.1} s), average {}, worst {max}",
            total as f32 * 0.006,
            total / frames
        );
    }
    Ok(())
}
