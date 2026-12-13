//! The rules of `ISA-ingot4-step-model.md`, one test each, against hand-computed answers; and
//! the hostile inputs: every one of the 256 first bytes, halted machines, bad widths, bad shapes.

mod common;
use common::*;
use cpu_lockstep::ArchState;
use hw_proof::{BvDomain, Concrete};
use ingot4_isa::concrete::{
    lanes_of, pack_cases, pack_states, reset_state, step_cases, step_scalar, unpack_states,
    values_of, Case, LANES,
};
use ingot4_isa::opcodes::{decode, length, mnemonic, DEFINED_BYTES};
use ingot4_isa::state::{field_widths, State, FIELD_COUNT, FIELD_NAMES};
use ingot4_isa::step::{output_names, output_widths};
use ingot4_isa::{Defect, Isa, IsaError, MAX_WIDTH, MIN_WIDTH};

fn run(w: usize, state: ArchState, b0: u8, b1: u8, test: bool) -> (ArchState, u8) {
    let isa = Isa::new(w).unwrap();
    step_scalar(
        &isa,
        &Case {
            state,
            byte0: b0,
            byte1: b1,
            test,
        },
        None,
    )
    .unwrap()
}

fn st() -> ArchState {
    ArchState::default()
}

// ------------------------------------------------------------- the opcode table ----------

#[test]
fn the_table_has_21_opcodes_and_163_defined_bytes() {
    let defined: Vec<u8> = (0..=255u8).filter(|&b| decode(b).is_some()).collect();
    assert_eq!(defined.len(), DEFINED_BYTES);
    assert_eq!(DEFINED_BYTES, 163);
    let mut words: Vec<&str> = defined.iter().map(|&b| mnemonic(b)).collect();
    words.sort_unstable();
    words.dedup();
    assert_eq!(words.len(), 21, "{words:?}");
    assert_eq!(mnemonic(0x6F), "NOP");
    assert_eq!(length(0x6F), 1);
    assert_eq!(length(0x1A), 2);
}

#[test]
fn all_256_first_bytes_have_the_length_and_effect_the_table_says() {
    let mut rng = Rng(5);
    for w in [8usize, 12] {
        for b0 in 0..=255u8 {
            for _ in 0..40 {
                let b1 = rng.next() as u8;
                let case = random_case(&mut rng, w, b0, b1);
                let (next, used) = run(w, case.state, b0, case.byte1, rng.bit());
                assert_eq!(used, length(b0), "{b0:#04x}");
                if decode(b0).is_none() {
                    // PF46 4.3 tier D, 6.4: a one-byte NOP. Nothing but the PC moves.
                    let mut want = case.state;
                    want.pc = (want.pc + 1) & (((1u32 << w) - 1) as u16);
                    assert_eq!(next, want, "undefined {b0:#04x}");
                }
            }
        }
    }
}

#[test]
fn a_halted_machine_holds_whatever_the_bytes_are() {
    let mut rng = Rng(6);
    for w in [8usize, 10, 12] {
        for b0 in 0..=255u8 {
            let mut s = random_state(&mut rng, w);
            s.halted = true;
            let (next, used) = run(w, s, b0, rng.next() as u8, rng.bit());
            assert_eq!((next, used), (s, 0), "{b0:#04x} W={w}");
        }
    }
}

// ------------------------------------------------------------- instruction rules ----------

