//! G1-08: the per-clock 4-lane lock-step.
//!
//! * The acceptance of the slice: model = netlist = plain interpreter = closed form on all
//!   goldens at several `f` (clean and dirty starts, four lines each, every flop and pin on
//!   every clock).
//! * Past-`END`, hold, random and timing-directed batches.
//! * The report: clock, scenario, GPU lane, sides, pin versus state, reset versus run.
//! * The refusals: bad layouts, wrong simulators, a deliberately wrong golden.

mod common;

use common::*;
use ingotg1_isa::reference::Golden;
use ingotg1_lockstep::beam::Beam;
use ingotg1_lockstep::corpus;
use ingotg1_lockstep::mirror::Field;
use ingotg1_lockstep::mutation::{first_divergence, Fault};
use ingotg1_lockstep::scenario::{Batch, Hold};
use ingotg1_lockstep::{Kind, Layout, LockstepError, Phase, Reference, Side};
use ingotg1_netlist::{build_top, TopGpu};

#[test]
fn every_golden_at_several_f_agrees_four_ways_on_every_flop_and_pin_of_every_clock() {
    let chip = chip();
    let mut pixels = 0;
    let mut scenarios = 0;
    let mut dirty = 0;
    for batch in corpus::acceptance().unwrap() {
        scenarios += batch.scenarios.len();
        dirty += batch.scenarios.iter().filter(|s| s.dirty.is_some()).count();
        // (b) = (d) on every field of every clock, and (b) = (a) on every clean pixel
        let reference = Reference::build(batch).expect("model, interpreter and closed form agree");
        pixels += reference.closed_form_pixels();
        // (c): the netlist, against all of it
        assert_eq!(reference.check(&chip).unwrap(), None);
    }
    assert_eq!(
        scenarios,
        8 * corpus::ACCEPTANCE_F.len() * corpus::ACCEPTANCE_LINES.len() * 2
    );
    assert_eq!(dirty, scenarios / 2);
    // one whole line (640 pixels) per scenario, at least
    assert!(pixels >= 640 * scenarios as u64, "{pixels} pixels compared");
}

#[test]
fn the_acceptance_f_values_include_both_ends_and_the_wrap() {
    assert!(corpus::ACCEPTANCE_F.contains(&0));
    assert!(corpus::ACCEPTANCE_F.contains(&255));
    assert!(corpus::ACCEPTANCE_F.len() >= 4);
    // line 0 of f = 0 starts at f = 255 and ticks through the wrap on the way
    assert_eq!(
        corpus::line_start(0, 0),
        Beam {
            h: 770,
            v: 524,
            f: 255
        }
    );
}

#[test]
fn live_code_after_end_is_frozen_out_on_the_netlist() {
    let chip = chip();
    for batch in corpus::past_end(7).unwrap() {
        let reference = Reference::build(batch).unwrap();
        assert_eq!(reference.check(&chip).unwrap(), None);
    }
}

#[test]
fn random_programs_hold_and_the_timing_carries_agree() {
    let chip = chip();
    for seed in 1..=2 {
        let reference = Reference::build(corpus::mixed(seed, 1700).unwrap()).unwrap();
        assert_eq!(reference.check(&chip).unwrap(), None, "seed {seed}");
    }
}

#[test]
fn a_single_scenario_batch_masks_the_other_simulator_lanes() {
    // 63 simulator lanes run something else (zeros); only lane 0 is compared.
    let s = corpus::golden_line(Golden::S3, 7, 200, Some(5));
    let reference = Reference::build(Batch::new(vec![s], 900, 1).unwrap()).unwrap();
    assert_eq!(reference.check(&chip()).unwrap(), None);
    assert_eq!(reference.clocks(), 900);
    assert_eq!(reference.batch().scenarios.len(), 1);
}

#[test]
fn the_check_can_be_repeated_on_one_simulator_and_starts_from_scratch_each_time() {
    let chip = chip();
    let a = Reference::build(corpus::mixed(3, 300).unwrap()).unwrap();
    let b = Reference::build(corpus::past_end(3).unwrap().remove(0)).unwrap();
    let mut gpu = TopGpu::new(&chip, &vec![[0u8; 16]; 64]).unwrap();
    for _ in 0..2 {
        assert_eq!(a.check_on(&mut gpu).unwrap(), None);
        assert_eq!(b.check_on(&mut gpu).unwrap(), None);
    }
}

#[test]
fn expected_words_expose_the_trace() {
    let s = corpus::golden_line(Golden::S1, 3, 9, None);
    let r = Reference::build(Batch::new(vec![s.clone()], 40, 1).unwrap()).unwrap();
    // the beam starts at h = 770: bits of 770 = 0b11_0000_0010
    assert_eq!(r.expected_word(0, Field::H(1)), Some(1));
    assert_eq!(r.expected_word(0, Field::H(0)), Some(0));
    assert_eq!(r.expected_word(0, Field::H(9)), Some(1));
    assert_eq!(
        r.expected_word(41, Field::H(0)),
        None,
        "past the last clock"
    );
    assert!(r.layout().names().iter().any(|n| n == "u_front_u_done_0"));
    assert_eq!(r.layout().fields().len(), Layout::FLOPS);
}

