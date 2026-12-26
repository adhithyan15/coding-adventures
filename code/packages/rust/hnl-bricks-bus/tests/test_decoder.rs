//! `port-decoder` and `mmio-decoder` in the builder (ING05 4.1, slice B5): every address of the
//! netlists against an interval lookup written here, every table of a small address space, the
//! refusals, hostile parameters, module names and the instance form.

mod common;

use common::{flatten, module};
use hnl_bricks_bus::*;
use hnl_builder::{BuildError, Limits, NetlistBuilder};
use hnl_flat::{FlatNetlist, Machine};

fn entry(base: u64, size: u64, select: u64) -> DecodeEntry {
    DecodeEntry { base, size, select }
}

fn mmio(addr_w: usize, table: Vec<DecodeEntry>) -> DecoderCfg {
    DecoderCfg {
        kind: DecoderKind::Mmio,
        addr_w,
        table,
    }
}

fn port(addr_w: usize, table: Vec<DecodeEntry>) -> DecoderCfg {
    DecoderCfg {
        kind: DecoderKind::Port,
        ..mmio(addr_w, table)
    }
}

/// `(sel, hit)` of the netlist at `addr` with `en`.
fn run(m: &Machine<'_>, addr_w: usize, n: usize, addr: u64, en: bool) -> (Vec<bool>, bool) {
    let mut inputs: Vec<bool> = (0..addr_w).map(|k| (addr >> k) & 1 == 1).collect();
    inputs.push(en);
    let out = m.outputs(&inputs).unwrap();
    assert_eq!(out.len(), n + 1);
    (out[..n].to_vec(), out[n])
}

/// Every address, `en` low and high, against the table read as intervals.
fn check_all(cfg: &DecoderCfg, net: &FlatNetlist) {
    let n = cfg.table.len();
    let m = Machine::new(net).unwrap();
    for addr in 0..1u64 << cfg.addr_w {
        for en in [false, true] {
            let (sel, hit) = run(&m, cfg.addr_w, n, addr, en);
            let want: Vec<bool> = (0..n as u64)
                .map(|line| {
                    let e = cfg.table.iter().find(|e| e.select == line).unwrap();
                    en && e.base <= addr && addr < e.base + e.size
                })
                .collect();
            assert_eq!(sel, want, "addr {addr:#x} en {en}");
            assert_eq!(hit, want.iter().any(|&b| b), "hit at {addr:#x} en {en}");
            assert!(sel.iter().filter(|&&b| b).count() <= 1, "disjoint");
        }
    }
}

fn net(cfg: &DecoderCfg) -> FlatNetlist {
    module(|b| addr_decoder_module(b, cfg))
}

#[test]
fn every_address_of_real_shaped_tables() {
    let tables = [
        mmio(
            12,
            vec![
                entry(0, 0x800, 0),
                entry(0x800, 0x100, 2),
                entry(0xF00, 8, 1),
                entry(0xF08, 1, 3),
            ],
        ),
        port(
            8,
            vec![entry(0x80, 1, 1), entry(0x00, 1, 0), entry(0xFF, 1, 2)],
        ),
        // one record covering everything, and one port in the smallest space
        mmio(4, vec![entry(0, 16, 0)]),
        port(1, vec![entry(1, 1, 0)]),
    ];
    for cfg in tables {
        check_all(&cfg, &net(&cfg));
    }
}

/// Every non-empty table of aligned, disjoint blocks of a 3-bit address space (676 of them), with
/// the lines numbered backwards: all addresses, both values of `en`.
#[test]
fn every_table_of_a_three_bit_space() {
    fn tilings(base: u64, size: u64) -> Vec<Vec<(u64, u64)>> {
        let mut all = vec![vec![], vec![(base, size)]];
        if size > 1 {
            let half = size / 2;
            all = vec![vec![(base, size)]];
            for l in tilings(base, half) {
                for r in tilings(base + half, half) {
                    all.push(l.iter().chain(&r).copied().collect());
                }
            }
        }
        all
    }
    let mut checked = 0;
    for blocks in tilings(0, 8) {
        if blocks.is_empty() {
            continue;
        }
        let n = blocks.len() as u64;
        let table = blocks
            .iter()
            .enumerate()
            .map(|(i, &(b, s))| entry(b, s, n - 1 - i as u64))
            .collect();
        let cfg = mmio(3, table);
        check_all(&cfg, &net(&cfg));
        checked += 1;
    }
    assert_eq!(checked, 676);
}

