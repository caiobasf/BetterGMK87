//! Compara, byte a byte, o que a biblioteca envia com capturas reais do teclado.
//! As fixtures vêm de `gmk87-sniffed-reports/*.pcapng` (codedgar/gmk87-node, MIT).

use std::time::Duration;

use chrono::{NaiveDate, NaiveDateTime};
use gmk87_proto::mock::ScriptedTransport;
use gmk87_proto::{DisplayMode, Keyboard};

fn dt(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(y, mo, d)
        .unwrap()
        .and_hms_opt(h, mi, s)
        .unwrap()
}

fn keyboard(fixture: &str) -> Keyboard<ScriptedTransport> {
    Keyboard::new(ScriptedTransport::from_fixture(fixture).unwrap())
        .with_commit_delay(Duration::ZERO)
}

/// `timeSync.pcapng`: lê o estado e grava a hora (terça, 28/10/2025 14:24:57).
#[test]
fn time_sync_matches_capture() {
    let mut kb = keyboard(include_str!("fixtures/time_sync.txt"));

    let written = kb.sync_time(dt(2025, 10, 28, 14, 24, 57)).unwrap();

    assert_eq!(kb.transport().remaining(), 0, "sobrou pacote da captura");
    assert_eq!(written.datetime_display(), "28/10/2025 14:24:57");
}

/// Leitura com bloco de informações e config decodificados corretamente.
#[test]
fn read_state_decodes_capture() {
    let mut kb = keyboard(include_str!("fixtures/time_sync.txt"));

    let state = kb.read_state().unwrap();

    assert_eq!(state.info.vendor_id(), 0x320f);
    assert_eq!(state.info.product_id(), 0x5055);
    assert_eq!(&state.info.as_bytes()[..4], &[0xaa, 0x55, 0x00, 0x00]);
    // O teclado devolve 0xFF no ano.
    assert_eq!(state.config.datetime_display(), "28/10/20?? 16:22:21");
    assert_eq!(state.config.display_mode(), Some(DisplayMode::Clock));
    assert_eq!(kb.transport().remaining(), 3, "só a gravação deve sobrar");
}

/// `disconnect-connect-changetimeframe-upload.pcapng`: o app lê uma vez e grava duas
/// (primeiro só a hora; depois delay de 60 ms e hora nova).
#[test]
fn consecutive_config_writes_match_capture() {
    let mut kb = keyboard(include_str!("fixtures/config_writes.txt"));

    let mut config = kb.read_config().unwrap();
    assert_eq!(config.slot0_frames(), 1);
    assert_eq!(config.frame_delay_ms(), 0xffff);

    config.set_datetime(&dt(2025, 10, 28, 9, 26, 58));
    kb.write_config(&config).unwrap();

    config.set_frame_delay_ms(60).unwrap();
    config.set_datetime(&dt(2025, 10, 28, 9, 27, 5));
    kb.write_config(&config).unwrap();

    assert_eq!(kb.transport().remaining(), 0, "sobrou pacote da captura");
}

/// Um pacote diferente do capturado precisa ser detectado (garante que o replay compara mesmo).
#[test]
fn replay_rejects_divergent_packet() {
    let mut kb = keyboard(include_str!("fixtures/time_sync.txt"));

    // Hora diferente da capturada → o pacote 0x06 muda.
    let err = kb.sync_time(dt(2025, 10, 28, 14, 24, 58)).unwrap_err();

    assert!(
        err.to_string().contains("difere nos bytes [1, 43]"),
        "{err}"
    );
}
