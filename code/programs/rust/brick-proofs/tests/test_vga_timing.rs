//! `vga-timing` on the proofs side: the registration, the hostile parameter corpus, each of the
//! five model sabotages rejected in every parameter set **with a counterexample that is replayed
//! here on the netlist and on the wrong model separately**, the three-part pattern of ING05 2.10
//! and what `conform` reports about it, and the failures `conform` must name when the pattern is
//! damaged.

use brick_models::models::vga_timing::{
    native, Fault, Params, VgaInRange, VgaModel, VgaRst, FILES,
};
use brick_proofs::bricks::vga_timing::{Brick, NAME};
use brick_proofs::conform::{row6b_pattern, Reason};
use brick_proofs::kit::{self, BrickProof, Engine, PatternPart, Role, Rung, SetInfo};
use hnl_flat::{FlatNetlist, Machine};
use hw_proof::{BrickKind, Claim, Concrete, Counterexample, Failure, Job, Spec, SpecIo};

fn parse(params: &str) -> Params {
    // The ten keys in sorted order, as `canonical` writes them.
    let v: Vec<u64> = params
        .split(';')
        .map(|kv| kv.split_once('=').unwrap().1.parse().unwrap())
        .collect();
    use brick_models::models::vga_timing::Axis;
    Params {
        h: Axis {
            visible: v[4],
            front: v[1],
            sync: v[3],
            back: v[0],
        },
        v: Axis {
            visible: v[9],
            front: v[6],
            sync: v[8],
            back: v[5],
        },
        h_pos: v[2] == 1,
        v_pos: v[7] == 1,
    }
}

#[test]
fn registration_of_the_brick() {
    let b = Brick;
    assert_eq!(
        (b.name(), NAME, b.version(), b.kind()),
        ("vga-timing", "vga-timing", 1, BrickKind::Seq)
    );
    assert_eq!(b.invariants(), ["inv"]);
    let sets = b.sets();
    assert!(b.time_dependent(), "row 6b is declared, not opt-in");
    assert_eq!(sets.len(), 4);
    assert_eq!(sets[0].role, Role::Real);
    assert!(sets[1..].iter().all(|s| s.role == Role::Twin));
    assert_eq!(
        sets[0].params,
        "h_back=48;h_front=16;h_pos=0;h_sync=96;h_visible=640;v_back=33;v_front=10;v_pos=0;v_sync=2;v_visible=480"
    );
    assert_eq!(sets[0].module, "vga_timing_h640_16_96_48_v480_10_2_33_p00");
    let registry = kit::registry(&[&b]).unwrap();
    assert_eq!(registry.get("vga-timing").unwrap().sets.len(), 4);
    // the twins' totals are 6 x 3, 5 x 5 and 8 x 5: at least one total of each is not a power of
    // two, so the invariant says something (HW06 has a control) and a register holds values
    // above its total
    let twin_totals: Vec<(u64, u64)> = sets[1..]
        .iter()
        .map(|s| {
            let p = parse(&s.params);
            (p.h_total(), p.v_total())
        })
        .collect();
    assert_eq!(twin_totals, [(6, 3), (5, 5), (8, 5)]);
    // the third twin: a power-of-two line with no back porch (the sync window ends at 2^3) and a
    // front porch on both axes
    let third = parse(&sets[3].params);
    assert!(third.h_total().is_power_of_two() && third.h.back == 0 && third.h.front > 0);
    assert!(!third.v_total().is_power_of_two() && third.v.front > 0);
    assert_eq!(third.h.sync_end(), 1 << third.h_bits());
    for s in &sets {
        let p = parse(&s.params);
        assert!(p.h_total() < (1 << p.h_bits()) || p.v_total() < (1 << p.v_bits()));
        // every sync pulse of the horizontal axis is at least 2 clocks, and the porches differ,
        // so that the sync-width and porch-swap sabotages change something in every set
        assert!(p.h.sync >= 2 && p.h.front != p.h.back);
    }
}

