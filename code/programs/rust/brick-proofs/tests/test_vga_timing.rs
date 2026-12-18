//! `vga-timing` on the proofs side: the registration, the hostile parameter corpus, each of the
//! five model sabotages rejected in every parameter set **with a counterexample that is replayed
//! here on the netlist and on the wrong model separately**, the three-part pattern of ING05 2.10
//! and what `conform` reports about it, and the failures `conform` must name when the pattern is
//! damaged.

use brick_models::models::vga_timing::{Fault, Params, VgaModel};
use brick_proofs::bricks::vga_timing::{Brick, NAME};
use brick_proofs::conform::{row6b_pattern, Reason};
use brick_proofs::kit::{self, BrickProof, Engine, PatternPart, Role, Rung, SetInfo};
use hnl_flat::{FlatNetlist, Machine};
use hw_proof::{BrickKind, Concrete, Counterexample, Failure, Job, Spec, SpecIo};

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
    assert_eq!(sets.len(), 3);
    assert_eq!(sets[0].role, Role::Real);
    assert_eq!(sets[1].role, Role::Twin);
    assert_eq!(sets[2].role, Role::Twin);
    assert_eq!(
        sets[0].params,
        "h_back=48;h_front=16;h_pos=0;h_sync=96;h_visible=640;v_back=33;v_front=10;v_pos=0;v_sync=2;v_visible=480"
    );
    assert_eq!(sets[0].module, "vga_timing_h640_16_96_48_v480_10_2_33_p00");
    let registry = kit::registry(&[&b]).unwrap();
    assert_eq!(registry.get("vga-timing").unwrap().sets.len(), 3);
    // the two twins' totals are 6 x 3 and 5 x 5: not powers of two, so the registers hold
    // values above the totals
    let twin_totals: Vec<(u64, u64)> = sets[1..]
        .iter()
        .map(|s| {
            let p = parse(&s.params);
            (p.h_total(), p.v_total())
        })
        .collect();
    assert_eq!(twin_totals, [(6, 3), (5, 5)]);
    for s in &sets[1..] {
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

#[test]
fn each_of_the_five_sabotages_is_rejected_in_every_set_with_a_replaying_counterexample() {
    let b = Brick;
    let names = b.sabotages();
    assert_eq!(
        names,
        [
            "sync-one-clock",
            "porches-swapped",
            "active-off-by-one",
            "line-end-early",
            "next-state-not-total"
        ]
    );
    let faults = [
        Fault::SyncOneClock,
        Fault::PorchesSwapped,
        Fault::ActiveOffByOne,
        Fault::LineEndEarly,
        Fault::DeadCorner,
    ];
    let sets = b.sets();
    for (i, fault) in faults.iter().enumerate() {
        let verdicts = sabotage_verdicts(i);
        // two step claims per set (under the invariant, and from every state), nothing else:
        // the reset and the invariant rows read no model
        assert_eq!(verdicts.len(), 2 * sets.len(), "{}", names[i]);
        for (k, s) in sets.iter().enumerate() {
            let prefix = kit::claim_id(&b, &s.params).unwrap();
            let net = b.build(&s.params).unwrap();
            for (j, id) in [format!("{prefix}/step"), prefix.clone()]
                .iter()
                .enumerate()
            {
                let (got, verdict) = &verdicts[2 * k + j];
                assert_eq!(got, id);
                let Err(Failure::Counterexample(c)) = verdict else {
                    panic!("{}: {id} was not rejected: {verdict:?}", names[i]);
                };
                assert_eq!(&c.claim, id);
                replay(&parse(&s.params), *fault, &net, c);
            }
        }
    }
    assert!(b
        .prove(Some(5), &mut |_: &[Job<'_>]| Ok(String::new()))
        .is_err());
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
    assert_eq!(full, 3);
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
    assert!(lines[0].contains("[checked for the 1 real set(s), exhaustive for the 2 twin(s)]"));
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

/// The real brick, with the pattern parts replaced: to see what `conform` says about a pattern
/// that is damaged.
struct Damaged(Result<Vec<PatternPart>, String>);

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
    let failed = names(Damaged(Err("clock 7: the pins differ".to_string())));
    assert_eq!(failed, ["pattern-failed: clock 7: the pins differ"]);
    // no pattern at all is not a time-dependent brick: no row
    assert!(row6b_pattern(&Damaged(Ok(vec![])), &claims).0.is_empty());
    assert!(row6b_pattern(&Damaged(Ok(vec![])), &claims).1.is_empty());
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
        let found = names(Damaged(Ok(parts)));
        assert!(
            found.iter().all(|f| f.starts_with("pattern-failed")) && !found.is_empty(),
            "{found:?}"
        );
    }
    // part 1 against no receipt rows: the real set has no SAT row, the twins no enumeration
    let (found, _) = row6b_pattern(&Brick, &[]);
    assert_eq!(found.len(), 3);
    assert!(found.iter().all(|r| matches!(r, Reason::PatternFailed(_))));
    // the weakest rung follows the weakest part
    let (_, lines) = row6b_pattern(
        &Damaged(Ok(vec![part(2, Rung::Exhaustive), part(3, Rung::Checked)])),
        &claims,
    );
    assert!(lines.last().unwrap().contains("weakest rung: exhaustive"));
}
