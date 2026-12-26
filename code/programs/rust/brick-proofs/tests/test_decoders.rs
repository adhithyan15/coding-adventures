//! `port-decoder` and `mmio-decoder` on the proofs side (ING05 slice B5): registration, the table
//! digest, every address of the registered netlists, each model sabotage rejected by each of the
//! three claims in every set with a counterexample that replays, netlist mutants rejected, and the
//! required-row rule for the extra properties.

use brick_models::models::table_decode::{native, DecodeModel, DecodeTable, Fault, Property};
use brick_proofs::bricks::{mmio_decoder as mmio, port_decoder as port};
use brick_proofs::kit::{self, BrickProof, Role};
use hnl_flat::{FlatNetlist, Machine};
use hw_proof::brick;
use hw_proof::{BrickKind, Claim, Failure, Job, NativeIo};

/// `(base, size, select)` records.
type Records = Vec<(u64, u64, u64)>;

/// The registered tables, written again here: the oracle of the tests.
fn tables(name: &str) -> [(usize, Records); 2] {
    if name == "port-decoder" {
        let real = [(0, 2), (1, 0), (2, 1), (0x10, 3), (0x80, 4), (0xFF, 5)];
        let twin = [(1, 1), (4, 0), (7, 2)];
        [
            (8, real.iter().map(|&(b, s)| (b, 1, s)).collect()),
            (3, twin.iter().map(|&(b, s)| (b, 1, s)).collect()),
        ]
    } else {
        [
            (
                16,
                vec![
                    (0, 0x8000, 0),
                    (0x8000, 0x2000, 1),
                    (0xF000, 8, 2),
                    (0xF008, 8, 4),
                    (0xF010, 4, 3),
                ],
            ),
            (4, vec![(0, 8, 0), (8, 4, 2), (14, 2, 1)]),
        ]
    }
}

fn bricks() -> [Box<dyn BrickProof>; 2] {
    [Box::new(port::Brick), Box::new(mmio::Brick)]
}

/// What the netlist says at `(addr, en)`: the `sel` lines and `hit`.
fn pins(m: &Machine<'_>, addr_w: usize, addr: u64, en: bool) -> (u64, bool) {
    let mut i: Vec<bool> = (0..addr_w).map(|k| (addr >> k) & 1 == 1).collect();
    i.push(en);
    let o = m.outputs(&i).unwrap();
    let (hit, sel) = o.split_last().unwrap();
    let sel = sel
        .iter()
        .enumerate()
        .map(|(k, &b)| u64::from(b) << k)
        .sum();
    (sel, *hit)
}

/// The right answer, from the records.
fn oracle(records: &[(u64, u64, u64)], addr: u64, en: bool) -> (u64, bool) {
    let sel: u64 = records
        .iter()
        .filter(|&&(b, s, _)| en && b <= addr && addr < b + s)
        .map(|&(_, _, line)| 1u64 << line)
        .sum();
    (sel, sel != 0)
}

/// The answer of a wrong model, written by hand: what a counterexample must disagree with.
fn wrong(records: &[(u64, u64, u64)], fault: Fault, addr: u64, en: bool) -> (u64, bool) {
    let en = en || fault == Fault::EnableIgnored;
    let mut records = records.to_vec();
    records.sort_by_key(|r| r.2);
    if fault == Fault::RangeEndOffByOne {
        records[0].1 -= 1;
    }
    let (mut sel, _) = oracle(&records, addr, en);
    if fault == Fault::SharedDecode && sel & 1 == 1 {
        sel |= 2;
    }
    let mask = if fault == Fault::HitFromWrongSubset {
        (1u64 << (records.len() - 1)) - 1
    } else {
        u64::MAX
    };
    (sel, sel & mask != 0)
}

