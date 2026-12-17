//! The assembler, `ShaderImage`, the validator (including the counterexample of section 2.5),
//! the error types, and the shape checks of the model.

mod common;

use common::Rng;
use hw_proof::{BvDomain, Concrete};
use ingotg1_isa::assembler::{assemble, disassemble};
use ingotg1_isa::concrete::{lanes_of, pack_states, step_cases, values_of};
use ingotg1_isa::opcodes::{decode, Instr, Op2};
use ingotg1_isa::state::{ArrayInputs, ArrayScalar, ArrayState, LaneInputs, LaneState};
use ingotg1_isa::step::{array_step, done_step, lane_step};
use ingotg1_isa::validate::{validate, Resource, Violation, Warning};
use ingotg1_isa::{AsmError, ImageError, IsaError, ShaderImage};

fn image(src: &str) -> ShaderImage {
    assemble(src).unwrap()
}

// ------------------------------------------------------------------ the validator --

#[test]
fn the_counterexample_of_section_2_5_is_rejected() {
    let bad = image("RDS r0,X; LDI r1,8; CMPLT r0,r1; OUT r0; END");
    assert_eq!(bad.hex(), "D0 98 71 E0 FF");
    assert_eq!(
        validate(&bad),
        Err(Violation::ColourUndefined { at_slot: 4 })
    );
    assert!(validate(&bad).unwrap_err().to_string().contains("slot 4"));
}

#[test]
fn reads_before_define_are_rejected_per_instruction_kind() {
    let r = |src: &str| validate(&image(src));
    let read = |slot, n| {
        Err(Violation::ReadBeforeDefine {
            slot,
            resource: Resource::Reg(n),
        })
    };
    assert_eq!(r("ADD r0,r1; OUT r0; END"), read(0, 0));
    assert_eq!(r("LDI r0,1; ADD r0,r1; OUT r0; END"), read(1, 1));
    assert_eq!(r("SHL r2; OUT r2; END"), read(0, 2));
    assert_eq!(r("OUT r3; END"), read(0, 3));
    assert_eq!(r("LDI r0,1; CMPEQ r0,r2; OUT r0; END"), read(1, 2));
    // MOV reads only rs; LDI and RDS read nothing
    assert!(r("LDI r1,1; MOV r0,r1; OUT r0; END").is_ok());
    assert_eq!(r("MOV r0,r1; OUT r0; END"), read(0, 1));
    assert!(r("RDS r0,Y; OUT r0; END").is_ok());
    let msg = r("OUT r3; END").unwrap_err().to_string();
    assert!(msg.contains("r3") && msg.contains("slot 0"), "{msg}");
}

#[test]
fn a_colour_written_under_m_and_mnot_m_is_defined_at_any_depth() {
    // nested: CMP; CMP; write; MNOT; write  => defined
    let ok = "RDS r0,X; LDI r1,8; LDI r2,1; LDI r3,2; CMPLT r0,r1; CMPLT r2,r0; \
              OUT r2; MNOT; OUT r3; END";
    assert!(validate(&image(ok)).is_ok());
    // a CMP between the two halves breaks the pairing
    let broken = "RDS r0,X; LDI r1,8; LDI r2,1; LDI r3,2; CMPLT r0,r1; OUT r2; \
                  CMPLT r2,r0; MNOT; OUT r3; END";
    assert!(validate(&image(broken)).is_err());
    // so does an MSET
    let msetted = "RDS r0,X; LDI r1,8; LDI r2,1; CMPLT r0,r1; OUT r2; MSET; MNOT; OUT r2; END";
    assert!(validate(&image(msetted)).is_err());
    // two writes under the same polarity are not a pair
    let same = "RDS r0,X; LDI r1,8; LDI r2,1; CMPLT r0,r1; OUT r2; OUT r2; END";
    assert!(validate(&image(same)).is_err());
    // MNOT at depth zero gives an empty mask; MNOT again restores the full one
    let empty = "LDI r0,1; MNOT; OUT r0; MNOT; OUT r0; END";
    assert!(validate(&image(empty)).is_ok());
    let only_empty = "LDI r0,1; MNOT; OUT r0; END";
    assert!(validate(&image(only_empty)).is_err());
}