#[test]
fn the_builder_gives_a_typed_error_for_every_hostile_parameter_string() {
    let b = Brick;
    for h in b.hostile() {
        assert!(b.build(&h).is_err(), "{h:?}");
    }
    // every registered set builds, and only exactly canonical strings do
    for s in b.sets() {
        assert!(b.build(&s.params).is_ok());
        // A prefix is refused, except one that only shortens the last number (`v_visible=4` out
        // of `v_visible=480` is itself a canonical string of another parameter set).
        let last_number = s.params.rfind('=').unwrap() + 1;
        for n in 0..=last_number {
            let cut = &s.params[..n];
            assert!(b.build(cut).is_err(), "{cut:?}");
        }
        assert!(b.build(&format!("{};", s.params)).is_err());
        assert!(b
            .build(&s.params.replacen("h_back=", "h_back=0", 1))
            .is_err());
        assert!(b.build(&s.params.replace(";h_pos=", ";h_pos=2")).is_err());
    }
    // the boundary of the supported range, on the real set
    let real = &b.sets()[0].params;
    let with = |key: &str, value: &str| -> String {
        real.split(';')
            .map(|kv| {
                if kv.starts_with(&format!("{key}=")) {
                    format!("{key}={value}")
                } else {
                    kv.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(";")
    };
    for (key, value, ok) in [
        ("h_visible", "1", true),
        ("h_visible", "0", false),
        ("h_sync", "0", false),
        ("h_sync", "1", true),
        ("h_front", "0", true),
        ("h_back", "0", true),
        ("v_visible", "0", false),
        ("v_sync", "0", false),
        // 4096 total is the largest: 640 + 16 + 96 + 3344
        ("h_back", "3344", true),
        ("h_back", "3345", false),
        ("h_back", "18446744073709551615", false),
        ("h_back", "18446744073709551616", false),
    ] {
        assert_eq!(b.build(&with(key, value)).is_ok(), ok, "{key}={value}");
    }
}

/// Run sabotage `i` through the engine closure `conform` uses and return one verdict per job.
fn sabotage_verdicts(i: usize) -> Vec<(String, Result<(), Failure>)> {
    let b = Brick;
    let mut out = Vec::new();
    let result = b.prove(Some(i), &mut |jobs: &[Job<'_>]| {
        for job in jobs {
            let r = hw_proof::prove(&job.claim, job.net, &kit::limits()).map(|_| ());
            out.push((job.claim.id().to_string(), r));
        }
        Err(kit::refusal("probe finished"))
    });
    assert!(result.is_err());
    out
}

/// Flatten `Concrete` lanes of one pattern (lane 0) into bits.
fn bits_of(lanes: &[Vec<u64>]) -> Vec<bool> {
    lanes
        .iter()
        .flat_map(|port| port.iter().map(|l| l & 1 == 1))
        .collect()
}

/// Replay a counterexample **twice, apart from the engine**: the netlist on the Machine of
/// `hnl-flat`, the wrong model on the concrete domain.  The two must disagree on a group the
/// counterexample names.
fn replay(p: &Params, fault: Fault, net: &FlatNetlist, c: &Counterexample) {
    assert_eq!(c.s.len(), p.state_bits());
    assert_eq!(c.i.len(), 1, "only rst is a primary input");
    let mut machine = Machine::new(net).unwrap();
    machine.set_state(&c.s).unwrap();
    let outputs = machine.step(&[false, c.i[0]]).unwrap();
    let next = machine.state().to_vec();

    let lanes = |bits: &[bool]| -> Vec<u64> { bits.iter().map(|&b| u64::from(b)).collect() };
    let io = SpecIo {
        inputs: vec![vec![0], lanes(&[c.i[0]])],
        state: lanes(&c.s),
    };
    let mut d = Concrete::new();
    let wrong = VgaModel::wrong(*p, fault).eval(&mut d, &io);
    let wrong_outputs = bits_of(&wrong.outputs);
    let wrong_next: Vec<bool> = wrong.next.unwrap().iter().map(|l| l & 1 == 1).collect();
    assert!(
        outputs != wrong_outputs || next != wrong_next,
        "{fault:?}: the wrong model and the netlist agree at the counterexample point"
    );
    // and the right model agrees with the netlist there (the netlist is the one that is right)
    let right = VgaModel::new(*p).eval(&mut d, &io);
    assert_eq!(bits_of(&right.outputs), outputs);
    let right_next: Vec<bool> = right.next.unwrap().iter().map(|l| l & 1 == 1).collect();
    assert_eq!(right_next, next);
    assert!(!c.groups.is_empty());
}

/// The compared groups each fault may disturb (the output ports it touches, or `next-state`).
fn groups_of(fault: Fault) -> &'static [&'static str] {
    match fault {
        Fault::SyncOneClock | Fault::PorchesSwapped => &["hsync", "vsync"],
        Fault::ActiveOffByOne => &["active"],
        Fault::LineEndEarly => &["line_end"],
        Fault::DeadCorner | Fault::OutOfRangeNoWrap => &["next-state"],
        Fault::None => &[],
    }
}

#[test]
fn each_of_the_six_sabotages_is_rejected_in_every_set_with_a_replaying_counterexample() {
    let b = Brick;
    let names = b.sabotages();
    assert_eq!(
        names,
        [
            "sync-one-clock",
            "porches-swapped",
            "active-off-by-one",
            "line-end-early",
            "next-state-not-total",
            "out-of-range-no-wrap"
        ]
    );
    let faults = [
        Fault::SyncOneClock,
        Fault::PorchesSwapped,
        Fault::ActiveOffByOne,
        Fault::LineEndEarly,
        Fault::DeadCorner,
        Fault::OutOfRangeNoWrap,
    ];
    let sets = b.sets();
    for (i, fault) in faults.iter().enumerate() {
        let verdicts = sabotage_verdicts(i);
        // Two step claims per set (under the invariant, and from every state), nothing else: the
        // reset and the invariant rows read no model.  The sixth sabotage is invisible under the
        // invariant, so only the every-state claim is put to the engine for it.
        let only_every_state = *fault == Fault::OutOfRangeNoWrap;
        let per_set = if only_every_state { 1 } else { 2 };
        assert_eq!(verdicts.len(), per_set * sets.len(), "{}", names[i]);
        for (k, s) in sets.iter().enumerate() {
            let prefix = kit::claim_id(&b, &s.params).unwrap();
            let net = b.build(&s.params).unwrap();
            let ids = if only_every_state {
                vec![prefix.clone()]
            } else {
                vec![format!("{prefix}/step"), prefix.clone()]
            };
            for (j, id) in ids.iter().enumerate() {
                let (got, verdict) = &verdicts[per_set * k + j];
                assert_eq!(got, id);
                let Err(Failure::Counterexample(c)) = verdict else {
                    panic!("{}: {id} was not rejected: {verdict:?}", names[i]);
                };
                assert_eq!(&c.claim, id);
                replay(&parse(&s.params), *fault, &net, c);
                // the groups that differ are the ones this fault can disturb, and no others
                assert!(
                    c.groups
                        .iter()
                        .all(|g| groups_of(*fault).contains(&g.as_str())),
                    "{}: {id}: {:?}",
                    names[i],
                    c.groups
                );
            }
        }
    }
    assert!(b
        .prove(Some(6), &mut |_: &[Job<'_>]| Ok(String::new()))
        .is_err());
}

#[test]
fn the_step_claim_under_the_invariant_accepts_the_out_of_range_sabotage() {
    // The reason the sixth sabotage exists: it is wrong only where the invariant does not look,
    // so the step claim under the invariant must ACCEPT it and the every-state claim REJECT it.
    let b = Brick;
    let files: Vec<(&str, &[u8])> = FILES.iter().map(|(n, t)| (*n, t.as_bytes())).collect();
    let rst = VgaRst;
    for s in b.sets() {
        let p = parse(&s.params);
        let net = b.build(&s.params).unwrap();
        let id = kit::claim_id(&b, &s.params).unwrap();
        let wrong = VgaModel::wrong(p, Fault::OutOfRangeNoWrap);
        let range = VgaInRange { p };
        let brick = || kit::tag(&b, &s.params).unwrap();
        let step = Claim::step(&format!("{id}/step"), "", &wrong)
            .with_inv(&format!("{id}/inv"), &format!("{id}/reset"), &range)
            .with_rst(&rst)
            .with_brick(brick())
            .with_model_files(&files)
            .unwrap();
        assert!(
            hw_proof::prove(&step, &net, &kit::limits()).is_ok(),
            "{}: the step claim under the invariant must accept the model that is wrong only out of range",
            s.module
        );
        let every_state = Claim::step(&id, "", &wrong)
            .with_native(native(p))
            .with_brick(brick())
            .with_model_files(&files)
            .unwrap();
        assert!(matches!(
            hw_proof::prove(&every_state, &net, &kit::limits()),
            Err(Failure::Counterexample(_))
        ));
    }
}

#[test]
fn the_receipt_has_every_declared_obligation_and_no_receipt_text_of_its_own() {
    let b = Brick;
    let text = kit::receipt(&b, None).unwrap();
    for s in b.sets() {
        let prefix = kit::claim_id(&b, &s.params).unwrap();
        for o in &s.obligations {
            assert!(
                text.contains(&format!("claim {prefix}/{o} ")),
                "{prefix}/{o}"
            );
        }
    }
    // the twins are enumerated over every state and input, the real instance too (21 bits)
    let full = text
        .lines()
        .filter(|l| l.contains(" method enumerated ") && l.contains(" domain full "))
        .count();
    assert_eq!(full, 4);
    // nothing in the receipt says `bounded` for a waveform or calls anything `proved`
    assert!(!text.contains("proved"));
    assert!(!text
        .lines()
        .any(|l| l.contains(" bounded ") && !l.contains(" bounded - ")));
}

#[test]
fn the_pattern_runs_three_parts_and_the_weakest_is_tested() {
    let b = Brick;
    let parts = b.pattern().unwrap();
    assert_eq!(parts.iter().map(|p| p.part).collect::<Vec<_>>(), [2, 3]);
    assert_eq!(parts[0].rung, Rung::Exhaustive);
    assert_eq!(parts[1].rung, Rung::Tested);
    assert!(parts[1].what.contains("840 000"));
    // part 1 is read from the receipt by `conform`
    let text = kit::receipt(&b, None).unwrap();
    let registry = kit::registry(&[&b]).unwrap();
    let (reasons, claims) = brick_proofs::conform::check_claims(&b, &registry, &text);
    assert!(reasons.is_empty(), "{reasons:?}");
    let (found, lines) = row6b_pattern(&b, &claims);
    assert!(found.is_empty(), "{found:?}");
    assert_eq!(lines.len(), 4);
    assert!(lines[0].contains("[checked for the 1 real set(s), exhaustive for the 3 twin(s)]"));
    assert!(lines[0].contains("the spec machine from every state"));
    // part 2 quotes the domain its rung is earned over
    assert!(parts[0].what.contains("11664-set grid") && parts[0].what.contains("totals up to 9"));
    assert!(parts[0].what.contains("over this domain only"));
    assert!(parts[0].what.contains("heals within a line"));
    assert!(parts[1].what.contains("all-ones state"));
    assert!(lines[1].contains("[exhaustive]"));
    assert!(lines[2].contains("[tested]"));
    assert_eq!(
        lines[3],
        "pattern weakest rung: tested (no part is labelled bounded)"
    );
    // nothing is called proved, and `bounded` appears only in the sentence that denies it
    assert!(lines.iter().all(|l| !l.contains("proved")));
    assert!(lines[..3].iter().all(|l| !l.contains("bounded")));
}

#[test]
fn rungs_are_ordered_tested_below_exhaustive_below_checked() {
    assert!(Rung::Tested < Rung::Exhaustive && Rung::Exhaustive < Rung::Checked);
    assert_eq!(
        [Rung::Tested, Rung::Exhaustive, Rung::Checked].map(Rung::word),
        ["tested", "exhaustive", "checked"]
    );
}

/// The real brick, with the pattern parts replaced and the declaration chosen: to see what
/// `conform` says about a pattern that is damaged.
struct Damaged(Result<Vec<PatternPart>, String>, bool);

impl BrickProof for Damaged {
    fn name(&self) -> &str {
        Brick.name()
    }
    fn version(&self) -> u32 {
        Brick.version()
    }
    fn kind(&self) -> BrickKind {
        Brick.kind()
    }
    fn invariants(&self) -> Vec<String> {
        Brick.invariants()
    }
    fn sets(&self) -> Vec<SetInfo> {
        Brick.sets()
    }
    fn build(&self, params: &str) -> Result<FlatNetlist, String> {
        Brick.build(params)
    }
    fn model_files(&self) -> Vec<(String, String)> {
        Brick.model_files()
    }
    fn sabotages(&self) -> Vec<String> {
        Brick.sabotages()
    }
    fn prove(&self, s: Option<usize>, e: &mut Engine<'_>) -> Result<String, Failure> {
        Brick.prove(s, e)
    }
    fn pattern(&self) -> Result<Vec<PatternPart>, String> {
        self.0.clone()
    }
    fn time_dependent(&self) -> bool {
        self.1
    }
    fn no_size_parameter(&self) -> bool {
        false
    }
    fn collapsed_miter_reason(&self, _params: &str) -> Option<&'static str> {
        None
    }
    fn constrained_equivalents(&self, _params: &str) -> Option<(usize, String)> {
        None
    }
}

fn part(n: u8, rung: Rung) -> PatternPart {
    PatternPart {
        part: n,
        what: "w".to_string(),
        rung,
        how: "h".to_string(),
    }
}

#[test]
fn a_damaged_pattern_is_named() {
    let text = kit::receipt(&Brick, None).unwrap();
    let registry = kit::registry(&[&Brick]).unwrap();
    let (_, claims) = brick_proofs::conform::check_claims(&Brick, &registry, &text);
    let names = |d: Damaged| -> Vec<String> {
        row6b_pattern(&d, &claims)
            .0
            .iter()
            .map(|r| r.to_string())
            .collect()
    };
    // a pattern that failed to run
    let failed = names(Damaged(Err("clock 7: the pins differ".to_string()), true));
    assert_eq!(failed, ["pattern-failed: clock 7: the pins differ"]);
    // no pattern at all, from a brick that does not declare itself time-dependent: no row ...
    assert!(row6b_pattern(&Damaged(Ok(vec![]), false), &claims)
        .0
        .is_empty());
    assert!(row6b_pattern(&Damaged(Ok(vec![]), false), &claims)
        .1
        .is_empty());
    // ... but the row is not opt-in: a declared time-dependent brick with no parts fails, and a
    // brick with parts that never declared itself fails
    let silent = names(Damaged(Ok(vec![]), true));
    assert_eq!(silent.len(), 1);
    assert!(silent[0].starts_with("pattern-failed") && silent[0].contains("no parts"));
    let undeclared = names(Damaged(
        Ok(vec![part(2, Rung::Exhaustive), part(3, Rung::Tested)]),
        false,
    ));
    assert_eq!(undeclared.len(), 1);
    assert!(undeclared[0].contains("not declared time-dependent"));
    // part 3 missing, part 2 twice, part 1 claimed by the brick (the receipt owns part 1)
    for parts in [
        vec![part(2, Rung::Exhaustive)],
        vec![
            part(2, Rung::Exhaustive),
            part(2, Rung::Tested),
            part(3, Rung::Tested),
        ],
        vec![
            part(1, Rung::Checked),
            part(2, Rung::Exhaustive),
            part(3, Rung::Tested),
        ],
    ] {
        let found = names(Damaged(Ok(parts), true));
        assert!(
            found.iter().all(|f| f.starts_with("pattern-failed")) && !found.is_empty(),
            "{found:?}"
        );
    }
    // part numbers other than 2 and 3 are refused, whatever they claim
    for n in [0u8, 1, 4, 255] {
        let found = names(Damaged(
            Ok(vec![
                part(2, Rung::Exhaustive),
                part(3, Rung::Tested),
                part(n, Rung::Tested),
            ]),
            true,
        ));
        assert!(
            found.iter().any(|f| f.contains("is not part 2 or 3")),
            "{n}: {found:?}"
        );
    }
    // a rung above what the method can earn is refused: a grid run is exhaustive at best, a
    // simulation from reset is tested at best
    for (two, three, what) in [
        (Rung::Checked, Rung::Tested, "part 2 claims checked"),
        (
            Rung::Exhaustive,
            Rung::Exhaustive,
            "part 3 claims exhaustive",
        ),
        (Rung::Exhaustive, Rung::Checked, "part 3 claims checked"),
    ] {
        let found = names(Damaged(Ok(vec![part(2, two), part(3, three)]), true));
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].starts_with("pattern-failed") && found[0].contains(what),
            "{found:?}"
        );
    }
    // part 1 against no receipt rows: the real set has no SAT row, the twins no enumeration
    let (found, _) = row6b_pattern(&Brick, &[]);
    assert_eq!(found.len(), 4);
    assert!(found.iter().all(|r| matches!(r, Reason::PatternFailed(_))));
    // the weakest rung follows the weakest part (a part may claim less than it could)
    let (found, lines) = row6b_pattern(
        &Damaged(Ok(vec![part(2, Rung::Tested), part(3, Rung::Tested)]), true),
        &claims,
    );
    assert!(found.is_empty(), "{found:?}");
    assert!(lines.last().unwrap().contains("weakest rung: tested"));
    let (found, lines) = row6b_pattern(
        &Damaged(
            Ok(vec![part(2, Rung::Exhaustive), part(3, Rung::Tested)]),
            true,
        ),
        &claims,
    );
    assert!(found.is_empty(), "{found:?}");
    assert!(lines.last().unwrap().contains("weakest rung: tested"));
}

#[test]
fn part_one_says_from_every_state_only_with_the_rows_that_earn_it() {
    let text = kit::receipt(&Brick, None).unwrap();
    let registry = kit::registry(&[&Brick]).unwrap();
    let (_, claims) = brick_proofs::conform::check_claims(&Brick, &registry, &text);
    let (found, lines) = row6b_pattern(&Brick, &claims);
    assert!(found.is_empty(), "{found:?}");
    assert!(lines[0].contains("from every state") && !lines[0].contains("under the invariant"));
    // Take the every-state rows out of what each claim requires: what is left (the step rows
    // under the invariant, the reset and the invariant) earns "under the invariant" only.
    let mut under = claims.clone();
    for c in &mut under {
        c.line
            .requires
            .retain(|r| r.contains("/step/") || r.ends_with("/reset") || r.contains("/inv/"));
    }
    let (found, lines) = row6b_pattern(&Brick, &under);
    assert!(lines[0].contains("under the invariant") && !lines[0].contains("from every state"));
    // the twins then have no enumeration over every state: named; the real set still has a SAT
    // step row, so its failure is not reported, but its wording is the weaker one
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found
        .iter()
        .all(|r| matches!(r, Reason::PatternFailed(m) if m.contains("twin"))));
}

#[test]
fn a_reset_row_that_names_no_registered_set_is_a_spec_digest_failure() {
    let text = kit::receipt(&Brick, None).unwrap();
    assert!(brick_proofs::conform::check_spec_digest(&Brick, &text).is_empty());
    // move one reset row to an id no registered set has: it must not be judged against the
    // bare digest of the model files
    let prefix = kit::claim_id(&Brick, &Brick.sets()[0].params).unwrap();
    let moved = text.replacen(
        &format!("claim {prefix}/reset "),
        "claim gate/brick/vga-timing/000000000000/reset ",
        1,
    );
    assert_ne!(moved, text);
    let found = brick_proofs::conform::check_spec_digest(&Brick, &moved);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(matches!(&found[0], Reason::SpecDigest(m) if m.contains("matches no registered")));
}
