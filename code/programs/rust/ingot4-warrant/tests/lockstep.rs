//! **tested**: the Warrant evaluator against the Rust model, on chosen cases, with neither
//! the wiring reader nor the bit-blaster involved. This is the cross-check of the two things
//! the checked rows trust: the reading of `isa_step` and the lowering.

use coding_adventures_warrant_grammar::codegen::{CodegenLimits, EvalValue, Evaluator};
use coding_adventures_warrant_grammar::parser::Expression;
use cpu_lockstep::ArchState;
use ingot4_isa::concrete::Case;
use ingot4_warrant::doc::{models_only, with_doc, SOURCE};
use ingot4_warrant::replay::{rust, warrant};
use std::collections::HashMap;

/// A small deterministic generator (SplitMix64).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

fn state(rng: &mut Rng, halted: bool, sp: u8) -> ArchState {
    let mut bits = |mask: u64| rng.next() & mask;
    ArchState {
        pc: bits(0xfff) as u16,
        acc: bits(0xf) as u8,
        carry: bits(1) == 1,
        regs: std::array::from_fn(|_| bits(0xf) as u8),
        stack: std::array::from_fn(|_| bits(0xfff) as u16),
        stack_ptr: sp,
        halted,
    }
}

#[test]
fn every_first_byte_with_every_stack_pointer_and_halted_agrees() {
    let mut rng = Rng(22229);
    let mut cases = Vec::new();
    for byte0 in 0..=255u8 {
        for (halted, sp) in [(false, 0), (false, 1), (false, 2), (false, 3), (true, 1)] {
            let mut s = state(&mut rng, halted, sp);
            // The corners that random states rarely reach: page and address-space edges,
            // and the accumulator values that carry and test zero.
            if sp == 0 {
                s.pc = [0x0fe, 0x0ff, 0xffe, 0xfff][usize::from(byte0 & 3)];
                s.acc = if byte0 & 4 == 0 { 0 } else { 15 };
            }
            cases.push(Case {
                state: s,
                byte0,
                byte1: rng.next() as u8,
                test: rng.next() & 1 == 1,
            });
        }
    }
    let ours = warrant(SOURCE, &cases).unwrap();
    assert_eq!(ours.len(), 1280);
    for (case, seen) in cases.iter().zip(&ours) {
        assert_eq!(seen, &rust(case, None).unwrap(), "{case:?}");
    }
}

/// `init` and `inv` are not part of the step miter; they are evaluated here.
#[test]
fn init_holds_on_reset_only_and_inv_forbids_a_stack_pointer_of_three() {
    with_doc(models_only(SOURCE).unwrap(), |file, _| {
        let record = |sp: u32, pc: u32| {
            let bits = |width, value| EvalValue::Bits { width, value };
            let mut fields = vec![bits(12, pc), bits(4, 0), EvalValue::Bool(false)];
            fields.extend((0..16).map(|_| bits(4, 0)));
            fields.extend((0..3).map(|_| bits(12, 0)));
            fields.extend([bits(2, sp), EvalValue::Bool(false)]);
            EvalValue::Con {
                ty: "IsaState".into(),
                index: 0,
                ctor: "IsaState".into(),
                record: true,
                fields,
            }
        };
        let limits = CodegenLimits {
            max_depth: 64,
            max_work: 1_000_000,
            max_value_bytes: 1 << 16,
        };
        for (model, sp, pc, want) in [
            ("isa_init", 0, 0, true),
            ("isa_init", 0, 1, false),
            ("isa_init", 1, 0, false),
            ("isa_inv", 2, 7, true),
            ("isa_inv", 3, 0, false),
        ] {
            let body = model_body(file, model);
            let env = HashMap::from([("s", record(sp, pc))]);
            let got = Evaluator::new_hardware(file, limits).eval(body, &env);
            assert_eq!(got.unwrap(), EvalValue::Bool(want), "{model} {sp} {pc}");
        }
        Ok(())
    })
    .unwrap();
}

fn model_body<'x, 'a>(
    file: &'x coding_adventures_warrant_grammar::parser::WarrantFile<'a>,
    name: &str,
) -> &'x Expression<'a> {
    ingot4_warrant::wiring::model(file, name)
        .and_then(|m| m.body.as_ref())
        .expect("a model with a body")
}
