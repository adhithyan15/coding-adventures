//! `BvDomain`: the concrete domain against native integers, the symbolic domain against the
//! concrete one, and every misuse as a fault (never a panic).

use bit_blaster::aig::Aig;
use bit_blaster::bv::BitVec;
use hw_proof::labels::forbidden_word_in;
use hw_proof::{BvDomain, Concrete, DomainFault, Symbolic, MAX_WIDTH};

fn conc_value(d: &mut Concrete, w: usize, v: u64) -> Vec<u64> {
    d.constant(w, u128::from(v))
}

fn lane0(v: &[u64]) -> u64 {
    v.iter()
        .enumerate()
        .fold(0, |acc, (j, &x)| acc | ((x & 1) << j))
}

const MASK: fn(usize) -> u64 = |w| if w == 64 { !0 } else { (1u64 << w) - 1 };

#[test]
fn concrete_operations_equal_native_integer_arithmetic() {
    let mut d = Concrete::new();
    for w in 1..=5usize {
        let m = MASK(w);
        for a in 0..=m {
            for b in 0..=m {
                let (x, y) = (conc_value(&mut d, w, a), conc_value(&mut d, w, b));
                assert_eq!(lane0(&d.add(&x, &y)), (a + b) & m, "{a}+{b} w{w}");
                assert_eq!(lane0(&d.sub(&x, &y)), a.wrapping_sub(b) & m, "{a}-{b} w{w}");
                assert_eq!(lane0(&d.and(&x, &y)), a & b);
                assert_eq!(lane0(&d.or(&x, &y)), a | b);
                assert_eq!(lane0(&d.xor(&x, &y)), a ^ b);
                assert_eq!(lane0(&d.not(&x)), !a & m);
                assert_eq!(lane0(&d.eq(&x, &y)), u64::from(a == b));
                assert_eq!(lane0(&d.ult(&x, &y)), u64::from(a < b), "{a}<{b}");
                for c in [0u64, 1] {
                    let s = conc_value(&mut d, 1, c);
                    assert_eq!(lane0(&d.mux(&s, &x, &y)), if c == 1 { a } else { b });
                }
            }
        }
    }
    // Slices and concatenation.
    let x = conc_value(&mut d, 8, 0b1011_0110);
    assert_eq!(lane0(&d.slice(&x, 5, 2)), 0b1101);
    assert_eq!(lane0(&d.bit(&x, 7)), 1);
    let (hi, lo) = (conc_value(&mut d, 3, 0b101), conc_value(&mut d, 2, 0b10));
    let c = d.concat(&hi, &lo);
    assert_eq!((d.width(&c), lane0(&c)), (5, 0b10110));
    // Constants past bit 127 are zero; a zero-width value is fine.
    let big = d.constant(130, u128::MAX);
    assert_eq!((big[127], big[128], big[129]), (!0, 0, 0));
    let empty = d.constant(0, 5);
    assert!(empty.is_empty());
    let e = d.eq(&empty, &empty);
    assert_eq!(e[0], !0, "two empty vectors are equal");
    let lt = d.ult(&empty, &empty);
    assert_eq!(lt[0], 0);
    assert!(d.fault().is_none());
}

#[test]
fn sixty_four_lanes_are_independent() {
    // Lane l holds the pair (l, 63 - l); one `add` computes all 64 sums.
    let mut d = Concrete::new();
    let w = 6;
    let a: Vec<u64> = (0..w)
        .map(|j| (0..64).fold(0u64, |acc, l| acc | ((((l >> j) & 1) as u64) << l)))
        .collect();
    let b: Vec<u64> = (0..w)
        .map(|j| (0..64).fold(0u64, |acc, l| acc | (((((63 - l) >> j) & 1) as u64) << l)))
        .collect();
    let s = d.add(&a, &b);
    for l in 0..64u32 {
        let got = s
            .iter()
            .enumerate()
            .fold(0u64, |acc, (j, &x)| acc | (((x >> l) & 1) << j));
        assert_eq!(got, 63, "lane {l}: l + (63 - l)");
    }
}