// ------------------------------------------------------------------------------------------
// The report
// ------------------------------------------------------------------------------------------

#[test]
fn a_flop_that_ignores_reset_is_found_by_the_scramble_then_reset_check_at_clock_zero() {
    let flat = flat();
    let i = index_of(&flat, "u_lane2_u_c_q_3", Fault::DropReset);
    let d = first_divergence(&chip(), &small_refs(), i)
        .unwrap()
        .expect("killed");
    assert_eq!(d.phase, Phase::Reset);
    assert_eq!(d.clock, 0);
    assert_eq!(d.kind, Kind::State);
    assert_eq!(d.field, "lane2.c");
    assert_eq!(d.lane, Some(2));
    assert_eq!(d.expected, 0);
    assert_ne!(d.got, 0, "the scrambled value survived the reset");
    assert_eq!((d.expected_side, d.got_side), (Side::Model, Side::Netlist));
    let text = d.to_string();
    assert!(
        text.contains("(reset)") && text.contains("GPU lane 2"),
        "{text}"
    );
}

#[test]
fn a_fault_in_an_output_inverter_is_a_pin_divergence_with_every_flop_still_right() {
    let flat = flat();
    // hsync_n = NOT hs: make it a BUF and the pin is wrong while no flop is
    let cell = driver_of_port(&flat, "uo_out", 7);
    let i = index_of(&flat, &cell, Fault::Dual("BUF"));
    let d = first_divergence(&chip(), &small_refs(), i)
        .unwrap()
        .expect("killed");
    assert_eq!(d.kind, Kind::Pin);
    assert_eq!(d.field, "uo_out");
    assert_eq!(
        d.also, 0,
        "no flop differs: only a pin comparison sees this"
    );
    assert_eq!(d.lane, None);
    assert_eq!((d.expected & 0x80, d.got & 0x80), (0x80, 0));
}

#[test]
fn a_wrong_next_state_is_reported_with_clock_lane_scenario_and_beam() {
    let flat = flat();
    // stick the cell that drives bit 3 of lane 1's colour register at 0
    let flop = "u_lane1_u_c_q_3";
    let cell = driver_of(&flat, flop, "D");
    let i = index_of(&flat, &cell, Fault::Stuck(false));
    let d = first_divergence(&chip(), &small_refs(), i)
        .unwrap()
        .expect("killed");
    assert_eq!(d.phase, Phase::Run);
    assert_eq!(d.kind, Kind::State);
    assert_eq!(d.field, "lane1.c");
    assert_eq!(d.lane, Some(1));
    assert!(d.clock > 0, "found in the clocked run, not at the start");
    assert_eq!((d.expected_side, d.got_side), (Side::Model, Side::Netlist));
    assert_ne!(d.expected, d.got);
    assert_eq!(d.expected ^ d.got, 0b001000, "exactly bit 3 of c differs");
    assert!(d.beam.h < 800 && d.beam.v < 525);
    assert_eq!(d.slot, d.beam.slot());
    let text = d.to_string();
    assert!(
        text.contains("GPU lane 1") && text.contains("lane1.c"),
        "{text}"
    );
    assert!(text.contains(&format!("clock {}", d.clock)), "{text}");
}

#[test]
fn a_wrong_golden_is_caught_against_the_closed_form_not_the_netlist() {
    // S1 (solid red) labelled as S2 (the x ramp): the model is fine, the closed form disagrees.
    let mut s = corpus::golden_line(Golden::S1, 5, 0, None);
    s.golden = Some(Golden::S2);
    let err = Reference::build(Batch::new(vec![s], corpus::LINE_RUN, 1).unwrap()).unwrap_err();
    let LockstepError::Diverged(d) = err else {
        panic!("{err:?}")
    };
    assert_eq!(d.kind, Kind::Colour);
    assert_eq!(
        (d.expected_side, d.got_side),
        (Side::ClosedForm, Side::Model)
    );
    assert!(d.lane.is_some());
    assert_eq!(d.field, "colour");
    // S2's closed form is x mod 64; S1 shows 48: the first clean pixel with x mod 64 != 48
    assert_eq!(d.got, 48);
    assert!(LockstepError::Diverged(d)
        .to_string()
        .contains("inconsistent"));
}

// ------------------------------------------------------------------------------------------
// Refusals
// ------------------------------------------------------------------------------------------

#[test]
fn layouts_refuse_unknown_repeated_and_missing_flops() {
    let chip = chip();
    let gpu = TopGpu::new(&chip, &[[0u8; 16]]).unwrap();
    let names: Vec<String> = gpu
        .sim()
        .flop_names()
        .iter()
        .map(|s| s.to_string())
        .collect();
    let good: Vec<&str> = names.iter().map(String::as_str).collect();
    assert!(Layout::new(&good).is_ok());
    assert_eq!(Layout::chip().unwrap(), Layout::new(&good).unwrap());
    let mut few = good.clone();
    few.pop();
    assert!(matches!(Layout::new(&few), Err(LockstepError::Layout(m)) if m.contains("228")));
    let mut unknown = good.clone();
    unknown[0] = "mystery";
    assert!(
        matches!(Layout::new(&unknown), Err(LockstepError::Layout(m)) if m.contains("mystery"))
    );
    let mut twice = good.clone();
    twice[1] = twice[0];
    assert!(matches!(Layout::new(&twice), Err(LockstepError::Layout(m)) if m.contains("repeats")));
}

