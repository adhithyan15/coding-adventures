//! CWE-190 / CWE-704 (integer overflow, incorrect conversion) for lane
//! indices, widths, values and bit indices at and beyond the integer limits.
//!
//! The arithmetic in the simulator is: `offset + bit` (indices into one
//! `Vec`), `value >> width` (overflow check), `value >> i` and `1 << i`
//! (bit loops), `lane >= LANES` and the lane shift itself.  Each has a probe
//! at `u64::MAX` / `usize::MAX` / `u32::MAX` and at the exact boundary.

mod common;

use common::*;
use gate_netlist_format::{Net, NetSlice};
use hardware_vm::hnl::{HnlError, HnlSimulator, HnlSimulator64, Lane};

/// `w`-bit pass-through: input `a`, output `y`, one BUF per bit.
fn passthrough(w: u32) -> gate_netlist_format::Netlist {
    netlist(module(
        "p",
        vec![input("a", w), output("y", w)],
        vec![],
        (0..w)
            .map(|i| g(&format!("b{i}"), "BUF", &[("A", "a", i), ("Y", "y", i)]))
            .collect(),
    ))
}

#[test]
fn cwe190_value_range_check_is_exact_at_every_width_boundary() {
    for w in [1u32, 2, 8, 31, 32, 33, 62, 63] {
        let mut sim = HnlSimulator::new(&passthrough(w)).unwrap();
        let max = (1u64 << w) - 1;
        sim.set_input("a", max).unwrap();
        assert_eq!(sim.read("y").unwrap(), max, "width {w}");
        // one past the top, and the classic wrap/truncation values
        for bad in [1u64 << w, (1u64 << w) | 1, u64::MAX, 1 << 63] {
            if bad >> w == 0 {
                continue;
            }
            assert!(
                matches!(sim.set_input("a", bad), Err(HnlError::ValueOverflow { .. })),
                "width {w} accepted {bad:#x}"
            );
        }
        assert_eq!(
            sim.read("y").unwrap(),
            max,
            "failed set must not change anything"
        );
    }
}

#[test]
fn cwe190_sixty_four_bit_ports_take_every_u64() {
    // width == 64 is the case where `value >> width` would overflow the
    // shift: the guard must skip the check, and every u64 is legal.
    let mut sim = HnlSimulator::new(&passthrough(64)).unwrap();
    for v in [0u64, 1, 1 << 63, u64::MAX, 0xDEAD_BEEF_CAFE_F00D] {
        sim.set_input("a", v).unwrap();
        assert_eq!(sim.read("y").unwrap(), v);
    }
    let mut wide = HnlSimulator64::new(&passthrough(64)).unwrap();
    wide.set_input("a", u64::MAX).unwrap();
    for lane in [0usize, 31, 63] {
        assert_eq!(wide.read_lane("y", lane).unwrap(), u64::MAX);
    }
}

#[test]
fn cwe190_lane_indices_at_and_beyond_the_limits() {
    let sim1 = HnlSimulator::new(&passthrough(4)).unwrap();
    let sim64 = HnlSimulator64::new(&passthrough(4)).unwrap();
    // scalar: only lane 0 exists
    assert!(sim1.read_lane("y", 0).is_ok());
    for lane in [1usize, 2, 63, 64, u32::MAX as usize, usize::MAX] {
        assert!(
            matches!(sim1.read_lane("y", lane), Err(HnlError::BadLane(_))),
            "{lane}"
        );
    }
    // 64-lane: lanes 0..=63
    assert!(sim64.read_lane("y", 63).is_ok());
    for lane in [
        64usize,
        65,
        1 << 32,
        (1 << 32) + 1,
        usize::MAX - 1,
        usize::MAX,
    ] {
        assert!(
            matches!(sim64.read_lane("y", lane), Err(HnlError::BadLane(_))),
            "{lane}"
        );
    }
}

#[test]
fn cwe704_lane_trait_methods_are_total_over_usize() {
    // The public `Lane::lane` must not panic (shift overflow) or truncate
    // `k` through a narrowing cast: 1 << 32 truncated to u32 would be 0 and
    // wrongly read lane 0.
    assert!(!<u64 as Lane>::lane(!0, 64));
    assert!(!<u64 as Lane>::lane(!0, 1 << 32));
    assert!(!<u64 as Lane>::lane(!0, usize::MAX));
    assert!(<u64 as Lane>::lane(!0, 63));
    assert!(<u64 as Lane>::lane(1 << 63, 63));
    assert!(!<u64 as Lane>::lane(1 << 63, 62));
    // bool has one lane that ignores k
    assert!(<bool as Lane>::lane(true, usize::MAX));
    assert_eq!(<u64 as Lane>::LANES, 64);
    assert_eq!(<bool as Lane>::LANES, 1);
    assert_eq!(<u64 as Lane>::splat(true), u64::MAX);
    assert_eq!(<u64 as Lane>::splat(false), 0);
}

#[test]
fn cwe190_bit_indices_in_connections_never_alias_or_overflow() {
    for bit in [1u32, 2, 1 << 16, 1 << 31, u32::MAX - 1, u32::MAX] {
        let mut inst = gate_netlist_format::Instance::new("u", "BUF");
        inst = inst
            .connect(
                "A",
                NetSlice {
                    net: "a".into(),
                    bits: vec![bit],
                },
            )
            .connect("Y", NetSlice::single("y", 0));
        let nl = netlist(module(
            "m",
            vec![input("a", 1), output("y", 1)],
            vec![],
            vec![inst],
        ));
        assert!(HnlSimulator::new(&nl).is_err(), "bit {bit}");
    }
}

#[test]
fn cwe190_declared_widths_near_integer_limits_are_the_formats_to_reject() {
    // The simulator multiplies/adds widths into offsets; the format's
    // MAX_WIDTH / MAX_FLAT_BITS keep those sums tiny.  Programmatic netlists
    // (struct literals) bypass the constructors, so check them here too.
    for w in [0u32, (1 << 16) + 1, 1 << 31, u32::MAX] {
        let mut m = module("m", vec![], vec![], vec![]);
        m.nets.push(Net {
            name: "n".into(),
            width: w,
        });
        assert!(HnlSimulator64::new(&netlist(m)).is_err(), "net width {w}");
        let mut m = module("m", vec![], vec![], vec![]);
        m.ports.push(gate_netlist_format::Port {
            name: "p".into(),
            direction: gate_netlist_format::Direction::Input,
            width: w,
        });
        assert!(HnlSimulator64::new(&netlist(m)).is_err(), "port width {w}");
    }
}

#[test]
fn cwe704_value_bits_map_to_lane_words_exactly() {
    // value bit i -> splat in every lane of port bit i; no sign or width
    // surprises, including bit 63.
    let mut sim = HnlSimulator64::new(&passthrough(64)).unwrap();
    let v = 0x8000_0000_0000_0001u64;
    sim.set_input("a", v).unwrap();
    let lanes = sim.read_lanes("y").unwrap();
    assert_eq!(lanes[0], u64::MAX);
    assert_eq!(lanes[63], u64::MAX);
    assert!(lanes[1..63].iter().all(|&l| l == 0));
}

#[test]
fn cwe190_large_state_vectors_of_wrong_length_do_not_wrap() {
    let mut sim = HnlSimulator::new(&counter()).unwrap();
    // length arithmetic is `==` on usize; a vector one off either way fails
    assert!(sim.load_state(&[false; 5]).is_err());
    assert!(sim.load_state(&[false; 3]).is_err());
    assert!(sim.load_state(&[false; 4]).is_ok());
}
