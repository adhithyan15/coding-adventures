//! The I²C bus of a virtual board: the drivers' own modules run against a
//! part, and every way the bus can fail reads as it does on a board.

mod support;

use board_vm_drivers::emit::{module, UploadCap};
use board_vm_drivers::session::{BoardLink, LinkFailure, Value};
use board_vm_drivers::transaction::{BusTransaction, Bytes};
use board_vm_fake_peripherals::{
    Count, FaultKind, FaultPlan, FaultRule, I2cTarget, Part, Selector,
};
use board_vm_protocol::RUN_FLAG_KEEP_HANDLES_AFTER_RUN;
use board_vm_virtual::Profile;
use support::*;

/// A part with 256 registers: the first byte written is the register, and
/// reads and writes walk on from it.
struct Registers {
    at: u8,
    named: bool,
    held: [u8; 256],
}

impl I2cTarget for Registers {
    fn start(&mut self, _now_us: u64) {
        self.named = false;
    }

    fn write_byte(&mut self, _now_us: u64, byte: u8) -> bool {
        if self.named {
            self.held[usize::from(self.at)] = byte;
            self.at = self.at.wrapping_add(1);
        } else {
            self.at = byte;
            self.named = true;
        }
        true
    }

    fn read_byte(&mut self, _now_us: u64) -> u8 {
        let byte = self.held[usize::from(self.at)];
        self.at = self.at.wrapping_add(1);
        byte
    }

    fn power_cycle(&mut self, _now_us: u64) {
        self.held = [0; 256];
    }
}

const ADDRESS: u8 = 0x40;

/// A board with a `Registers` part on `bus`. The part is leaked: a virtual
/// board owns what is wired to it for as long as it lives.
fn wired(bus: u8, faults: FaultPlan) -> Client {
    let part = Box::leak(Box::new(Registers {
        at: 0,
        named: false,
        held: [0; 256],
    }));
    let mut uno = client(Profile::UnoR4Wifi);
    uno.board
        .bus()
        .attach(bus, ADDRESS, Part::Custom(part), faults)
        .unwrap();
    uno
}

fn compile(transaction: BusTransaction, bus: u8) -> Vec<u8> {
    module(&transaction, bus, ADDRESS, UploadCap::from_board(248, 256))
        .unwrap()
        .bytes
}

fn write_then_read(bus: u8) -> Vec<u8> {
    let transaction = BusTransaction::new()
        .write(&[0x10, 0xAB, 0xCD])
        .unwrap()
        .read(&[0x10], 2)
        .unwrap();
    compile(transaction, bus)
}

fn refused(result: Result<impl std::fmt::Debug, LinkFailure>) -> u16 {
    match result {
        Err(LinkFailure::Board { code, .. }) => code,
        other => panic!("not a refusal: {other:?}"),
    }
}

fn once(kind: FaultKind) -> FaultPlan {
    FaultPlan::new().with(FaultRule::once(Selector::Any, 0, kind))
}

#[test]
fn a_transaction_returns_what_the_part_holds() {
    let mut uno = wired(0, FaultPlan::new());
    let reply = uno.play(&write_then_read(0), false).unwrap();
    assert_eq!(
        reply.value,
        Value::Bytes(Bytes::new(&[0xAB, 0xCD]).unwrap())
    );

    // A one-byte write and a plain read.
    let transaction = BusTransaction::new()
        .write(&[0x11])
        .unwrap()
        .read(&[], 1)
        .unwrap();
    let reply = uno.play(&compile(transaction, 0), false).unwrap();
    assert_eq!(reply.value, Value::Bytes(Bytes::new(&[0xCD]).unwrap()));
}

/// The firmware reports every failed `Wire` call as `unsupported_mode`.
#[test]
fn a_nack_is_an_invalid_program_and_the_board_goes_on() {
    let mut uno = wired(0, once(FaultKind::AddressNack));
    assert_eq!(refused(uno.play(&write_then_read(0), false)), 0x0200);
    assert!(uno.play(&write_then_read(0), false).is_ok());

    // Nothing at the address at all.
    let mut empty = client(Profile::UnoR4Wifi);
    assert_eq!(refused(empty.play(&write_then_read(0), false)), 0x0200);
}

#[test]
fn the_qwiic_bus_is_a_bus_of_its_own() {
    let mut uno = wired(1, once(FaultKind::AddressNack));
    // A part on Wire1 does not answer on Wire.
    assert_eq!(refused(uno.play(&write_then_read(0), false)), 0x0200);
    assert_eq!(refused(uno.play(&write_then_read(1), false)), 0x0200);
    // The injected NACK is spent and the bus goes on.
    let reply = uno.play(&write_then_read(1), false).unwrap();
    assert_eq!(
        reply.value,
        Value::Bytes(Bytes::new(&[0xAB, 0xCD]).unwrap())
    );
}

#[test]
fn a_stuck_bus_hangs_the_board_for_good() {
    let stuck = FaultPlan::new().with(FaultRule {
        select: Selector::Any,
        from: 0,
        count: Count::Forever,
        kind: FaultKind::StuckBus {
            release_after_pulses: None,
        },
    });
    let mut uno = wired(0, stuck);
    // Drive the pin from a program that keeps it, then run the transaction
    // over it without the reset that would release it.
    uno.upload(&write_then_read(0)).unwrap();
    assert_eq!(uno.run_with(RUN_FLAG_KEEP_HANDLES_AFTER_RUN, 100), None);
    assert!(uno.board.is_hung());
    assert_eq!(uno.hello(), None);
    assert_eq!(uno.reset_vm(), Err(LinkFailure::Transport));
    // Restarting the board does not free the bus.
    uno.board.restart();
    assert!(uno.hello().is_some());
    assert_eq!(
        uno.play(&write_then_read(0), false),
        Err(LinkFailure::Transport)
    );
}