#[test]
fn every_bad_table_is_refused_with_its_own_error() {
    use DecoderError::*;
    let cases: Vec<(DecoderCfg, DecoderError)> = vec![
        (mmio(0, vec![entry(0, 1, 0)]), AddrWidth { max: 16 }),
        (mmio(17, vec![entry(0, 1, 0)]), AddrWidth { max: 16 }),
        (port(9, vec![entry(0, 1, 0)]), AddrWidth { max: 8 }),
        (port(usize::MAX, vec![]), AddrWidth { max: 8 }),
        (mmio(8, vec![]), Empty),
        (mmio(16, vec![entry(0, 1, 0); 257]), TooManyEntries),
        (mmio(8, vec![entry(0, 0, 0)]), SizeNotPowerOfTwo(0)),
        (mmio(8, vec![entry(0, 6, 0)]), SizeNotPowerOfTwo(0)),
        (mmio(8, vec![entry(2, 4, 0)]), Misaligned(0)),
        (mmio(8, vec![entry(0x100, 1, 0)]), OutOfRange(0)),
        (mmio(8, vec![entry(0, 512, 0)]), OutOfRange(0)),
        (mmio(8, vec![entry(u64::MAX, 1, 0)]), OutOfRange(0)),
        (mmio(8, vec![entry(1 << 63, 1 << 63, 0)]), OutOfRange(0)),
        (port(8, vec![entry(0, 2, 0)]), PortSize(0)),
        // nested, identical and reversed-order overlaps
        (
            mmio(8, vec![entry(0, 16, 0), entry(4, 4, 1)]),
            Overlap(0, 1),
        ),
        (
            mmio(8, vec![entry(8, 8, 0), entry(0, 32, 1)]),
            Overlap(1, 0),
        ),
        (port(8, vec![entry(3, 1, 0), entry(3, 1, 1)]), Overlap(0, 1)),
        (mmio(8, vec![entry(0, 1, 1)]), SelectOutOfRange(0)),
        (mmio(8, vec![entry(0, 1, u64::MAX)]), SelectOutOfRange(0)),
        (
            mmio(8, vec![entry(0, 1, 0), entry(1, 1, 0)]),
            DuplicateSelect(0, 1),
        ),
    ];
    for (cfg, want) in cases {
        assert_eq!(cfg.check(), Err(want.clone()), "{cfg:?}");
        assert_eq!(cfg.table_digest(), Err(want.clone()));
        assert_eq!(cfg.module_name(), Err(want.clone()));
        assert!(!want.to_string().is_empty());
        // the builder records the refusal and makes nothing
        let mut b = NetlistBuilder::new("top");
        assert_eq!(addr_decoder_module(&mut b, &cfg), "");
        assert!(matches!(b.finish(), Err(BuildError::BadParameter(_))));
        let mut b = NetlistBuilder::new("top");
        let addr = b.input("addr", 1);
        let en = b.input_bit("en");
        assert!(addr_decoder(&mut b, &cfg, &addr, en).is_none());
        assert!(addr_decoder_inst(&mut b, "u", &cfg, &addr, en).is_none());
        assert!(matches!(b.finish(), Err(BuildError::BadParameter(_))));
    }
}