#[test]
fn each_instruction_does_what_the_spec_table_says() {
    // ADD (PF46 4.2 row 4): 9 + 8 + 1 = 18 -> acc 2, cy 1.
    let mut s = st();
    s.acc = 9;
    s.regs[3] = 8;
    s.carry = true;
    let (n, u) = run(12, s, 0x83, 0, false);
    assert_eq!((n.acc, n.carry, n.pc, u), (2, true, 1, 1));
    // SUB (row 5 and 6.2): 5 - 3, cy 0 (borrow in): 0101 + 1100 + 1 = 1 0010 -> acc 2 cy 1.
    s.acc = 5;
    s.regs[3] = 3;
    s.carry = false;
    let (n, _) = run(12, s, 0x93, 0, false);
    assert_eq!((n.acc, n.carry), (2, true));
    // 3 - 5: 0011 + 1010 + 1 = 0 1110 -> acc 14, cy 0 (borrow).
    s.acc = 3;
    s.regs[3] = 5;
    let (n, _) = run(12, s, 0x93, 0, false);
    assert_eq!((n.acc, n.carry), (14, false));
    // IAC (row 6): 15 -> 0 with carry.
    s.acc = 15;
    let (n, _) = run(12, s, 0xF2, 0, false);
    assert_eq!((n.acc, n.carry), (0, true));
    // TCS (row 8): 9 + cy, cy cleared.
    for (cy, acc) in [(false, 9), (true, 10)] {
        s.carry = cy;
        let (n, _) = run(12, s, 0xF9, 0, false);
        assert_eq!((n.acc, n.carry), (acc, false));
    }
    // RAL / RAR rotate {cy, acc} (4.3 A2): acc=1001 cy=0.
    s.acc = 0b1001;
    s.carry = false;
    let (n, _) = run(12, s, 0xF5, 0, false);
    assert_eq!((n.acc, n.carry), (0b0010, true));
    let (n, _) = run(12, s, 0xF6, 0, false);
    assert_eq!((n.acc, n.carry), (0b0100, true));
    // XCH (row 3), LD (row 2), LDM (row 1), CMA, CLB, CLC, CMC, TCC.
    s.acc = 7;
    s.regs[9] = 12;
    let (n, _) = run(12, s, 0xB9, 0, false);
    assert_eq!((n.acc, n.regs[9]), (12, 7));
    let (n, _) = run(12, s, 0xA9, 0, false);
    assert_eq!((n.acc, n.regs[9]), (12, 12));
    let (n, _) = run(12, s, 0xDA, 0, false);
    assert_eq!(n.acc, 10);
    let (n, _) = run(12, s, 0xF4, 0, false);
    assert_eq!(n.acc, 8);
    s.carry = true;
    let (n, _) = run(12, s, 0xF0, 0, false);
    assert_eq!((n.acc, n.carry), (0, false));
    let (n, _) = run(12, s, 0xF1, 0, false);
    assert_eq!((n.acc, n.carry), (7, false));
    let (n, _) = run(12, s, 0xF3, 0, false);
    assert!(!n.carry);
    let (n, _) = run(12, s, 0xF7, 0, false);
    assert_eq!((n.acc, n.carry), (1, false));
    // FIM P3,0xA5 (row 9): R6 = 0xA, R7 = 5; two bytes.
    let (n, u) = run(12, st(), 0x26, 0xA5, false);
    assert_eq!((n.regs[6], n.regs[7], n.pc, u), (0xA, 5, 2, 2));
    // NOP, HLT (row 14: PC advances past the HLT byte).
    let (n, u) = run(12, st(), 0x00, 0, false);
    assert_eq!((n.pc, n.halted, u), (1, false, 1));
    let (n, u) = run(12, st(), 0x01, 0, false);
    assert_eq!((n.pc, n.halted, u), (1, true, 1));
}

#[test]
fn jcn_truth_table_with_the_live_test_pin() {
    // PF46 4.2: taken = c3 XOR ((c2 AND acc==0) OR (c1 AND cy) OR (c0 AND test)). Independent
    // spelling: an explicit table of which tests are selected.
    for cond in 0..16u8 {
        for acc in [0u8, 1, 15] {
            for cy in [false, true] {
                for test in [false, true] {
                    let mut selected = false;
                    if cond & 4 != 0 {
                        selected |= acc == 0;
                    }
                    if cond & 2 != 0 {
                        selected |= cy;
                    }
                    if cond & 1 != 0 {
                        selected |= test;
                    }
                    let taken = if cond & 8 != 0 { !selected } else { selected };
                    let mut s = st();
                    s.pc = 0x120;
                    s.acc = acc;
                    s.carry = cy;
                    let (n, u) = run(12, s, 0x10 | cond, 0x77, test);
                    assert_eq!(u, 2);
                    assert_eq!(
                        n.pc,
                        if taken { 0x177 } else { 0x122 },
                        "{cond:#x} {acc} {cy} {test}"
                    );
                }
            }
        }
    }
}

#[test]
fn jcn_page_is_the_page_of_the_next_instruction() {
    // PF46 6.1: a JCN at 0x0FE has its next instruction on page 1.
    let mut s = st();
    s.pc = 0x0FE;
    let (n, _) = run(12, s, 0x14, 0x33, false); // acc == 0: taken
    assert_eq!(n.pc, 0x133);
    // At the very end of the address space the page wraps to 0.
    s.pc = 0xFFE;
    let (n, _) = run(12, s, 0x14, 0x33, false);
    assert_eq!(n.pc, 0x033);
    // W = 8: no page field at all.
    s.pc = 0xFE;
    let (n, _) = run(8, s, 0x14, 0x33, false);
    assert_eq!(n.pc, 0x33);
}

