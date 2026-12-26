//! A seeded, model-based test with crashes: random scripts cut into several
//! process lives, each ending (perhaps) in a random medium fault, all on one
//! medium. After every life the recovered ledger must be the reference model's
//! state before or after the interrupted call, and the next life goes on from
//! there.

#[path = "../src/harness.rs"]
mod common;

use coding_adventures_test_bootstrap::prng::SplitMix64;
use common::*;
use fault_plan::FaultPlan;
use record_log::{FaultyMedium, MemoryMedium};

const SEED: u64 = 0x1ED6_00AA;
const HISTORIES: usize = if cfg!(debug_assertions) { 400 } else { 4_000 };

/// One healthy process opens and leaves.
fn settle(medium: &mut MemoryMedium, model: &Model) -> bool {
    let clocks = Clocks::default();
    clocks.wall.set(model.wall_now());
    Public.open(medium, LIMITS, config(), clocks).is_ok()
}

#[test]
fn random_lives_with_crashes_agree_with_the_model() {
    let mut rng = SplitMix64::new(SEED);
    let (mut lives, mut crashes) = (0u32, 0u32);
    for history in 0..HISTORIES {
        let mut medium = MemoryMedium::new(GEOMETRY);
        let mut model = Model::default();
        let mut invariants = Invariants::default();
        for life in 0..6 {
            let script = script(&mut rng, 30);
            let effect = EFFECTS[rng.bounded(EFFECTS.len() as u64) as usize];
            let op = loop {
                let op = OPS[rng.bounded(4) as usize];
                if applies(effect, op) {
                    break op;
                }
            };
            let mut faults = FaultPlan::new();
            faults.queue_after(op, rng.bounded(30) as u32, effect);
            let mut faulty = FaultyMedium::new(medium, faults);
            let end = run(&Public, &mut faulty, model, &script, &mut invariants);
            let pattern = rng.next_u64();
            medium = faulty.reboot_keeping(&mut |unit| pattern >> (unit % 64) & 1 == 1);
            let candidates = match end {
                // The history number and the reason; never the script.
                End::Wrong(why) => panic!("history {history} life {life}: {why}"),
                End::Finished(m) => vec![*m],
                End::Interrupted(c) => {
                    crashes += 1;
                    c
                }
            };
            model = recover(&Public, &medium, &candidates)
                .unwrap_or_else(|why| panic!("history {history} life {life}: {why}"));
            // `recover` looked at copies. A torn end that was only a segment
            // header leaves no trace once the next open has repaired it, so
            // let one healthy process see the medium: a hold it takes is then
            // on the medium, as the model says.
            let settled = settle(&mut medium, &model);
            assert!(settled, "history {history} life {life}: does not open");
            invariants.after_crash(&model);
            lives += 1;
        }
    }
    assert!(crashes > lives / 4, "{crashes}/{lives}");
}