#[test]
fn the_symbolic_domain_agrees_with_the_concrete_domain_on_every_input() {
    // Build each operation over 3-bit inputs in an AIG, evaluate it on all 64 assignments, and
    // compare with the concrete domain: the two forms of one specification compared (7.5).
    let w = 3;
    let mut g = Aig::new();
    let a = BitVec::input(&mut g, w);
    let b = BitVec::input(&mut g, w);
    let sel = BitVec::input(&mut g, 1);
    let mut s = Symbolic::new(g, 10_000);
    let sym = vec![
        s.add(&a, &b),
        s.sub(&a, &b),
        s.and(&a, &b),
        s.or(&a, &b),
        s.xor(&a, &b),
        s.not(&a),
        s.eq(&a, &b),
        s.ult(&a, &b),
        s.mux(&sel, &a, &b),
        s.slice(&a, 2, 1),
        s.concat(&a, &b),
        s.bit(&b, 2),
    ];
    assert!(s.fault().is_none());
    let mut c = Concrete::new();
    for p in 0..(1u64 << 7) {
        let (av, bv, sv) = (p & 7, (p >> 3) & 7, (p >> 6) & 1);
        let (x, y, z) = (
            conc_value(&mut c, 3, av),
            conc_value(&mut c, 3, bv),
            conc_value(&mut c, 1, sv),
        );
        let conc = vec![
            c.add(&x, &y),
            c.sub(&x, &y),
            c.and(&x, &y),
            c.or(&x, &y),
            c.xor(&x, &y),
            c.not(&x),
            c.eq(&x, &y),
            c.ult(&x, &y),
            c.mux(&z, &x, &y),
            c.slice(&x, 2, 1),
            c.concat(&x, &y),
            c.bit(&y, 2),
        ];
        let inputs: Vec<bool> = (0..7).map(|k| (p >> k) & 1 == 1).collect();
        for (k, (sv, cv)) in sym.iter().zip(&conc).enumerate() {
            assert_eq!(sv.width(), cv.len(), "op {k} width");
            let got = sv.bits.iter().enumerate().fold(0u64, |acc, (j, &e)| {
                acc | (u64::from(s.aig().eval(e, &inputs)) << j)
            });
            assert_eq!(got, lane0(cv), "op {k} at {p:#b}");
        }
    }
    assert!(s.into_aig().num_inputs() == 7);
}

