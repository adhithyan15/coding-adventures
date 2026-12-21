//! The named sabotages of GPU00 section 7.2: each one, run through the same claim as the chip,
//! must come back **SAT** with a counterexample that **replays** on the concrete netlist.

mod common;

use common::{blocks, rejected, replays, specs};
use hw_proof::{prove, Claim, Failure};
use ingotg1_netlist::{AluFault, LaneFault, MaskFault};
use ingotg1_proofs::blocks::{LeadCuts, PipeLayout};
use ingotg1_proofs::sabotage::{
    alu_with, decoder_with, lead_with, pipe_with, top_with, DecoderFault, LeadFault, PipeFault,
    TopFault,
};
use ingotg1_proofs::{limits, mask_spec::MaskSpec, pipe_spec::LaneStepSpec, *};

#[test]
fn every_alu_sabotage_is_rejected_and_replays() {
    let good = alu_with(None).unwrap();
    for f in AluFault::ALL {
        let bad = alu_with(Some(f)).unwrap();
        let claim = Claim::comb(ALU_ID, "t", &specs().alu);
        let c = rejected(&claim, &bad);
        replays(&bad, &good, &c);
    }
}

#[test]
fn the_unfaulted_alu_rebuild_passes() {
    let claim = Claim::comb(ALU_ID, "t", &specs().alu);
    prove(&claim, &alu_with(None).unwrap(), &limits()).expect("passes");
}

#[test]
fn every_decoder_sabotage_is_rejected_and_replays() {
    let good = decoder_with_none();
    for f in [DecoderFault::ReservedIsMset, DecoderFault::IgnoresDoneEff] {
        let bad = decoder_with(f).unwrap();
        let claim = Claim::comb(DECODER_ID, "t", &specs().decoder);
        let c = rejected(&claim, &bad);
        replays(&bad, &good, &c);
    }
}

fn decoder_with_none() -> hnl_flat::FlatNetlist {
    blocks().decoder.clone()
}

/// Spec pair for a harness netlist: the layout is read off *that* netlist.
fn pipe_specs(net: &hnl_flat::FlatNetlist) -> (LaneStepSpec, MaskSpec) {
    let lay = PipeLayout::of(net).expect("layout");
    let n = net.flops.len();
    (LaneStepSpec::new(lay.clone(), n), MaskSpec::new(lay, n))
}

#[test]
fn the_unfaulted_inline_pipe_passes_the_same_claims() {
    let net = pipe_with(None).unwrap();
    let (a, b) = pipe_specs(&net);
    prove(&Claim::step(PIPE_STEP_ID, "t", &a), &net, &limits()).expect("lane-step");
    prove(&Claim::step(PIPE_MASK_ID, "t", &b), &net, &limits()).expect("lane-mask");
}

fn pipe_faults() -> Vec<PipeFault> {
    let mut v = vec![
        PipeFault::Lane(LaneFault::OutReadsRd),
        PipeFault::Lane(LaneFault::DisplayLoadsOldC),
        PipeFault::Lane(LaneFault::RdsSwapsXy),
        PipeFault::Lane(LaneFault::CondInverted),
        PipeFault::Lane(LaneFault::LaneIdFromX),
        PipeFault::Lane(LaneFault::LaneIdHighZero),
        PipeFault::OutNotFrozen,
        PipeFault::DoneClearsLate,
    ];
    v.extend(AluFault::ALL.map(|a| PipeFault::Lane(LaneFault::Alu(a))));
    for m in [
        MaskFault::ReplaceNotAnd,
        MaskFault::MnotReadsRawM,
        MaskFault::DoneNeverCleared,
        MaskFault::SlotZeroEndIgnored,
        MaskFault::ForcingMissing,
        MaskFault::WriteIgnoresMask,
    ] {
        v.push(PipeFault::Lane(LaneFault::Mask(m)));
    }
    v
}

#[test]
fn every_lane_and_mask_sabotage_is_rejected_by_both_lane_claims_and_replays() {
    let good = pipe_with(None).unwrap();
    for f in pipe_faults() {
        let bad = pipe_with(Some(f)).unwrap();
        let (a, b) = pipe_specs(&bad);
        for (id, claim) in [
            (PIPE_STEP_ID, Claim::step(PIPE_STEP_ID, "t", &a)),
            (PIPE_MASK_ID, Claim::step(PIPE_MASK_ID, "t", &b)),
        ] {
            let c = match prove(&claim, &bad, &limits()) {
                Err(Failure::Counterexample(c)) => *c,
                other => panic!("{f:?} against {id}: expected SAT, got {other:?}"),
            };
            replays(&bad, &good, &c);
        }
    }
}

/// The two faults of the mask unit that the decoded pipeline cannot see: the decoder already
/// gates every state-changing line with `go`, so removing the second `go` changes nothing the
/// pipeline can observe. They are equivalent mutants there, and the miter says so (UNSAT).
#[test]
fn the_second_go_of_the_lane_is_redundant_in_the_decoded_pipeline() {
    for m in [MaskFault::MaskIgnoresFreeze, MaskFault::WriteIgnoresFreeze] {
        let net = pipe_with(Some(PipeFault::Lane(LaneFault::Mask(m)))).unwrap();
        let (a, b) = pipe_specs(&net);
        prove(&Claim::step(PIPE_STEP_ID, "t", &a), &net, &limits())
            .unwrap_or_else(|e| panic!("{m:?} should be equivalent: {e:?}"));
        prove(&Claim::step(PIPE_MASK_ID, "t", &b), &net, &limits())
            .unwrap_or_else(|e| panic!("{m:?} should be equivalent: {e:?}"));
    }
}