#[test]
fn a_different_chip_is_refused_not_compared() {
    let reference = Reference::build(corpus::mixed(4, 50).unwrap()).unwrap();
    let two_lanes = build_top(2, 8).unwrap();
    let err = reference.check(&two_lanes).unwrap_err();
    assert!(matches!(err, LockstepError::Layout(_)), "{err:?}");
    assert!(err.to_string().starts_with("netlist layout"));
}

#[test]
fn a_simulator_with_the_wrong_number_of_lanes_is_refused() {
    let reference = Reference::build(corpus::mixed(4, 50).unwrap()).unwrap();
    let mut gpu = TopGpu::new(&chip(), &[[0u8; 16]; 2]).unwrap();
    let err = reference.check_on(&mut gpu).unwrap_err();
    assert!(matches!(err, LockstepError::Sim(_)), "{err:?}");
    assert!(err.to_string().starts_with("simulator"));
}

#[test]
fn errors_print_their_family() {
    assert!(LockstepError::Model("x".into())
        .to_string()
        .starts_with("ISA model"));
    assert!(LockstepError::Scenario("x".into())
        .to_string()
        .starts_with("scenario"));
    assert!(LockstepError::Mutation("x".into())
        .to_string()
        .starts_with("mutation"));
    let e: LockstepError = hardware_vm::hnl::HnlError::BadLane("z".into()).into();
    assert!(matches!(e, LockstepError::Sim(_)));
}

#[test]
fn hold_scenarios_move_f_only_when_the_pin_is_low() {
    // S5 moves with f: hold across the frame edge freezes it (pixel colours use f - 1 = 40 < 41)
    let mut held = corpus::golden_line(Golden::S5, 0, 41, None);
    held.beam = Beam {
        h: 770,
        v: 524,
        f: 40,
    };
    held.hold = Hold::On;
    let mut free = held.clone();
    free.hold = Hold::Off;
    let r = Reference::build(Batch::new(vec![held, free], corpus::LINE_RUN, 1).unwrap()).unwrap();
    // at clock 30 (pixel 0) the two scenarios' f counters differ: lane 0 held at 40, lane 1 at 41
    let f0 = r.expected_word(30, Field::F(0)).unwrap();
    assert_eq!(
        f0 & 0b11,
        0b10,
        "f bit 0: held lane 40 -> 0, free lane 41 -> 1"
    );
    assert_eq!(r.check(&chip()).unwrap(), None);
}

#[test]
fn a_run_entered_by_releasing_reset_executes_the_start_up_exception_and_agrees() {
    let chip = chip();
    let batch = corpus::reset_entry().unwrap();
    assert!(batch.clocks >= 840);
    let reference = Reference::build(batch).expect("closed form agrees from pixel 32 of line 0");
    // 8 goldens x (line 0 from pixel 32 = 608, line 1 = 640, 100 pixels of line 2)
    assert_eq!(reference.closed_form_pixels(), 8 * (608 + 640 + 100));
    assert_eq!(reference.check(&chip).unwrap(), None);
}

#[test]
fn every_instruction_byte_runs_in_a_shader_without_end_and_agrees_three_ways() {
    let chip = chip();
    for (i, batch) in corpus::opcode_tour().unwrap().into_iter().enumerate() {
        let reference = Reference::build(batch).unwrap();
        assert_eq!(reference.check(&chip).unwrap(), None, "tour batch {i}");
    }
}

#[test]
fn the_mirror_fetches_the_next_slot_of_the_plain_image_not_the_rotated_rom() {
    // A shader whose 16 bytes are all different: after the clock that leaves slot t the
    // instruction register must hold slot (t + 1) mod 16 of the image as written. The netlist
    // runs the rotated ROM image, so any off-by-one in `rom_image` shows up as a disagreement
    // in `ir` between the mirror and the chip, which `every_instruction_byte...` would catch.
    let bytes: Vec<u8> = (0..16u8).map(|i| 0x80 + i).collect();
    let image = ingotg1_isa::ShaderImage::new(&bytes).unwrap();
    let beam = Beam { h: 3, v: 10, f: 0 };
    let s = ingotg1_lockstep::scenario::Scenario::new("distinct", image, beam);
    let r = Reference::build(Batch::new(vec![s], 40, 1).unwrap()).unwrap();
    for n in 0..39usize {
        let t = (3 + n) % 16; // slot during clock n
        let want = bytes[(t + 1) % 16];
        let got = (0..8).fold(0u8, |v, b| {
            v | (u8::from(r.expected_word(n + 1, Field::Ir(b)).unwrap() & 1 == 1) << b)
        });
        assert_eq!(got, want, "ir after clock {n} (slot {t})");
    }
    assert_eq!(r.check(&chip()).unwrap(), None);
}