#[test]
fn registers_defined_by_a_pair_of_writes_may_be_read() {
    let src = "RDS r0,X; LDI r1,8; CMPLT r0,r1; LDI r2,1; MNOT; LDI r2,2; OUT r2; END";
    // r2 defined by the pair, then OUT under MNOT only: c is half-written -> rejected
    assert_eq!(
        validate(&image(src)),
        Err(Violation::ColourUndefined { at_slot: 7 })
    );
    let fine = "RDS r0,X; LDI r1,8; CMPLT r0,r1; LDI r2,1; MNOT; LDI r2,2; MSET; OUT r2; END";
    assert!(validate(&image(fine)).is_ok());
}

#[test]
fn bytes_after_end_padding_and_reserved_bytes() {
    // bytes after END are ignored, even a read of an undefined register
    let after = ShaderImage::new(&[0x83, 0xE0, 0xFF, 0x11, 0xE1]).unwrap();
    assert!(validate(&after).is_ok());
    // the padding byte 0x00 reads r0 undefined but is exempt, with and without an END
    let pad = ShaderImage::new(&[0x00, 0x83, 0xE0, 0x00]).unwrap();
    assert!(validate(&pad).is_ok());
    // no END: c must be defined by slot 15
    let none = image("LDI r0,1; OUT r0");
    assert!(validate(&none).is_ok());
    assert_eq!(
        validate(&image("LDI r0,1")),
        Err(Violation::ColourUndefined { at_slot: 15 })
    );
    assert_eq!(
        validate(&ShaderImage::default()),
        Err(Violation::ColourUndefined { at_slot: 15 })
    );
    // reserved bytes are flagged, not rejected
    let res = ShaderImage::new(&[0x83, 0xE6, 0xE0, 0xFE, 0xFF]).unwrap();
    let report = validate(&res).unwrap();
    assert_eq!(
        report.warnings,
        vec![
            Warning::ReservedByte {
                slot: 1,
                byte: 0xE6
            },
            Warning::ReservedByte {
                slot: 3,
                byte: 0xFE
            }
        ]
    );
    assert_eq!(Resource::Colour.to_string(), "c");
}

// ------------------------------------------------------------------ assembler & image --

#[test]
fn assembler_syntax_forms_and_errors() {
    // newline or `;`, `#` comments, case-insensitive, hex immediates
    let a = image("ldi R0, 0x3\nSWP r0 # a comment ; not an instruction\n\nout r0; End");
    assert_eq!(a.hex(), "83 C3 E0 FF");
    assert_eq!(image("NOP").hex(), "00");
    assert_eq!(image("mset;mnot").hex(), "E4 E5");
    assert_eq!(
        image("rds r2,lane; rds r1,f; rds r1,y; rds r1,x").hex(),
        "DB D6 D5 D4"
    );

    let err = |s: &str| assemble(s).unwrap_err();
    assert_eq!(
        err("FOO r0"),
        AsmError::UnknownMnemonic {
            line: 1,
            text: "FOO".into()
        }
    );
    assert_eq!(
        err("END; ADD r0"),
        AsmError::OperandCount {
            line: 2,
            expected: 2,
            got: 1
        }
    );
    assert_eq!(
        err("SHL"),
        AsmError::OperandCount {
            line: 1,
            expected: 1,
            got: 0
        }
    );
    assert_eq!(
        err("END r0"),
        AsmError::OperandCount {
            line: 1,
            expected: 0,
            got: 1
        }
    );
    assert_eq!(
        err("MSET 1"),
        AsmError::OperandCount {
            line: 1,
            expected: 0,
            got: 1
        }
    );
    assert_eq!(
        err("MNOT 1"),
        AsmError::OperandCount {
            line: 1,
            expected: 0,
            got: 1
        }
    );
    assert_eq!(
        err("NOP 1"),
        AsmError::OperandCount {
            line: 1,
            expected: 0,
            got: 1
        }
    );
    assert_eq!(
        err("OUT"),
        AsmError::OperandCount {
            line: 1,
            expected: 1,
            got: 0
        }
    );
    assert_eq!(
        err("ADD r0,r4"),
        AsmError::BadRegister {
            line: 1,
            text: "r4".into()
        }
    );
    assert_eq!(
        err("LDI r0,16"),
        AsmError::BadImmediate {
            line: 1,
            text: "16".into()
        }
    );
    assert_eq!(
        err("LDI r0,0x10"),
        AsmError::BadImmediate {
            line: 1,
            text: "0x10".into()
        }
    );
    assert_eq!(
        err("LDI r0,zz"),
        AsmError::BadImmediate {
            line: 1,
            text: "zz".into()
        }
    );
    assert_eq!(
        err("RDS r0,Z"),
        AsmError::BadSelector {
            line: 1,
            text: "Z".into()
        }
    );
    for e in [
        err("FOO"),
        err("ADD r0"),
        err("OUT r9"),
        err("LDI r0,99"),
        err("RDS r0,Q"),
    ] {
        assert!(!e.to_string().is_empty());
    }
}