#[test]
fn registration_and_parameters() {
    let [p, m] = bricks();
    assert_eq!((p.name(), m.name()), ("port-decoder", "mmio-decoder"));
    for b in bricks() {
        assert_eq!(b.kind(), BrickKind::Comb);
        assert!(b.invariants().is_empty() && !b.time_dependent());
        assert!(kit::registry(&[b.as_ref()]).is_ok());
        let sets = b.sets();
        assert_eq!((sets[0].role, sets[1].role), (Role::Real, Role::Twin));
        for s in &sets {
            assert_eq!(
                s.obligations,
                [
                    "miter",
                    "exhaustive",
                    "disjoint/miter",
                    "disjoint/exhaustive",
                    "hit/miter",
                    "hit/exhaustive"
                ]
            );
            assert!(b.build(&s.params).is_ok());
            assert!(b.build(&format!("{};", s.params)).is_err());
            // the digest in the module name is the one in the params
            let digest = s.params.split("table=sha256:").nth(1).unwrap();
            assert!(s.module.ends_with(&digest[..12]), "{}", s.module);
        }
        for h in b.hostile() {
            assert!(b.build(&h).is_err(), "{h:?}");
        }
    }
}

#[test]
fn the_builder_and_brick_kit_compute_the_same_table_digest() {
    for name in ["port-decoder", "mmio-decoder"] {
        for (addr_w, records) in tables(name) {
            let cfg = if name == "port-decoder" {
                port::cfg(addr_w, &records)
            } else {
                mmio::cfg(addr_w, &records)
            };
            let rows: Vec<brick_kit::blob::TableRecord> = records
                .iter()
                .map(|&(base, size, select)| brick_kit::blob::TableRecord { base, size, select })
                .collect();
            let blob = brick_kit::blob::table(&rows).unwrap();
            assert_eq!(cfg.table_digest().unwrap(), blob.digest());
        }
    }
}

/// Every address of the registered netlists, `en` both ways: the three properties stated on the
/// netlist's own pins, with no model in between.
#[test]
fn the_registered_netlists_have_the_three_properties_on_every_address() {
    for b in bricks() {
        for (s, (addr_w, records)) in b.sets().iter().zip(tables(b.name())) {
            let net = b.build(&s.params).unwrap();
            let m = Machine::new(&net).unwrap();
            for addr in 0..1u64 << addr_w {
                for en in [false, true] {
                    let (sel, hit) = pins(&m, addr_w, addr, en);
                    assert_eq!((sel, hit), oracle(&records, addr, en), "{addr:#x} {en}");
                    assert!(sel.count_ones() <= 1, "disjoint at {addr:#x}");
                    assert_eq!(hit, sel != 0, "hit == OR(sel) at {addr:#x}");
                }
            }
        }
    }
}

#[test]
fn the_native_oracle_and_the_model_constructor_are_total() {
    let t = DecodeTable::new(16, &tables("mmio-decoder")[0].1).unwrap();
    let f = native(&t);
    for addr in 0..1u64 << 16 {
        let o = f(&NativeIo {
            inputs: vec![addr, 1],
            state: 0,
        });
        let (sel, hit) = oracle(&tables("mmio-decoder")[0].1, addr, true);
        assert_eq!(o.outputs, [sel, u64::from(hit)]);
    }
    let many: Vec<(u64, u64, u64)> = (0..65).map(|i| (i, 1, i)).collect();
    for (w, records) in [
        (0, vec![(0, 1, 0)]),
        (17, vec![(0, 1, 0)]),
        (8, vec![]),
        (8, many),
        (8, vec![(0, 0, 0)]),
        (8, vec![(u64::MAX, 2, 0)]),
        (8, vec![(255, 2, 0)]),
        (8, vec![(0, 1, 1)]),
        (8, vec![(0, 1, u64::MAX)]),
        (8, vec![(0, 1, 0), (1, 1, 0)]),
        (8, vec![(0, 4, 0), (2, 2, 1)]),
    ] {
        assert!(DecodeTable::new(w, &records).is_err(), "{w} {records:?}");
    }
}