/// Every misuse sets a fault (the first one is kept), returns a harmless value and never panics.
fn misuse<D: BvDomain>(mut mk: impl FnMut() -> D) {
    type Case<D> = (&'static str, Box<dyn Fn(&mut D) -> <D as BvDomain>::V>);
    let kinds: Vec<Case<D>> = vec![
        (
            "and",
            Box::new(|d: &mut D| {
                let (a, b) = (d.constant(4, 1), d.constant(3, 1));
                d.and(&a, &b)
            }),
        ),
        (
            "or",
            Box::new(|d: &mut D| {
                let (a, b) = (d.constant(4, 1), d.constant(3, 1));
                d.or(&a, &b)
            }),
        ),
        (
            "xor",
            Box::new(|d: &mut D| {
                let (a, b) = (d.constant(4, 1), d.constant(3, 1));
                d.xor(&a, &b)
            }),
        ),
        (
            "add",
            Box::new(|d: &mut D| {
                let (a, b) = (d.constant(4, 1), d.constant(3, 1));
                d.add(&a, &b)
            }),
        ),
        (
            "sub",
            Box::new(|d: &mut D| {
                let (a, b) = (d.constant(4, 1), d.constant(3, 1));
                d.sub(&a, &b)
            }),
        ),
        (
            "eq",
            Box::new(|d: &mut D| {
                let (a, b) = (d.constant(4, 1), d.constant(3, 1));
                d.eq(&a, &b)
            }),
        ),
        (
            "ult",
            Box::new(|d: &mut D| {
                let (a, b) = (d.constant(4, 1), d.constant(3, 1));
                d.ult(&a, &b)
            }),
        ),
        (
            "mux",
            Box::new(|d: &mut D| {
                let (a, b) = (d.constant(4, 1), d.constant(3, 1));
                let c = d.constant(1, 1);
                d.mux(&c, &a, &b)
            }),
        ),
    ];
    for (op, f) in &kinds {
        let mut d = mk();
        let _ = f(&mut d);
        assert!(
            matches!(d.fault(), Some(DomainFault::WidthMismatch { op: o, left: 4, right: 3 }) if o == op),
            "{op}: {:?}",
            d.fault()
        );
    }
    // mux with a condition that is not one bit.
    let mut d = mk();
    let (c, a) = (d.constant(2, 1), d.constant(4, 1));
    let r = d.mux(&c, &a, &a);
    assert_eq!(d.width(&r), 4, "a harmless value of the data width");
    assert!(matches!(
        d.fault(),
        Some(DomainFault::NotOneBit { op: "mux", got: 2 })
    ));
    // slices outside the value, and hi < lo.
    for (hi, lo) in [(4usize, 0usize), (3, 4), (usize::MAX, 0)] {
        let mut d = mk();
        let a = d.constant(4, 9);
        let r = d.slice(&a, hi, lo);
        assert_eq!(d.width(&r), 0);
        assert!(
            matches!(d.fault(), Some(DomainFault::BadSlice { width: 4, .. })),
            "{hi}:{lo}"
        );
    }
    // Too wide: a constant, and a concatenation.
    let mut d = mk();
    let r = d.constant(MAX_WIDTH + 1, 0);
    assert_eq!(d.width(&r), 0);
    assert!(matches!(
        d.fault(),
        Some(DomainFault::TooWide { op: "constant", .. })
    ));
    let mut d = mk();
    let (a, b) = (d.constant(MAX_WIDTH, 0), d.constant(1, 0));
    let r = d.concat(&a, &b);
    assert_eq!(d.width(&r), 0);
    assert!(matches!(
        d.fault(),
        Some(DomainFault::TooWide { op: "concat", .. })
    ));
    // A concat whose widths overflow usize arithmetic is also refused, not wrapped.
    // (Two values of MAX_WIDTH are 2^17 bits: above the cap.)
    let mut d = mk();
    let (a, b) = (d.constant(MAX_WIDTH, 0), d.constant(MAX_WIDTH, 0));
    let _ = d.concat(&a, &b);
    assert!(d.fault().is_some());
    // Sticky: the first fault is kept, and later operations short-circuit.
    let mut d = mk();
    let (a, b) = (d.constant(4, 1), d.constant(3, 1));
    let _ = d.add(&a, &b);
    let first = d.fault().cloned();
    let _ = d.slice(&a, 9, 9);
    let _ = d.constant(MAX_WIDTH + 1, 0);
    let _ = d.mux(&a, &a, &b);
    let _ = d.concat(&a, &b);
    let _ = d.and(&a, &a);
    let _ = d.or(&a, &a);
    let _ = d.xor(&a, &a);
    let _ = d.sub(&a, &a);
    let _ = d.eq(&a, &a);
    let _ = d.ult(&a, &a);
    let _ = d.add(&a, &a);
    assert_eq!(d.fault().cloned(), first, "the first fault is kept");
}

#[test]
fn every_misuse_is_a_fault_not_a_panic_in_both_domains() {
    misuse(Concrete::new);
    misuse(|| Symbolic::new(Aig::new(), 1000));
}

#[test]
fn the_symbolic_domain_stops_at_its_and_budget() {
    let mut g = Aig::new();
    let a = BitVec::input(&mut g, 8);
    let b = BitVec::input(&mut g, 8);
    let mut s = Symbolic::new(g, 5);
    let r = s.add(&a, &b);
    assert!(matches!(
        s.fault(),
        Some(DomainFault::TooLarge { max: 5, .. })
    ));
    assert_eq!(
        r.width(),
        8,
        "the operation that crossed the line still returns its value"
    );
    // After the fault nothing grows the graph.
    let before = s.aig().num_ands();
    let _ = s.add(&a, &b);
    let _ = s.xor(&a, &b);
    assert_eq!(s.aig().num_ands(), before);
}

#[test]
fn fault_messages_are_plain_text() {
    let faults = [
        DomainFault::WidthMismatch {
            op: "add",
            left: 1,
            right: 2,
        },
        DomainFault::NotOneBit { op: "mux", got: 3 },
        DomainFault::BadSlice {
            width: 4,
            hi: 9,
            lo: 1,
        },
        DomainFault::TooWide {
            op: "constant",
            width: MAX_WIDTH + 1,
        },
        DomainFault::TooLarge { ands: 9, max: 5 },
    ];
    for f in faults {
        let m = f.to_string();
        assert!(!m.is_empty() && forbidden_word_in(&m).is_none(), "{m}");
    }
}

#[test]
fn the_first_fault_is_the_one_that_is_kept() {
    // A second misuse does not overwrite the first: the message names where it went wrong
    // first, in both domains.
    fn first_of_two<D: BvDomain>(d: &mut D) {
        let (a, b) = (d.constant(4, 1), d.constant(3, 1));
        let _ = d.and(&a, &b);
        let _ = d.slice(&a, 9, 0);
    }
    let mut c = Concrete::new();
    first_of_two(&mut c);
    assert!(matches!(
        c.fault(),
        Some(DomainFault::WidthMismatch { op: "and", .. })
    ));
    let mut s = Symbolic::new(Aig::new(), 1000);
    first_of_two(&mut s);
    assert!(matches!(
        s.fault(),
        Some(DomainFault::WidthMismatch { op: "and", .. })
    ));
}