#[test]
fn jumps_drop_target_bits_above_w() {
    // PF46d D6: JUN 0xF12 at W = 8 is JUN 0x12; at W = 10 it is 0x312.
    let (n, _) = run(8, st(), 0x4F, 0x12, false);
    assert_eq!(n.pc, 0x12);
    let (n, _) = run(10, st(), 0x4F, 0x12, false);
    assert_eq!(n.pc, 0x312);
    let (n, _) = run(12, st(), 0x4F, 0x12, false);
    assert_eq!(n.pc, 0xF12);
    // JMS pushes pc+2 modulo 2^W.
    let mut s = st();
    s.pc = 0xFF;
    let (n, _) = run(8, s, 0x5F, 0x12, false);
    assert_eq!((n.pc, n.stack[0], n.stack_ptr), (0x12, 1, 1));
}

#[test]
fn the_pc_wraps_at_two_to_the_w() {
    for (w, last) in [(8usize, 0xFFu16), (9, 0x1FF), (12, 0xFFF)] {
        let mut s = st();
        s.pc = last;
        let (n, _) = run(w, s, 0x00, 0, false);
        assert_eq!(n.pc, 0, "NOP at the last address, W={w}");
        let (n, _) = run(w, s, 0x25 - 1, 0, false); // FIM P2 (0x24): two bytes
        assert_eq!(n.pc, 1, "FIM at the last address, W={w}");
    }
}

// ------------------------------------------------------------------- the stack ----------

#[test]
fn the_stack_is_three_deep_and_wraps_silently() {
    let isa = Isa::new(12).unwrap();
    let mut s = st();
    // Four nested calls: the fourth overwrites the oldest return address.
    let mut rom = vec![0u8; 0x400];
    for (i, target) in [0x100u16, 0x200, 0x300, 0x3F0].iter().enumerate() {
        let at = [0usize, 0x100, 0x200, 0x300][i];
        rom[at] = 0x50 | (target >> 8) as u8;
        rom[at + 1] = *target as u8;
    }
    for _ in 0..4 {
        let pc = usize::from(s.pc);
        let case = Case {
            state: s,
            byte0: rom[pc],
            byte1: rom[pc + 1],
            test: false,
        };
        s = step_scalar(&isa, &case, None).unwrap().0;
    }
    // Pushes of 2, 0x102, 0x202, 0x302: slot 0 was overwritten by the fourth.
    assert_eq!(s.stack, [0x302, 0x102, 0x202]);
    assert_eq!(s.stack_ptr, 1);
    // Four returns pop 0x302, 0x202, 0x102, then the wrapped slot again.
    let mut popped = Vec::new();
    for _ in 0..4 {
        let (n, _) = run(12, s, 0xC3, 0, false);
        assert_eq!(n.acc, 3);
        popped.push(n.pc);
        s = n;
    }
    assert_eq!(popped, [0x302, 0x202, 0x102, 0x302]);
    // BBL on an empty stack pops slot 2 (the pointer wraps below 0), like the oracles.
    let mut e = st();
    e.stack = [10, 20, 30];
    let (n, _) = run(12, e, 0xC0, 0, false);
    assert_eq!((n.pc, n.stack_ptr), (30, 2));
}

#[test]
fn sp_equal_to_3_is_as_built() {
    // ISA-ingot4-step-model.md 3.1: indexes like 2; a push writes slot 2 and sets sp 0;
    // a pop reads slot 1 and sets sp 2. (Outside Inv; the oracles reject sp >= 3.)
    let mut s = st();
    s.stack = [10, 20, 30];
    s.stack_ptr = 3;
    s.pc = 0x40;
    let (n, _) = run(12, s, 0x51, 0x00, false); // JMS 0x100
    assert_eq!((n.stack, n.stack_ptr, n.pc), ([10, 20, 0x42], 0, 0x100));
    let (n, _) = run(12, s, 0xC5, 0, false); // BBL 5
    assert_eq!((n.pc, n.stack_ptr, n.acc), (20, 2, 5));
}