/// Each sabotage, against each of the three claims of each set: a counterexample, which replays
/// on the netlist (the netlist is right there and the wrong model is not).
#[test]
fn every_model_sabotage_is_rejected_by_every_claim_and_replays() {
    for b in bricks() {
        assert_eq!(b.sabotages().len(), 4);
        let faults = [
            Fault::RangeEndOffByOne,
            Fault::EnableIgnored,
            Fault::HitFromWrongSubset,
            Fault::SharedDecode,
        ];
        for (i, fault) in faults.into_iter().enumerate() {
            let mut seen = Vec::new();
            let result = b.prove(Some(i), &mut |jobs: &[Job<'_>]| {
                for (k, job) in jobs.iter().enumerate() {
                    let (addr_w, records) = tables(b.name())[k / 3].clone();
                    let Err(Failure::Counterexample(c)) =
                        hw_proof::prove(&job.claim, job.net, &kit::limits())
                    else {
                        panic!("{} {fault:?}: no counterexample", job.claim.id());
                    };
                    assert_eq!(c.i.len(), addr_w + 1);
                    let addr = (0..addr_w).map(|k| u64::from(c.i[k]) << k).sum();
                    let en = c.i[addr_w];
                    let got = pins(&Machine::new(job.net).unwrap(), addr_w, addr, en);
                    assert_eq!(got, oracle(&records, addr, en), "the netlist is right");
                    assert_ne!(got, wrong(&records, fault, addr, en), "replays");
                    seen.push(job.claim.id().to_string());
                }
                Err(kit::refusal("probe finished"))
            });
            assert!(result.is_err());
            assert_eq!(seen.len(), 6, "three claims in each of two sets");
        }
        assert!(b.prove(Some(99), &mut |_| panic!("no engine")).is_err());
    }
}

/// `(port name, bit ids)` edits on the real netlist of `b`.
fn mutants(net: &FlatNetlist, addr_w: usize) -> Vec<(&'static str, FlatNetlist)> {
    let mut shared = net.clone();
    shared.outputs[0].bits[1] = shared.outputs[0].bits[0];
    let mut no_en = net.clone();
    let en = 2 + u32::try_from(addr_w).unwrap();
    let mut rewired = 0;
    for c in &mut no_en.cells {
        for slot in &mut c.ins {
            if *slot == en {
                *slot = 1;
                rewired += 1;
            }
        }
    }
    assert!(rewired > 0);
    let mut hit = net.clone();
    hit.outputs[1].bits[0] = hit.outputs[0].bits[0];
    vec![
        ("two lines share a decode", shared),
        ("en dropped", no_en),
        ("hit from one line", hit),
    ]
}

/// Netlist sabotage: each mutant is rejected by all three claims, with a counterexample that
/// replays on the mutant.
#[test]
fn netlist_mutants_are_rejected_by_all_three_claims() {
    for b in bricks() {
        let (addr_w, records) = tables(b.name())[0].clone();
        let net = b.build(&b.sets()[0].params).unwrap();
        let table = DecodeTable::new(addr_w, &records).unwrap();
        for (what, m) in mutants(&net, addr_w) {
            m.validate().expect("the mutant is still a netlist");
            for property in [Property::Exact, Property::AtMostOne, Property::HitIsOr] {
                let model = DecodeModel::new(&table, property);
                let claim = Claim::comb("gate/brick/test/decoder", "", &model);
                assert!(hw_proof::prove(&claim, &net, &kit::limits()).is_ok());
                let Err(Failure::Counterexample(c)) = hw_proof::prove(&claim, &m, &kit::limits())
                else {
                    panic!("{what} {property:?}: accepted");
                };
                let addr = (0..addr_w).map(|k| u64::from(c.i[k]) << k).sum();
                let en = c.i[addr_w];
                let got = pins(&Machine::new(&m).unwrap(), addr_w, addr, en);
                assert_ne!(got, oracle(&records, addr, en), "{what}: replays");
            }
        }
    }
}

/// The rows of `disjoint` and `hit` are required rows of the brick claim: a claim line that
/// leaves one out is refused.
#[test]
fn a_claim_line_cannot_leave_out_a_property() {
    for b in bricks() {
        let text = kit::receipt(b.as_ref(), None).unwrap();
        let claims = brick::verify_claims(&brick::parse_receipt(&text).unwrap()).unwrap();
        assert_eq!(claims.len(), 2);
        for c in &claims {
            assert_eq!(c.line.requires.len(), 6);
            for id in &c.line.requires {
                if !id.contains("/disjoint/") && !id.contains("/hit/") {
                    continue;
                }
                let cut = text.replacen(&format!("{id},"), "", 1);
                assert_ne!(cut, text);
                let e = brick::parse_receipt(&cut)
                    .and_then(|r| brick::verify_claims(&r))
                    .unwrap_err();
                assert!(e.to_string().contains("obligation"), "{e}");
            }
        }
    }
}
