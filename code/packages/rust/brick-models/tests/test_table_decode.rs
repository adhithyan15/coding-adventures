//! The decoder model on its own: the three `BvDomain` forms against the native sorted-interval
//! lookup on every address, both values of `en`; every wrong model different from the right one;
//! and the bounds.

use brick_models::models::table_decode::{native, DecodeModel, DecodeTable, Fault, Property};
use brick_models::models::{mmio_decoder, port_decoder};
use hw_proof::{BvDomain, Concrete, NativeIo, Spec, SpecIo};

const ADDR_W: usize = 6;
/// `(base, size, line)`: unsorted lines, a hole, a one-address range at the top.
const RECORDS: [(u64, u64, u64); 4] = [(0, 16, 1), (16, 8, 0), (32, 1, 3), (63, 1, 2)];
const PROPERTIES: [Property; 3] = [Property::Exact, Property::AtMostOne, Property::HitIsOr];

fn lanes(v: u64, n: usize) -> Vec<u64> {
    (0..n).map(|k| (v >> k) & 1).collect()
}

fn word(v: &[u64]) -> u64 {
    v.iter().enumerate().map(|(k, l)| (l & 1) << k).sum()
}

fn eval(m: &DecodeModel, addr_w: usize, addr: u64, en: u64) -> (u64, u64) {
    let mut d = Concrete::new();
    let io = SpecIo {
        inputs: vec![lanes(addr, addr_w), lanes(en, 1)],
        state: Vec::new(),
    };
    let out = m.eval(&mut d, &io);
    assert!(d.fault().is_none() && out.next.is_none());
    (word(&out.outputs[0]), word(&out.outputs[1]))
}

fn oracle(t: &DecodeTable, addr: u64, en: u64) -> (u64, u64) {
    let o = native(t)(&NativeIo {
        inputs: vec![addr, en],
        state: 0,
    });
    (o.outputs[0], o.outputs[1])
}

fn every_input() -> impl Iterator<Item = (u64, u64)> {
    (0..1u64 << ADDR_W).flat_map(|a| [(a, 0), (a, 1)])
}

#[test]
fn the_native_lookup_reads_the_intervals() {
    let t = DecodeTable::new(ADDR_W, &RECORDS).unwrap();
    assert_eq!((t.lines(), t.addr_w()), (4, ADDR_W));
    for (addr, en) in every_input() {
        let sel: u64 = RECORDS
            .iter()
            .filter(|r| en == 1 && r.0 <= addr && addr < r.0 + r.1)
            .map(|r| 1u64 << r.2)
            .sum();
        assert_eq!(oracle(&t, addr, en), (sel, u64::from(sel != 0)), "{addr}");
    }
}

#[test]
fn every_property_form_agrees_with_the_native_lookup() {
    // the second table has no hole and a single line
    for t in [
        DecodeTable::new(ADDR_W, &RECORDS).unwrap(),
        DecodeTable::new(ADDR_W, &[(0, 64, 0)]).unwrap(),
    ] {
        for p in PROPERTIES {
            let m = DecodeModel::new(&t, p);
            for (addr, en) in every_input() {
                assert_eq!(
                    eval(&m, ADDR_W, addr, en),
                    oracle(&t, addr, en),
                    "{p:?} {addr} {en}"
                );
            }
        }
    }
}

#[test]
fn every_wrong_model_differs_somewhere_in_every_form() {
    let t = DecodeTable::new(ADDR_W, &RECORDS).unwrap();
    for f in [
        Fault::RangeEndOffByOne,
        Fault::EnableIgnored,
        Fault::HitFromWrongSubset,
        Fault::SharedDecode,
    ] {
        for p in PROPERTIES {
            let m = DecodeModel::wrong(&t, p, f);
            assert!(
                every_input().any(|(a, en)| eval(&m, ADDR_W, a, en) != oracle(&t, a, en)),
                "{f:?} {p:?}"
            );
        }
    }
    // a one-address line 0 that ends one early is never selected
    let one = DecodeTable::new(ADDR_W, &[(5, 1, 0), (6, 1, 1)]).unwrap();
    let m = DecodeModel::wrong(&one, Property::Exact, Fault::RangeEndOffByOne);
    assert_eq!(eval(&m, ADDR_W, 5, 1), (0, 0));
}

#[test]
fn bounds_are_errors_never_panics() {
    let many: Vec<(u64, u64, u64)> = (0..65).map(|i| (i, 1, i)).collect();
    for (w, records) in [
        (0, vec![(0, 1, 0)]),
        (17, vec![(0, 1, 0)]),
        (usize::MAX, vec![(0, 1, 0)]),
        (8, vec![]),
        (8, many),
        (8, vec![(0, 0, 0)]),
        (8, vec![(u64::MAX, 2, 0)]),
        (8, vec![(255, 2, 0)]),
        (8, vec![(0, 1, 1)]),
        (8, vec![(0, 1, u64::MAX)]),
        (8, vec![(0, 1, 0), (1, 1, 0)]),
        (8, vec![(0, 4, 0), (2, 2, 1)]),
    ] {
        assert!(DecodeTable::new(w, &records).is_err(), "{w} {records:?}");
    }
    let full: Vec<(u64, u64, u64)> = (0..64).map(|i| (i * 1024, 1024, i)).collect();
    let t = DecodeTable::new(16, &full).unwrap();
    let m = DecodeModel::new(&t, Property::AtMostOne);
    assert_eq!(eval(&m, 16, 0xFFFF, 1), (1 << 63, 1));
}

#[test]
fn the_two_brick_files_list_the_shared_model() {
    for (files, own) in [
        (port_decoder::FILES, "port_decoder.rs"),
        (mmio_decoder::FILES, "mmio_decoder.rs"),
    ] {
        let names: Vec<&str> = files.iter().map(|f| f.0).collect();
        assert_eq!(names, [own, "table_decode.rs"]);
    }
}