// --------------------------------------------------------------- packing and shapes ----------

#[test]
fn packing_round_trips_and_masks_to_the_architectural_width() {
    let isa = Isa::new(8).unwrap();
    let mut s = st();
    s.acc = 0x1F; // wider than 4 bits: masked on the way in
    s.regs[2] = 0x2A;
    s.pc = 0x1234;
    s.stack = [0x1FF, 2, 3];
    s.stack_ptr = 0xFF;
    let back = unpack_states(&pack_states(&isa, &[s, st()]).unwrap(), 2).unwrap();
    assert_eq!(back[0].acc, 0xF);
    assert_eq!(back[0].regs[2], 0xA);
    assert_eq!(back[0].pc, 0x34);
    assert_eq!(back[0].stack, [0xFF, 2, 3]);
    assert_eq!(back[0].stack_ptr, 3);
    assert_eq!(back[1], st());
    assert_eq!(reset_state(), ArchState::default());
    // lanes_of / values_of
    let l = lanes_of(3, &[5, 2, 7]).unwrap();
    assert_eq!(l, vec![0b101, 0b110, 0b101]);
    assert_eq!(values_of(&l, 3).unwrap(), vec![5, 2, 7]);
}

#[test]
fn more_than_64_cases_are_chunked_and_one_batch_cannot_exceed_64() {
    let isa = Isa::new(12).unwrap();
    let cases: Vec<Case> = (0..200)
        .map(|i| Case {
            state: st(),
            byte0: 0xD0 | (i % 16) as u8,
            byte1: 0,
            test: false,
        })
        .collect();
    let out = step_cases(&isa, &cases, None).unwrap();
    assert_eq!(out.len(), 200);
    for (i, (n, u)) in out.iter().enumerate() {
        assert_eq!((n.acc, *u), ((i % 16) as u8, 1));
    }
    let states = vec![st(); LANES + 1];
    assert_eq!(
        pack_states(&isa, &states).err(),
        Some(IsaError::TooManyLanes { got: 65 })
    );
    assert!(pack_cases(&isa, &cases[..64]).is_ok());
    assert!(pack_cases(&isa, &cases).is_err());
}

#[test]
fn bad_widths_and_shapes_are_refused_not_panicked() {
    for w in [0usize, 1, 7, 13, 16, 64, usize::MAX] {
        assert_eq!(Isa::new(w).err(), Some(IsaError::BadWidth { width: w }));
    }
    for w in MIN_WIDTH..=MAX_WIDTH {
        assert_eq!(Isa::new(w).unwrap().width(), w);
    }
    let isa = Isa::new(12).unwrap();
    let mut d = Concrete::new();
    let good = State::<Vec<u64>>::reset(&mut d, 12);
    let b8 = d.constant(8, 0);
    let b1 = d.constant(1, 0);
    assert!(isa.step(&mut d, &good, &b8, &b8, &b1).is_ok());
    // Each input and each state field with the wrong width.
    let b7 = d.constant(7, 0);
    for (what, r) in [
        ("byte0", isa.step(&mut d, &good, &b7, &b8, &b1)),
        ("byte1", isa.step(&mut d, &good, &b8, &b7, &b1)),
        ("test", isa.step(&mut d, &good, &b8, &b8, &b8)),
    ] {
        match r {
            Err(IsaError::Shape { what: got, .. }) => assert_eq!(got, what),
            other => panic!("{what}: {other:?}"),
        }
    }
    for i in 0..FIELD_COUNT {
        let mut fields: Vec<Vec<u64>> = good.fields().into_iter().cloned().collect();
        fields[i] = vec![0; field_widths(12)[i] + 1];
        let bad = State::from_fields(fields).unwrap();
        match isa.step(&mut d, &bad, &b8, &b8, &b1) {
            Err(IsaError::Shape { what, .. }) => assert_eq!(what, FIELD_NAMES[i]),
            other => panic!("{i}: {other:?}"),
        }
    }
    // A state with the wrong number of registers or stack slots.
    let mut short = good.clone();
    short.regs.pop();
    assert!(matches!(
        isa.step(&mut d, &short, &b8, &b8, &b1),
        Err(IsaError::FieldCount { .. })
    ));
    assert!(matches!(
        State::<Vec<u64>>::from_fields(vec![]),
        Err(IsaError::FieldCount {
            expected: 24,
            got: 0
        })
    ));
    // The right total of 24 fields but the wrong split between registers and slots (found by
    // the security review: before the split was checked, both of these panicked in the step).
    let reg = d.constant(field_widths(12)[3], 0);
    let mut seventeen = good.clone(); // 17 registers, 2 slots
    seventeen.regs.push(reg);
    seventeen.stack.pop();
    let mut no_regs = good.clone(); // 0 registers, 19 slots
    let mut all: Vec<Vec<u64>> = std::mem::take(&mut no_regs.regs);
    all.append(&mut no_regs.stack);
    no_regs.stack = all;
    for (bad, what, expected, got) in [(&seventeen, "regs", 16, 17), (&no_regs, "regs", 16, 0)] {
        let want = IsaError::SlotCount {
            what,
            expected,
            got,
        };
        assert_eq!(bad.check_slots(), Err(want.clone()));
        assert_eq!(bad.check(&d, 12), Err(want.clone()));
        assert_eq!(
            isa.step(&mut d, bad, &b8, &b8, &b1).err(),
            Some(want.clone())
        );
        assert_eq!(
            want.to_string(),
            format!("a state has {expected} {what} entries, got {got}")
        );
    }
    assert_eq!(seventeen.fields().len(), FIELD_COUNT);
    assert_eq!(no_regs.fields().len(), FIELD_COUNT);
    // 16 registers and 2 slots: the total (23) is refused first, and `check_slots` alone
    // names the stack.
    let mut two_slots = good.clone();
    two_slots.stack.pop();
    assert!(matches!(
        two_slots.check(&d, 12),
        Err(IsaError::FieldCount { got: 23, .. })
    ));
    assert_eq!(
        two_slots.check_slots(),
        Err(IsaError::SlotCount {
            what: "stack",
            expected: 3,
            got: 2
        })
    );
    // The state of the wrong PC width for the model.
    let narrow = State::<Vec<u64>>::reset(&mut d, 8);
    assert!(isa.step(&mut d, &narrow, &b8, &b8, &b1).is_err());
}

