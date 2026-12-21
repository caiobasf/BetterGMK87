//! Image upload compared against real captures.

use std::time::Duration;

use chrono::{NaiveDate, NaiveDateTime};
use gmk87_proto::image::{encode_frame, FRAME_BYTES, PIXEL_BYTES};
use gmk87_proto::mock::{parse_fixture, ScriptedTransport, SimulatedKeyboard, CAPTURED_CONFIG};
use gmk87_proto::packet::{build_packet, checksum};
use gmk87_proto::{Animation, Command, Config, DisplayMode, Keyboard, Progress, UploadRequest};
use image::{Rgb, RgbImage};

const UPLOAD: &str = include_str!("fixtures/upload.txt");

fn now() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 12, 8)
        .unwrap()
        .and_hms_opt(11, 0, 0)
        .unwrap()
}

/// Image bytes sent in the capture, in order.
fn captured_image_data() -> Vec<u8> {
    let mut data = Vec::new();
    for ex in parse_fixture(UPLOAD).unwrap() {
        if ex.out[3] == Command::FrameData.code() {
            data.extend_from_slice(&ex.out[8..8 + usize::from(ex.out[4])]);
        }
    }
    data
}

/// `gmk87sniffed.pcapng`: a 2-frame upload by the official app, packet by packet.
#[test]
fn upload_session_matches_capture() {
    let data = captured_image_data();
    assert_eq!(data.len(), 2 * FRAME_BYTES);

    // In the last packet (32 image bytes), the official app sends memory garbage after the
    // data; we send zeros. Only there is the expected value normalized (zeros + checksum redone).
    let mut script = parse_fixture(UPLOAD).unwrap();
    let mut normalized = 0;
    for ex in &mut script {
        let len = usize::from(ex.out[4]);
        if ex.out[3] == Command::FrameData.code() && len < 56 {
            ex.out[8 + len..].fill(0);
            let sum = checksum(&ex.out);
            ex.out[1..3].copy_from_slice(&sum.to_le_bytes());
            if let Some(resp) = &mut ex.response {
                resp[1..3].copy_from_slice(&sum.to_le_bytes());
            }
            normalized += 1;
        }
    }
    assert_eq!(normalized, 1, "only the last packet may be short");

    let mut kb = Keyboard::new(ScriptedTransport::new(script)).with_commit_delay(Duration::ZERO);
    let mut last = None;
    kb.upload_raw(&Config::from_bytes(CAPTURED_CONFIG), &data, |p| {
        last = Some(p)
    })
    .unwrap();

    assert_eq!(
        kb.transport().remaining(),
        0,
        "a packet from the capture was left over"
    );
    assert_eq!(
        last,
        Some(Progress {
            sent: data.len(),
            total: data.len()
        })
    );
}

/// In the capture, frame 0 is all white and frame 1 all black. The padding after the
/// pixels is memory garbage from the official app; we send zeros.
#[test]
fn solid_frames_encode_like_capture() {
    let data = captured_image_data();
    let white = encode_frame(&RgbImage::from_pixel(240, 135, Rgb([255, 255, 255])));
    let black = encode_frame(&RgbImage::from_pixel(240, 135, Rgb([0, 0, 0])));
    assert_eq!(&white[..PIXEL_BYTES], &data[..PIXEL_BYTES]);
    assert_eq!(
        &black[..PIXEL_BYTES],
        &data[FRAME_BYTES..FRAME_BYTES + PIXEL_BYTES]
    );
}

