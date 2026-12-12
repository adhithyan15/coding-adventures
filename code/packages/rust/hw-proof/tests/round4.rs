//! Fourth review round: port names in messages, and the two-form rule's remaining mutants.

mod common;
use common::*;
use hnl_builder::NetlistBuilder;
use hnl_flat::FlatNetlist;
use hw_proof::labels::forbidden_word_in;
use hw_proof::{
    prove, BvDomain, Claim, Code, Concrete, Kind, Lanes, Limits, NativeOut, Spec, SpecIo, SpecOut,
    Symbolic,
};

/// An xor whose only output port is called `proved`.
fn named_xor() -> FlatNetlist {
    let mut b = NetlistBuilder::new("xor2");
    let x = b.input_bit("a");
    let y = b.input_bit("b");
    let o = b.xor(x, y);
    b.output_sig("proved", o);
    flat(b.finish().unwrap())
}

/// `y = a & b` (wrong against the xor), or a 2-bit output (wrong shape).
struct Wrong(bool);
impl Spec for Wrong {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let y = if self.0 {
            d.constant(2, 0)
        } else {
            d.and(&io.inputs[0], &io.inputs[1])
        };
        SpecOut {
            outputs: vec![y],
            next: None,
        }
    }
}

fn assert_clean(code: Code, e: &hw_proof::Failure) {
    assert_eq!(e.code(), Some(code), "{e}");
    let m = e.to_string();
    assert_eq!(forbidden_word_in(&m), None, "{m}");
    assert!(!m.contains('\n'));
}

#[test]
fn a_port_named_with_a_forbidden_word_is_masked_in_hw03_hw08_and_hw10() {
    let net = named_xor();
    let l = Limits::default();
    // HW03: the counterexample names the differing group.
    let e = prove(&Claim::comb("gate/t/x", "s", &Wrong(false)), &net, &l).unwrap_err();
    assert_clean(Code::Hw03, &e);
    assert!(e.to_string().contains("******"), "{e}");
    // HW10: a specification output of the wrong width names the port.
    let e = prove(&Claim::comb("gate/t/x", "s", &Wrong(true)), &net, &l).unwrap_err();
    assert_clean(Code::Hw10, &e);
    assert!(e.to_string().contains("port"), "{e}");
    // HW08: a native form that disagrees with the (correct) concrete form names the port.
    struct Xor;
    impl Spec for Xor {
        fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
            let y = d.xor(&io.inputs[0], &io.inputs[1]);
            SpecOut {
                outputs: vec![y],
                next: None,
            }
        }
    }
    let claim = Claim::comb("gate/t/x", "s", &Xor).with_native(|io| NativeOut {
        outputs: vec![(io.inputs[0] ^ io.inputs[1]) ^ 1],
        next: 0,
    });
    let e = prove(&claim, &net, &l).unwrap_err();
    assert_clean(Code::Hw08, &e);
    assert!(e.to_string().contains("native and concrete"), "{e}");
}

#[test]
fn replacing_the_domain_inside_a_predicate_closure_is_hw10() {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let claim = Claim::comb("gate/t/a", "s", &spec).with_env_parts(
        "gate/t/env",
        |d: &mut Symbolic, _| {
            let g = d.aig().clone();
            *d = Symbolic::new(g, usize::MAX);
            d.constant(1, 1)
        },
        |d: &mut Concrete, _| d.constant(1, 1),
    );
    let e = prove(&claim, &net, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(
        e.to_string().contains("replaced the symbolic domain"),
        "{e}"
    );
}

fn small() -> Limits {
    Limits {
        enum_bits: 8,
        ..Limits::default()
    }
}

#[test]
fn separately_written_forms_without_a_native_form_are_refused_above_enum_bits() {
    let net = adder(4); // 9 input bits > 8
    let honest = |d: &mut Symbolic, io: &SpecIo<bit_blaster::bv::BitVec>| adder_out(4, d, io);
    let conc = |d: &mut Concrete, io: &SpecIo<Lanes>| adder_out(4, d, io);
    let claim = Claim::from_parts(Kind::Comb, "gate/t/a", "s", honest, conc);
    let e = prove(&claim, &net, &small()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("only enumeration compares"), "{e}");
}

#[test]
fn an_env_written_in_two_forms_alone_is_refused_above_enum_bits() {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let claim = Claim::comb("gate/t/a", "s", &spec).with_env_parts(
        "gate/t/env",
        |d: &mut Symbolic, _| d.constant(1, 1),
        |d: &mut Concrete, _| d.constant(1, 1),
    );
    let e = prove(&claim, &net, &small()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("only enumeration compares"), "{e}");
    // The same claim written once is fine above the limit.
    let once = Claim::comb("gate/t/a", "s", &spec);
    assert!(prove(&once, &net, &small()).is_ok());
}

fn adder_out<D: BvDomain>(w: usize, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
    let zero = d.constant(1, 0);
    let a = d.concat(&zero, &io.inputs[0]);
    let b = d.concat(&zero, &io.inputs[1]);
    let high = d.constant(w, 0);
    let c = d.concat(&high, &io.inputs[2]);
    let t = d.add(&a, &b);
    let t = d.add(&t, &c);
    SpecOut {
        outputs: vec![d.slice(&t, w - 1, 0), d.bit(&t, w)],
        next: None,
    }
}