#[test]
fn a_seventeenth_instruction_is_refused_against_the_budget() {
    let sixteen = vec!["MSET"; 16].join(";");
    assert_eq!(assemble(&sixteen).unwrap().len(), 16);
    let seventeen = vec!["MSET"; 17].join(";");
    let e = assemble(&seventeen).unwrap_err();
    assert_eq!(e, AsmError::TooLong { bytes: 17 });
    assert!(e.to_string().contains("17 bytes against a budget of 16"));
    let e = ShaderImage::new(&[0u8; 17]).unwrap_err();
    assert_eq!(e, ImageError::TooLong { bytes: 17 });
    assert!(e.to_string().contains("17 bytes"));
}

#[test]
fn shader_image_accessors_and_padding() {
    let img = ShaderImage::new(&[0x83, 0xFF]).unwrap();
    assert_eq!((img.len(), img.is_empty()), (2, false));
    assert_eq!(img.slot(0), 0x83);
    assert_eq!(img.slot(16), 0x83); // the slot counter wraps
    assert_eq!(img.slot(5), 0x00); // padding
    assert_eq!(img.slots()[..3], [0x83, 0xFF, 0x00]);
    assert_eq!(img.written(), &[0x83, 0xFF]);
    assert_eq!(img.hex(), "83 FF");
    assert_eq!(img.rom_image()[15], 0x83);
    assert!(ShaderImage::default().is_empty());
    assert_eq!(
        ShaderImage::from_rom_image(&[0u8; 16]),
        ShaderImage::default()
    );
}

#[test]
fn disassembly_round_trips_every_defined_byte() {
    for b in 0..=255u8 {
        let text = disassemble(&[b]);
        match decode(b) {
            Instr::Nop(_) => assert!(text.starts_with("NOP"), "{text}"),
            _ => {
                let back = assemble(&text).unwrap();
                assert_eq!(back.written(), &[b], "{b:#04X} -> {text}");
            }
        }
    }
    assert_eq!(
        decode(0x71),
        Instr::Two {
            op: Op2::CmpLt,
            rd: 0,
            rs: 1
        }
    );
    assert_eq!(Instr::Mset.text(), "MSET");
    assert_eq!(Instr::Mnot.text(), "MNOT");
}

#[test]
fn instruction_read_and_write_sets() {
    assert_eq!(decode(0x51).reads(), vec![0, 1]);
    assert_eq!(decode(0x01).reads(), vec![1]); // MOV reads only rs
    assert_eq!(decode(0x62).reads(), vec![0, 2]);
    assert!(decode(0x83).reads().is_empty());
    assert_eq!(decode(0xC3).reads(), vec![0]);
    assert_eq!(decode(0xE3).reads(), vec![3]);
    assert!(decode(0xE4).reads().is_empty());
    assert_eq!(decode(0x51).writes_reg(), Some(0));
    assert_eq!(decode(0x71).writes_reg(), None);
    assert_eq!(decode(0xB3).writes_reg(), Some(3));
    assert_eq!(decode(0xE3).writes_reg(), None);
}

// ------------------------------------------------------------------ the model's shapes --

fn zero_lane(d: &mut Concrete) -> LaneState<Vec<u64>> {
    LaneState {
        r: std::array::from_fn(|_| d.constant(8, 0)),
        moff: d.constant(1, 0),
        c: d.constant(6, 0),
        d: d.constant(6, 0),
    }
}

fn lane_inputs(d: &mut Concrete, byte: u128) -> LaneInputs<Vec<u64>> {
    LaneInputs {
        byte: d.constant(8, byte),
        t: d.constant(4, 3),
        x: d.constant(8, 0),
        y: d.constant(8, 0),
        f: d.constant(8, 0),
        lane: d.constant(8, 0),
    }
}