#[test]
fn a_faulted_domain_is_an_error_not_a_wrong_answer() {
    let isa = Isa::new(12).unwrap();
    let mut d = Concrete::new();
    let good = State::<Vec<u64>>::reset(&mut d, 12);
    let b8 = d.constant(8, 0);
    let b1 = d.constant(1, 0);
    // Misuse the domain once: a slice outside its value sets the sticky fault.
    let _ = d.slice(&b8, 20, 0);
    assert!(d.fault().is_some());
    match isa.step(&mut d, &good, &b8, &b8, &b1) {
        Err(IsaError::Domain(_)) => {}
        other => panic!("{other:?}"),
    }
}

#[test]
fn errors_say_what_is_wrong() {
    let all = [
        IsaError::BadWidth { width: 7 },
        IsaError::Shape {
            what: "pc",
            expected: 12,
            got: 8,
        },
        IsaError::FieldCount {
            expected: 24,
            got: 3,
        },
        IsaError::TooManyLanes { got: 65 },
        IsaError::Domain(hw_proof::DomainFault::NotOneBit { op: "mux", got: 2 }),
    ];
    let text: Vec<String> = all.iter().map(ToString::to_string).collect();
    assert!(text[0].contains('7') && text[0].contains("8..=12"));
    assert!(text[1].contains("pc") && text[1].contains("12"));
    assert!(text[2].contains("24"));
    assert!(text[3].contains("65"));
    assert!(text[4].contains("mux"));
    let _: &dyn std::error::Error = &all[0];
}

#[test]
fn output_layout_is_the_state_then_consumed_clocks_done() {
    assert_eq!(output_widths(12).len(), FIELD_COUNT + 3);
    assert_eq!(
        output_widths(12).iter().sum::<usize>(),
        12 + 4 + 1 + 64 + 36 + 2 + 1 + 2 + 2 + 1
    );
    assert_eq!(output_names().last(), Some(&"done_1"));
    assert_eq!(output_names().len(), FIELD_COUNT + 3);
}

