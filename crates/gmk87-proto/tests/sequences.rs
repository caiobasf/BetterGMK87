//! Sequências de comandos e tratamento de ACK, com transportes falsos.

use std::cell::RefCell;
use std::time::Duration;

use chrono::{NaiveDate, NaiveDateTime};
use gmk87_proto::mock::{SimulatedKeyboard, CAPTURED_CONFIG};
use gmk87_proto::{Command, DisplayMode, Error, Keyboard, Packet, Transport};

fn now() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 12, 8)
        .unwrap()
        .and_hms_opt(10, 31, 7)
        .unwrap()
}

fn sim() -> Keyboard<SimulatedKeyboard> {
    Keyboard::new(SimulatedKeyboard::default()).with_commit_delay(Duration::ZERO)
}

const READ_SEQUENCE: [u8; 25] = [
    0x01, // init
    0x03, 0x03, 0x03, 0x03, 0x03, 0x03, 0x03, 0x03, 0x03, 0x03, // info ×10
    0x02, // commit
    0x05, 0x05, 0x05, 0x05, 0x05, 0x05, 0x05, 0x05, 0x05, 0x05, 0x05, 0x05,
    0x05, // config ×13
];

#[test]
fn set_display_mode_reads_then_writes() {
    let mut kb = sim();

    kb.set_display_mode(DisplayMode::Slot1, now()).unwrap();

    let mut expected = READ_SEQUENCE.to_vec();
    expected.extend([0x01, 0x06, 0x02]);
    assert_eq!(kb.transport().commands(), expected);
}

#[test]
fn set_display_mode_preserves_everything_else() {
    let mut kb = sim();

    kb.set_display_mode(DisplayMode::Clock, now()).unwrap();

    let after = kb.transport().config;
    assert_eq!(after[33], 0, "modo da tela");
    assert_eq!(
        &after[35..42],
        &[0x07, 0x31, 0x10, 0x02, 0x08, 0x12, 0x26],
        "hora"
    );
    for i in (0..48).filter(|i| *i != 33 && !(35..42).contains(i)) {
        assert_eq!(after[i], CAPTURED_CONFIG[i], "byte {i} mudou");
    }
}

#[test]
fn never_sends_forbidden_commands() {
    let mut kb = sim();

    kb.read_state().unwrap();
    kb.sync_time(now()).unwrap();
    kb.set_display_mode(DisplayMode::Slot0, now()).unwrap();

    let cmds = kb.transport().commands();
    assert!(!cmds.contains(&0x00), "0x00 nunca pode ser enviado");
    assert!(
        !cmds.contains(&Command::BeginUpload.code()),
        "0x23 só na sessão de envio"
    );
}

/// Transporte que registra escritas e devolve respostas pré-definidas.
struct Fake {
    writes: RefCell<Vec<Packet>>,
    replies: Vec<Option<Vec<u8>>>,
}

impl Transport for Fake {
    fn write(&mut self, packet: &Packet) -> gmk87_proto::Result<()> {
        self.writes.borrow_mut().push(*packet);
        Ok(())
    }

    fn read(&mut self, _timeout: Duration) -> gmk87_proto::Result<Option<Vec<u8>>> {
        Ok(if self.replies.is_empty() {
            None
        } else {
            self.replies.remove(0)
        })
    }
}

#[test]
fn missing_ack_is_an_error_without_retry() {
    let mut kb = Keyboard::new(Fake {
        writes: RefCell::new(Vec::new()),
        replies: vec![],
    });

    let err = kb.send(Command::Init, 0, &[]).unwrap_err();

    assert!(matches!(err, Error::Timeout { command: 0x01, .. }), "{err}");
    assert_eq!(kb.transport().writes.borrow().len(), 1, "não pode reenviar");
}

#[test]
fn stale_responses_are_skipped() {
    let mut kb = Keyboard::new(Fake {
        writes: RefCell::new(Vec::new()),
        replies: vec![
            // resposta atrasada de uma leitura anterior (pos 0x00)
            Some(vec![0x04, 0x09, 0x00, 0x05, 0x00, 0x00, 0x09, 0x00]),
            // relatório de outra coisa
            Some(vec![0x01, 0x00, 0x00]),
            // ACK certo para pos 0x04
            Some(vec![0x04, 0x0d, 0x00, 0x05, 0x00, 0x00, 0xf8, 0xff]),
        ],
    });

    let data = kb.send(Command::ReadConfig, 0x04, &[0; 4]).unwrap();

    assert_eq!(data, [0x00, 0x00, 0xf8, 0xff]);
}
