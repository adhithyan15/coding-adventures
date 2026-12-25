//! NIB00 N18 in the reference interpreter: the port built-ins, their refusals
//! (the same rows as `nib-type-checker/tests/ports.rs`) and the event log `P`.

mod common;
use common::body;
use nib_semantics::{check, run_with_ports, Outcome, PortEvent, DEFAULT_FUEL, MAX_PORT_EVENTS};

fn log_of(src: &str) -> Vec<PortEvent> {
    let program = check(src).unwrap_or_else(|r| panic!("{src}: {r}"));
    let (outcome, log) = run_with_ports(&program, DEFAULT_FUEL);
    assert!(matches!(outcome, Outcome::Finished { .. }), "{src}");
    log
}

fn rom(port: u8, value: u8) -> PortEvent {
    PortEvent::RomWrite { port, value }
}

#[test]
fn each_misuse_has_its_id() {
    for (src, id) in [
        ("port_write(16, 1);", "E29-port-selector"),
        ("let x: u4 = port_read(16);", "E29-port-selector"),
        ("ram_port_write(4, 1);", "E29-port-selector"),
        ("let p: u4 = 0; port_write(p, 1);", "E29-port-selector"),
        ("port_write(1 + 1, 1);", "E29-port-selector"),
        ("port_write(~0, 1);", "E29-port-selector"),
        ("port_write(port_read(0), 1);", "E29-port-selector"),
        ("port_write(99999999999999999999, 1);", "E29-port-selector"),
        ("port_write(0);", "E07-arity"),
        ("port_write(0, 1, 2);", "E07-arity"),
        ("let x: u4 = port_read();", "E07-arity"),
        ("port_write(0, 16);", "E01-literal-range"),
        ("let b: u8 = 1; port_write(0, b);", "E08-arg-type"),
        ("let x: u8 = port_read(0);", "E02-type-mismatch"),
        ("let x: u4 = port_write(0, 1);", "E23-void-value"),
        ("(ram_port_write(0, 1));", "E23-void-value"),
        ("let port_read: u4 = 0;", "E12-duplicate-local"),
        ("return port_write;", "E09-unknown-name"),
        ("for i: u4 in 0..port_read(0) { }", "E18-for-bound-nonconst"),
    ] {
        let program = body(&format!("{src} return 0;"));
        let got = check(&program).map(|_| ()).map_err(|r| r.id_str());
        assert_eq!(got, Err(format!("nib.{id}").as_str()), "{program}");
    }
    let declared = check("fn ram_port_write() { } fn main() { }").map(|_| ());
    assert_eq!(
        declared.map_err(|r| r.id_str()),
        Err("nib.E11-duplicate-global")
    );
}

/// Effects happen once each, in order, including every loop iteration; two
/// identical writes are two events and an unread read still reads.
#[test]
fn the_log_keeps_every_operation_in_program_order() {
    let log = log_of(
        "fn main() { port_write(0, 1); port_write(0, 1); port_read(0); \
         for i: u4 in 0..3 { port_write(1, i); ram_port_write(2, port_read(1)); } }",
    );
    let read = |port, value| PortEvent::Read { port, value };
    let ram = |value| PortEvent::RamWrite { port: 2, value };
    assert_eq!(
        log,
        vec![
            rom(0, 1),
            rom(0, 1),
            read(0, 1),
            rom(1, 0),
            read(1, 0),
            ram(0),
            rom(1, 1),
            read(1, 1),
            ram(1),
            rom(1, 2),
            read(1, 2),
            ram(2),
        ]
    );
}

#[test]
fn an_unwritten_port_reads_zero_and_ports_are_separate() {
    let log = log_of("fn main() { port_write(3, 9); port_read(4); port_read(3); }");
    assert_eq!(
        log[1..],
        [
            PortEvent::Read { port: 4, value: 0 },
            PortEvent::Read { port: 3, value: 9 }
        ]
    );
}

/// The log is bounded: a program that would fill memory with port events gets
/// no verdict instead.
#[test]
fn a_flood_of_port_events_ends_as_out_of_fuel() {
    let program = check(
        "fn main() { for a: u8 in 0..255 { for b: u8 in 0..255 { for c: u8 in 0..255 { \
         port_write(0, 1); } } } }",
    )
    .expect("valid");
    const { assert!(MAX_PORT_EVENTS < 255 * 255 * 255) };
    let (outcome, log) = run_with_ports(&program, DEFAULT_FUEL);
    assert_eq!(outcome, Outcome::OutOfFuel);
    assert!(log.is_empty());
}