#[test]
fn a_wrong_address_width_and_a_starved_builder_are_errors_not_panics() {
    let cfg = mmio(8, vec![entry(0, 16, 0), entry(16, 16, 1)]);
    let mut b = NetlistBuilder::new("top");
    let addr = b.input("addr", 7);
    let en = b.input_bit("en");
    assert!(addr_decoder(&mut b, &cfg, &addr, en).is_none());
    assert!(matches!(b.finish(), Err(BuildError::BadParameter(_))));

    // every small cell budget: the build fails with a typed error
    let full = DecoderCfg {
        kind: DecoderKind::Mmio,
        addr_w: 16,
        table: (0..DECODER_MAX_ENTRIES as u64)
            .map(|i| entry(i * 256, 256, i))
            .collect(),
    };
    for max_cells in [0, 1, 5, 20, 100] {
        let limits = Limits {
            max_cells,
            ..Limits::DEFAULT
        };
        let mut b = NetlistBuilder::with_limits("top", limits);
        let addr = b.input("addr", 16);
        let en = b.input_bit("en");
        let _ = addr_decoder_inst(&mut b, "u", &full, &addr, en);
        assert!(b.finish().is_err(), "{max_cells}");
    }
    // the largest table builds
    assert_eq!(net(&full).outputs[0].bits.len(), DECODER_MAX_ENTRIES);
}

#[test]
fn the_module_name_carries_the_table_and_not_its_order() {
    let a = entry(0, 16, 0);
    let c = entry(16, 16, 1);
    let one = mmio(8, vec![a, c]);
    let name = one.module_name().unwrap();
    assert!(name.starts_with("mmio_decoder_a8_n2_"), "{name}");
    assert_eq!(name, mmio(8, vec![c, a]).module_name().unwrap());
    let digest = one.table_digest().unwrap();
    assert!(name.ends_with(&digest[..12]));
    let others = [
        mmio(9, vec![a, c]),
        port(8, vec![entry(0, 1, 0), entry(16, 1, 1)]),
        mmio(8, vec![a, entry(32, 16, 1)]),
        mmio(8, vec![a, entry(16, 8, 1)]),
        mmio(8, vec![entry(0, 16, 1), entry(16, 16, 0)]),
    ];
    let mut names = std::collections::BTreeSet::from([name]);
    for o in &others {
        assert!(names.insert(o.module_name().unwrap()), "{o:?}");
    }
    assert!(port(8, vec![entry(0, 1, 0)])
        .module_name()
        .unwrap()
        .starts_with("port_decoder_a8_n1_"));
}

/// Two tables in one builder give two modules; the same table twice gives one.  The instance form
/// is the same circuit as the module form.
#[test]
fn define_once_and_the_instance_form() {
    let one = mmio(4, vec![entry(0, 8, 0), entry(8, 4, 1)]);
    let two = mmio(4, vec![entry(0, 4, 0), entry(8, 4, 1)]);
    let mut b = NetlistBuilder::new("top");
    let addr = b.input("addr", 4);
    let en = b.input_bit("en");
    for (i, cfg) in [&one, &two, &one].into_iter().enumerate() {
        let out = addr_decoder_inst(&mut b, &format!("u{i}"), cfg, &addr, en).unwrap();
        b.output_bus(&format!("sel{i}"), &out.sel);
        b.output_sig(&format!("hit{i}"), out.hit);
    }
    let nl = b.finish().unwrap();
    let decoders = nl
        .modules
        .iter()
        .filter(|(name, _)| name.starts_with("mmio_decoder_"))
        .count();
    assert_eq!(decoders, 2);
    let flat = flatten(nl, "top");
    let m = Machine::new(&flat).unwrap();
    for addr in 0..16u64 {
        let mut inputs: Vec<bool> = (0..4).map(|k| (addr >> k) & 1 == 1).collect();
        inputs.push(true);
        let o = m.outputs(&inputs).unwrap();
        assert_eq!(o[..2], [addr < 8, (8..12).contains(&addr)]);
        assert_eq!(o[3..5], [addr < 4, (8..12).contains(&addr)]);
        assert_eq!(o[6..], o[..3]);
    }
}