#[test]
fn lane_step_refuses_wrongly_shaped_values() {
    let mut d = Concrete::new();
    let good = zero_lane(&mut d);
    let done = d.constant(1, 0);
    let inp = lane_inputs(&mut d, 0x83);
    assert!(lane_step(&mut d, &good, &done, &inp).is_ok());

    let shape = |what: &'static str, expected, got| IsaError::Shape {
        what,
        expected,
        got,
    };
    let mut s = good.clone();
    s.r[2] = d.constant(7, 0);
    assert_eq!(
        lane_step(&mut d, &s, &done, &inp),
        Err(shape("register", 8, 7))
    );
    let mut s = good.clone();
    s.moff = d.constant(2, 0);
    assert_eq!(lane_step(&mut d, &s, &done, &inp), Err(shape("moff", 1, 2)));
    let mut s = good.clone();
    s.c = d.constant(5, 0);
    assert_eq!(lane_step(&mut d, &s, &done, &inp), Err(shape("c", 6, 5)));
    let mut s = good.clone();
    s.d = d.constant(8, 0);
    assert_eq!(lane_step(&mut d, &s, &done, &inp), Err(shape("d", 6, 8)));
    let bad_done = d.constant(2, 0);
    assert_eq!(
        lane_step(&mut d, &good, &bad_done, &inp),
        Err(shape("done", 1, 2))
    );

    type Field = fn(&mut LaneInputs<Vec<u64>>) -> &mut Vec<u64>;
    let fields: [(&'static str, usize, Field); 6] = [
        ("byte", 8, |i| &mut i.byte),
        ("t", 4, |i| &mut i.t),
        ("x", 8, |i| &mut i.x),
        ("y", 8, |i| &mut i.y),
        ("f", 8, |i| &mut i.f),
        ("lane", 8, |i| &mut i.lane),
    ];
    for (name, width, field) in fields {
        let mut i = inp.clone();
        *field(&mut i) = d.constant(width + 1, 0);
        assert_eq!(
            lane_step(&mut d, &good, &done, &i),
            Err(shape(name, width, width + 1))
        );
    }
}

#[test]
fn done_step_and_array_step_refuse_bad_shapes_and_faulted_domains() {
    let mut d = Concrete::new();
    let (done, t, byte) = (d.constant(1, 0), d.constant(4, 0), d.constant(8, 0xFF));
    let n = done_step(&mut d, &done, &t, &byte).unwrap();
    assert_eq!(values_of(&n, 1).unwrap(), vec![1]);
    let wide = d.constant(2, 0);
    assert!(done_step(&mut d, &wide, &t, &byte).is_err());
    assert!(done_step(&mut d, &done, &wide, &byte).is_err());
    assert!(done_step(&mut d, &done, &t, &wide).is_err());

    let lane = zero_lane(&mut d);
    let state = ArrayState {
        lanes: std::array::from_fn(|_| lane.clone()),
        done: d.constant(1, 0),
    };
    let inp = ArrayInputs {
        byte: d.constant(8, 0),
        t: d.constant(4, 0),
        g: d.constant(5, 0), // should be 6 bits
        y: d.constant(8, 0),
        f: d.constant(8, 0),
    };
    assert!(matches!(
        array_step(&mut d, &state, &inp),
        Err(IsaError::Shape { what: "g", .. })
    ));
    // a bad byte width inside a lane is reported through the array step
    let inp = ArrayInputs {
        byte: d.constant(7, 0),
        t: d.constant(4, 0),
        g: d.constant(6, 0),
        y: d.constant(8, 0),
        f: d.constant(8, 0),
    };
    assert!(array_step(&mut d, &state, &inp).is_err());

    // a domain that already faulted refuses the step with the fault
    let mut faulted = Concrete::new();
    let lane = zero_lane(&mut faulted);
    let done = faulted.constant(1, 0);
    let inp = lane_inputs(&mut faulted, 0x83);
    let (t, byte) = (faulted.constant(4, 0), faulted.constant(8, 0));
    let a = faulted.constant(3, 0);
    let b = faulted.constant(4, 0);
    let _ = faulted.and(&a, &b); // width mismatch: the sticky fault
    let e = lane_step(&mut faulted, &lane, &done, &inp).unwrap_err();
    assert!(matches!(e, IsaError::Domain(_)));
    assert!(e.to_string().contains("faulted"));
    assert!(matches!(
        done_step(&mut faulted, &done, &t, &byte),
        Err(IsaError::Domain(_))
    ));
}