#[test]
fn the_defect_list_is_well_formed() {
    let mut labels: Vec<&str> = Defect::ALL.iter().map(|d| d.label()).collect();
    labels.sort_unstable();
    labels.dedup();
    assert_eq!(labels.len(), Defect::ALL.len(), "labels are distinct");
    // A broken rule is still a total function: run every defect on every first byte.
    let isa = Isa::new(12).unwrap();
    let mut rng = Rng(8);
    for d in Defect::ALL {
        for b0 in 0..=255u8 {
            let b1 = rng.next() as u8;
            let c = random_case(&mut rng, 12, b0, b1);
            assert!(step_scalar(&isa, &c, Some(d)).is_ok());
        }
    }
}

// ---- clocks, done_1 and the fetch addresses (VER18 sections 5.6 and 12.4) -----------------

#[test]
fn clocks_are_max_of_consumed_and_one_and_done_1_says_one_clock() {
    use ingot4_isa::concrete::step_one;
    let isa = Isa::new(12).unwrap();
    let mut rng = Rng(0xC10C);
    for b0 in 0..=255u8 {
        for halted in [false, true] {
            let mut c = random_case(&mut rng, 12, b0, 0x5A);
            c.state.halted = halted;
            let o = step_one(&isa, &c, None).unwrap();
            assert_eq!(
                o.clocks,
                o.consumed.max(1),
                "byte {b0:#04x} halted {halted}"
            );
            assert_eq!(o.consumed == 0, halted);
            // done_1 is a function of the same two bits.
            let mut d = hw_proof::Concrete::new();
            let batch = pack_cases(&isa, &[c]).unwrap();
            let r = isa
                .step(
                    &mut d,
                    &batch.state,
                    &batch.byte0,
                    &batch.byte1,
                    &batch.test,
                )
                .unwrap();
            assert_eq!(values_of(&r.done_1, 1).unwrap()[0] == 1, o.clocks != 2);
        }
    }
}

#[test]
fn fetch_addresses_are_pc_then_pc_plus_one_and_pc_when_halted() {
    use ingot4_isa::concrete::fetch_addresses_scalar;
    for w in 8..=12usize {
        let isa = Isa::new(w).unwrap();
        let top = ((1u32 << w) - 1) as u16;
        for pc in [0u16, 1, 0x7F, 0xFF & top, top - 1, top] {
            let mut s = ArchState {
                pc,
                ..ArchState::default()
            };
            assert_eq!(
                fetch_addresses_scalar(&isa, &s).unwrap(),
                (pc, pc.wrapping_add(1) & top),
                "W={w} pc={pc:#x}"
            );
            s.halted = true;
            assert_eq!(fetch_addresses_scalar(&isa, &s).unwrap(), (pc, pc));
        }
    }
}

// ---- hostile packing: the crate promises never to panic on caller input (L1) --------------

#[test]
fn lane_packing_refuses_what_would_shift_out_of_range() {
    use ingot4_isa::IsaError;
    let sixty_five = vec![1u64; 65];
    assert_eq!(
        lanes_of(4, &sixty_five).err(),
        Some(IsaError::TooManyLanes { got: 65 })
    );
    assert!(matches!(
        lanes_of(65, &[1]),
        Err(IsaError::Shape {
            what: "lane width",
            ..
        })
    ));
    assert!(lanes_of(64, &[u64::MAX; 64]).is_ok());
    let wide: hw_proof::Lanes = vec![0; 65];
    assert!(matches!(
        values_of(&wide, 1),
        Err(IsaError::Shape {
            what: "lane width",
            ..
        })
    ));
    assert_eq!(
        values_of(&vec![0; 4], 65).err(),
        Some(IsaError::TooManyLanes { got: 65 })
    );
    let isa = Isa::new(8).unwrap();
    let packed = pack_states(&isa, &[st()]).unwrap();
    assert_eq!(
        unpack_states(&packed, 65).err(),
        Some(IsaError::TooManyLanes { got: 65 })
    );
    // Exactly 64 is fine, and a full 64-bit width round-trips.
    assert_eq!(unpack_states(&packed, 64).unwrap().len(), 64);
    // A mis-split state is refused, not zero-filled or truncated.
    let mut split = packed.clone();
    let extra = split.stack.pop().unwrap();
    split.regs.push(extra);
    assert_eq!(
        unpack_states(&split, 64).err(),
        Some(IsaError::SlotCount {
            what: "regs",
            expected: 16,
            got: 17
        })
    );
    let l = lanes_of(64, &[u64::MAX, 0, 1 << 63]).unwrap();
    assert_eq!(values_of(&l, 3).unwrap(), vec![u64::MAX, 0, 1 << 63]);
}
