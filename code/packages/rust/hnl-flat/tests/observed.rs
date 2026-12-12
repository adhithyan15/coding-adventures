//! OBSERVED behaviour: surprising to a newcomer, harmless, and pinned here
//! so that nobody changes it by accident. Each test name starts with
//! `observed_`; the README's "Known LOW findings" refers to them.

mod common;
use common::*;
use hnl_flat::ErrorKind::*;
use hnl_flat::*;

#[test]
fn observed_the_writer_accepts_a_symbol_bit_the_default_reader_refuses() {
    // `bit < max_port_width` is checked against the reader's limit. The
    // writer works at the ceilings (65,536), the default reader at 4,096.
    let mut n = ok(COUNTER);
    n.symbols[1].bit = 5000;
    let bytes = write(&n).unwrap();
    assert_eq!(
        read(&bytes, &Limits::default()).unwrap_err().kind,
        BitOutOfRange
    );
    assert_eq!(read(&bytes, &Limits::CEILING).unwrap(), n);
}

#[test]
fn observed_a_symbol_may_name_a_cell_which_is_a_wire_not_state() {
    // Consumers that resolve architectural state through symbols must check
    // that the id is in the flop range (spec 1.7). The format allows both.
    let mut n = ok(COUNTER);
    n.symbols[1].id = 9; // a cell
    let n2 = ok(&write(&n).unwrap());
    assert!(u64::from(n2.symbols[1].id) >= n2.first_cell_id());
}

#[test]
fn observed_dead_logic_and_unused_inputs_are_valid() {
    // The format never optimises: a BUF chain nobody reads, an input nobody
    // reads, and an output that is a constant are all fine.
    let b = b"hnlf 1 t 2 2 1 1 0 2 0\ni a 1\ni b 1\no y 1 0\nc BUF 2\nc BUF 4\nend\n";
    let n = ok(b);
    assert_eq!(write(&n).unwrap(), b);
}

#[test]
fn observed_a_flop_may_feed_itself() {
    // D = own Q id: a legal state-holding loop (every cycle passes a flop).
    let b = b"hnlf 1 t 1 1 0 0 1 0 0\ni clk 1\nf DFF 3 2\nend\n";
    let n = ok(b);
    assert_eq!(n.flops[0].d, 3);
    let mut m = Machine::new(&n).unwrap();
    m.set_state(&[true]).unwrap();
    m.step(&[false]).unwrap();
    assert_eq!(m.state(), [true]);
}

#[test]
fn observed_an_input_nobody_clocks_is_ordinary_data_even_if_named_clk() {
    // The clock is whatever id the flops' CLK pins carry, not a name.
    let b =
        b"hnlf 1 t 3 3 1 1 1 1 0\ni clk 1\ni ck 1\ni d 1\no y 1 6\nf DFF 4 3\nc AND2 2 4\nend\n";
    let n = ok(b);
    assert_eq!(n.clock_id(), Some(3));
}

#[test]
fn observed_deferred_errors_report_the_start_of_the_offending_line() {
    // Clock-in-output is detected after the `f` lines; the offset is that
    // of the `o` line's first byte (recovered by a rescan on the error
    // path), not of the id inside it.
    let b = counter_with("o q 2 5 6", "o q 2 5 2");
    let e = err(&b);
    assert_eq!(e.kind, ClockUsedAsData);
    assert_eq!(b[e.offset], b'o');
}

#[test]
fn observed_read_with_identity_hashes_exactly_the_validated_bytes() {
    let bytes = b"hnlf 1 t 1 1 1 1 0 1 0\ni a 1\no y 1 3\nc NOT 2\nend\n";
    let (net, id) = read_with_identity(bytes, &Limits::default()).unwrap();
    assert_eq!(net, read(bytes, &Limits::default()).unwrap());
    assert_eq!(id, identity(bytes));
    // One spelling: the identity is also that of the re-written value.
    assert_eq!(id, identity(&write(&net).unwrap()));
    // An invalid file yields the same error as `read`, and no identity.
    let bad = b"hnlf 1 t 1 1 1 1 0 1 0\ni a 1\no y 1 3\nc NOT 2\nend\n\n";
    assert_eq!(
        read_with_identity(bad, &Limits::default()).unwrap_err(),
        read(bad, &Limits::default()).unwrap_err()
    );
}
