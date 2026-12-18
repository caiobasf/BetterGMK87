//! Writes images to consecutive frames of the keyboard with the project firmware and times it.
//! usage: cargo run --release -p gmk87-proto --example envia_quadro PRIMEIRO_QUADRO IMAGEM...
//! Uses the cable if present; otherwise, the 2.4G receiver.
use std::time::Instant;

use gmk87_proto::project_upload::{upload_frames, FrameWrite};
use gmk87_proto::{
    frame_codec::FRAME_BYTES, image::encode_frame, open_project, project, Animation, LoadOptions,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let first: u8 = args.next().ok_or("falta o quadro")?.parse()?;
    let frames = args
        .map(|a| {
            let mut data =
                encode_frame(&Animation::load(a.as_ref(), LoadOptions::default())?.frames()[0]);
            data.truncate(FRAME_BYTES);
            Ok(data)
        })
        .collect::<gmk87_proto::Result<Vec<_>>>()?;
    let mut port = open_project(false).or_else(|_| open_project(true))?;
    let info = project::identify(&mut port)?;
    println!(
        "firmware v{}, sem fio: {}, aceita envio: {}",
        info.version, info.wireless, info.can_upload
    );
    if !info.can_upload {
        return Err("este firmware não aceita envio".into());
    }
    let writes: Vec<_> = (first..)
        .zip(&frames)
        .map(|(index, pixels)| FrameWrite { index, pixels })
        .collect();
    let start = Instant::now();
    let mut last = 0;
    upload_frames(&mut port, &writes, |p| {
        if p as usize > last {
            last = p as usize;
            println!(
                "{last} quadro(s) conferido(s) em {:.1} s",
                start.elapsed().as_secs_f32()
            );
        }
    })?;
    println!("pronto em {:.1} s", start.elapsed().as_secs_f32());
    Ok(())
}