#[test]
fn the_lead_rebuild_without_a_fault_matches_the_chip_modules_cuts() {
    let cuts = LeadCuts::of(&lead_with(None).unwrap()).unwrap();
    let s = specs();
    prove(
        &Claim::comb(LEAD_DECODE_ID, "t", &s.lead_decode),
        &cuts.decode.net,
        &limits(),
    )
    .unwrap();
    let f = lead_spec::FcntSpec::new(&cuts.fcnt.net).unwrap();
    prove(&Claim::step(LEAD_F_ID, "t", &f), &cuts.fcnt.net, &limits()).unwrap();
    let st = lead_spec::StrobeSpec::new(&cuts).unwrap();
    prove(
        &Claim::step(LEAD_STROBES_ID, "t", &st),
        &cuts.strobes.net,
        &limits(),
    )
    .unwrap();
}

#[test]
fn every_lead_sabotage_is_rejected_and_replays() {
    let good = LeadCuts::of(&lead_with(None).unwrap()).unwrap();
    for f in [
        LeadFault::FEveryLine,
        LeadFault::GWithoutPlusOne,
        LeadFault::YWithoutNextLine,
    ] {
        let bad = LeadCuts::of(&lead_with(Some(f)).unwrap()).unwrap();
        let claim = Claim::comb(LEAD_DECODE_ID, "t", &specs().lead_decode);
        let c = rejected(&claim, &bad.decode.net);
        replays(&bad.decode.net, &good.decode.net, &c);
    }
}

/// The f-counter claim has a control of its own: the counter that ignores `hold`.
#[test]
fn the_f_counter_sabotage_is_rejected_by_the_f_counter_claim_and_replays() {
    let good = LeadCuts::of(&lead_with(None).unwrap()).unwrap();
    let bad = LeadCuts::of(&lead_with(Some(LeadFault::FIgnoresHold)).unwrap()).unwrap();
    let spec = lead_spec::FcntSpec::new(&bad.fcnt.net).unwrap();
    let c = rejected(&Claim::step(LEAD_F_ID, "t", &spec), &bad.fcnt.net);
    replays(&bad.fcnt.net, &good.fcnt.net, &c);
    // It breaks no other claim: its decode piece and its strobe registers are the glue's.
    prove(
        &Claim::comb(LEAD_DECODE_ID, "t", &specs().lead_decode),
        &bad.decode.net,
        &limits(),
    )
    .expect("the decode is untouched");
}

/// The strobes claim rests on two structural facts the cut reads off the module: `dload` is the
/// `D` pin of the `grp` flop, and `tick_raw` (the `D` pin of `frm`) is a net of the decode logic
/// alone. A glue that breaks either is refused by `LeadCuts::of`, before any proof is run.
#[test]
fn the_strobe_sabotages_are_refused_by_the_structural_check_of_the_cut() {
    let e = LeadCuts::of(&lead_with(Some(LeadFault::GrpFromStart)).unwrap()).unwrap_err();
    assert!(
        e.contains("dload output is not the D pin of the grp flop"),
        "{e}"
    );
    let e = LeadCuts::of(&lead_with(Some(LeadFault::FrmRespectsHold)).unwrap()).unwrap_err();
    assert!(e.contains("neither kept, cut nor tied"), "{e}");
}

#[test]
fn the_reset_sabotages_are_rejected_and_replay() {
    let b = blocks();
    let init = reset_spec::zero_init(b.top.flops.len());
    for f in [TopFault::DoneResetsToOne, TopFault::FlopWithoutReset] {
        let bad = top_with(f).unwrap();
        let claim = Claim::reset(TOP_RESET_ID, "t", &reset_spec::TOP_RST_N, &init);
        let c = rejected(&claim, &bad);
        // Replay: with rst_n low the faulty chip's next state is not the all-zero image.
        // rst_n is bit 16 of the AIG inputs (ui_in 8, uio_in 8; the clock is not a variable),
        // and not the port number 3 or the bit `ui_in[3]`.
        let rst_n = common::aig_input_index(&bad, "rst_n", 0);
        assert_eq!(rst_n, 16);
        assert!(!c.i[rst_n], "the counterexample has reset asserted");
        let (_, d) = common::step_at(&bad, &c.i, &c.s);
        assert!(
            d.iter().any(|&x| x),
            "{f:?}: the next state under reset is not all zero"
        );
    }
}

#[test]
fn the_sync_pin_sabotage_is_rejected_by_the_pins_claim_and_replays() {
    let bad =
        ingotg1_proofs::blocks::tied_top(&top_with(TopFault::SyncPinReadsFlop).unwrap()).unwrap();
    let claim = Claim::comb(TOP_PINS_ID, "t", &specs().pins);
    let c = rejected(&claim, &bad);
    let (o, _) = common::step_at(&bad, &c.i, &c.s);
    let pins: u64 = o
        .iter()
        .take(8)
        .enumerate()
        .map(|(k, &b)| u64::from(b) << k)
        .sum();
    assert_ne!(
        pins,
        reset_spec::RESET_PINS.0,
        "uo_out differs from the reset image"
    );
}