#[test]
fn packing_limits_and_errors() {
    assert!(matches!(
        lanes_of(8, &[0; 65]),
        Err(IsaError::TooManyLanes { got: 65 })
    ));
    assert!(matches!(lanes_of(65, &[0]), Err(IsaError::Shape { .. })));
    assert!(matches!(
        values_of(&vec![0; 8], 65),
        Err(IsaError::TooManyLanes { got: 65 })
    ));
    assert!(matches!(
        values_of(&vec![0; 65], 1),
        Err(IsaError::Shape { .. })
    ));
    assert!(pack_states(&vec![ArrayScalar::default(); 65]).is_err());
    let e = step_cases(&vec![(ArrayScalar::default(), Default::default()); 65]).unwrap_err();
    assert!(e.to_string().contains("65"));
    let e = IsaError::Shape {
        what: "x",
        expected: 8,
        got: 9,
    };
    assert_eq!(e.to_string(), "x is 9 bits wide, expected 8");
    // a round trip through the bit-sliced form
    let mut rng = Rng(3);
    let v: Vec<u64> = (0..64).map(|_| u64::from(rng.byte())).collect();
    assert_eq!(values_of(&lanes_of(8, &v).unwrap(), 64).unwrap(), v);
    let states: Vec<ArrayScalar> = (0..64).map(|_| common::random_state(&mut rng)).collect();
    let packed = pack_states(&states).unwrap();
    assert_eq!(
        ingotg1_isa::concrete::unpack_states(&packed, 64).unwrap(),
        states
    );
}

#[test]
fn resource_display_and_closed_form_corners() {
    assert_eq!(Resource::Reg(2).to_string(), "r2");
    use ingotg1_isa::reference::{closed_form, Golden};
    assert_eq!(closed_form(Golden::S5, 250, 0, 10), 1); // (250 + 10) mod 256 = 4, >> 2
    assert_eq!(closed_form(Golden::S2, 159, 0, 0), 31);
    assert_eq!(closed_form(Golden::T2, 13, 0, 0), 0);
    assert_eq!(closed_form(Golden::T2, 14, 0, 0), 63);
    assert_eq!(closed_form(Golden::T2, 96, 0, 0), 0);
    assert_eq!(closed_form(Golden::S6, 81, 0, 0), 3);
}

#[test]
fn unpack_refuses_a_huge_case_count_without_allocating() {
    let st = pack_states(&[ArrayScalar::default()]).unwrap();
    let e = ingotg1_isa::concrete::unpack_states(&st, usize::MAX).unwrap_err();
    assert_eq!(e, IsaError::TooManyLanes { got: usize::MAX });
}

#[test]
fn hand_built_instructions_with_wide_register_fields_do_not_panic() {
    use ingotg1_isa::interp::step;
    use ingotg1_isa::state::Clock;
    // reads()/writes_reg() of an out-of-range field are masked like encode does
    let wide = Instr::Two {
        op: Op2::Add,
        rd: 7,
        rs: 6,
    };
    assert_eq!(wide.reads(), vec![3, 2]);
    assert_eq!(wide.writes_reg(), Some(3));
    assert_eq!(Instr::Out { rs: 5 }.reads(), vec![1]);
    // the interpreter indexes by the byte, which cannot be wide; the encoded form agrees
    let mut s = ArrayScalar::default();
    step(
        &mut s,
        &Clock {
            byte: ingotg1_isa::encode(wide),
            t: 1,
            ..Clock::default()
        },
    );
    // the validator never indexes past r3 either
    assert!(validate(&image("LDI r3,1; OUT r3; END")).is_ok());
}

#[test]
fn from_rom_image_round_trips_up_to_trailing_zero_padding() {
    let img = ShaderImage::new(&[0x83, 0xE0, 0x00, 0x00]).unwrap();
    let back = ShaderImage::from_rom_image(&img.rom_image());
    assert_eq!(back.len(), 2); // the explicit trailing zeros are padding again
    assert_eq!(back.slots(), img.slots());
    assert_eq!(back.rom_image(), img.rom_image());
}