/// `PicGen` image (ikkentim/gmk87-usb-reverse): each pixel stores its own coordinate.
/// The expected packets come from `sniffed-reports.txt`.
#[test]
fn coordinate_image_matches_sniffed_packets() {
    let img = RgbImage::from_fn(240, 135, |x, y| {
        let position = (y << 8) | x;
        let r = ((position >> 10) & 0b11111) << 3;
        let g = ((position >> 5) & 0b11111) << 3;
        let b = (position & 0b11111) << 3;
        Rgb([r as u8, g as u8, b as u8])
    });
    let frame = encode_frame(&img);

    let captured = [
        "04d30121380000000000000100020003000400050006000700080009000a000b000c000d000e000f0010001100120013001400150016001700180019001a001b",
        "041b082138380000001c001d001e001f0040004100420043004400450046004700480049004a004b004c004d004e004f00500051005200530054005500560057",
        "04630e213870000000580059005a005b005c005d005e005f0080008100820083008400850086008700880089008a008b008c008d008e008f0090009100920093",
        "04ab142138a80000009400950096009700980099009a009b009c009d009e009f00c000c100c200c300c400c500c600c700c800c900ca00cb00cc00cd00ce00cf",
        "04ff0e2138e0000000d000d100d200d300d400d500d600d700d800d900da00db00dc00dd00de00df0100010101020103010401050106010701080109010a010b",
        "04591d213888a200ad44ad45ad46ad47ad48ad49ad4aad4bad4cad4dad4ead4fad50ad51ad52ad53ad54ad55ad56ad57ad58ad59ad5aad5bad5cad5dad5ead5f",
        "0421242138c0a200ad80ad81ad82ad83ad84ad85ad86ad87ad88ad89ad8aad8bad8cad8dad8ead8fad90ad91ad92ad93ad94ad95ad96ad97ad98ad99ad9aad9b",
        "04f1232138f8a200ad9cad9dad9ead9fadc0adc1adc2adc3adc4adc5adc6adc7adc8adc9adcaadcbadccadcdadceadcfae00ae01ae02ae03ae04ae05ae06ae07",
    ];

    for hex in captured {
        let hex: String = hex.split_whitespace().collect();
        let expected: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect();
        assert_eq!(expected.len(), 64, "vetor mal copiado: {hex}");
        let pos = u32::from_le_bytes([expected[5], expected[6], expected[7], 0]);
        let p = pos as usize;
        let packet = build_packet(Command::FrameData, pos, &frame[p..p + 56]).unwrap();
        assert_eq!(packet.to_vec(), expected, "packet at position 0x{pos:06x}");
    }
}

#[test]
fn full_upload_sequence_on_simulator() {
    let slot0 = Animation::solid([255, 0, 0]);
    let slot1 = Animation::solid([0, 0, 255]);
    let mut kb = Keyboard::new(SimulatedKeyboard::default()).with_commit_delay(Duration::ZERO);

    let config = kb
        .upload(
            &UploadRequest {
                slot0: &slot0,
                slot1: &slot1,
                delay_ms: 150,
                show: DisplayMode::Slot0,
            },
            now(),
            |_| {},
        )
        .unwrap();

    let sim = kb.transport();
    let cmds = sim.commands();
    // read (25) + 01 01 06 02 23 + 21×2341 + 02
    assert_eq!(cmds.len(), 25 + 5 + 2341 + 1);
    assert_eq!(&cmds[25..30], &[0x01, 0x01, 0x06, 0x02, 0x23]);
    assert!(cmds[30..30 + 2341].iter().all(|&c| c == 0x21));
    assert_eq!(cmds.last(), Some(&0x02));
    assert_eq!(cmds.iter().filter(|&&c| c == 0x23).count(), 1);

    // Contiguous positions, 56 bytes per packet, the last with 32.
    let data: Vec<_> = sim.history.iter().filter(|h| h.0 == 0x21).collect();
    for (i, &&(_, pos, len)) in data.iter().enumerate() {
        assert_eq!(pos as usize, i * 56);
        assert_eq!(len, if i == 2340 { 32 } else { 56 });
    }

    assert_eq!(config.slot0_frames(), 1);
    assert_eq!(config.slot1_frames(), 1);
    assert_eq!(config.frame_delay_ms(), 150);
    assert_eq!(config.display_mode(), Some(DisplayMode::Slot0));
    assert_eq!(
        &sim.config,
        config.as_bytes(),
        "config written to the keyboard"
    );
    // Lighting preserved.
    assert_eq!(&sim.config[..33], &CAPTURED_CONFIG[..33]);
}

#[test]
fn rejects_buffer_that_does_not_match_config() {
    let mut kb = Keyboard::new(SimulatedKeyboard::default()).with_commit_delay(Duration::ZERO);
    let err = kb
        .upload_raw(&Config::from_bytes(CAPTURED_CONFIG), &[0; 100], |_| {})
        .unwrap_err();
    assert!(err.to_string().contains("does not match"), "{err}");
    assert!(kb.transport().history.is_empty(), "nothing may be sent");
}
