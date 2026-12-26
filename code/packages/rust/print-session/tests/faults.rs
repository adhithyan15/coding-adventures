//! Every link fault at every call of a two-page job: injected, ending in an
//! honest outcome, and recovered from on a new link.

mod common;

use std::time::Duration;

use common::*;
use device_link::fake::{LinkEffect, LinkOp};
use mono_clock::SimClock;
use printer_model::*;

/// Calls of each kind a clean run makes.
fn calls(op: LinkOp) -> u32 {
    let clock = SimClock::new();
    let mut s = session(ScriptedQl::new(&clock, Plan::new()), &clock);
    assert_eq!(
        run(&mut s, &mut job(2), &ticket(1)),
        Ok(Some(JobOutcome::Printed))
    );
    s.link()
        .link
        .faults()
        .trace()
        .iter()
        .filter(|t| t.op == op)
        .count() as u32
}

#[test]
fn every_fault_at_every_call() {
    let effects = [
        LinkEffect::Timeout,
        LinkEffect::Partial { accept: 100 },
        LinkEffect::Disconnect { after: 0 },
        LinkEffect::Disconnect { after: 5000 },
        LinkEffect::Busy,
        LinkEffect::Os(5),
        LinkEffect::Slow(Duration::from_secs(120)),
        LinkEffect::Slow(Duration::from_millis(1)),
        LinkEffect::ZeroLength,
        LinkEffect::Short { max: 1 },
    ];
    let job_bytes = canonical(2);
    let mut seen = [0u32; 4];
    for op in [LinkOp::Write, LinkOp::Read] {
        let n = calls(op);
        assert!(n >= 4, "{op:?} {n}");
        for effect in effects {
            for at in 0..n {
                let clock = SimClock::new();
                let mut plan = Plan::new();
                plan.queue_after(op, at, effect);
                let mut s = session(ScriptedQl::new(&clock, plan), &clock);
                let got = run(&mut s, &mut job(2), &ticket(1));
                let what = format!("{op:?} {effect:?} at {at}: {got:?}");
                let p = s.link();
                let wire = &p.link.written()[QUERY_BYTES.min(p.link.written().len())..];
                // Nothing is ever sent twice.
                assert!(job_bytes.starts_with(wire), "{what}");
                assert!(p.printed <= 2, "{what}");
                match got {
                    Ok(Some(JobOutcome::Printed)) => {
                        assert_eq!(p.printed, 2, "{what}");
                        seen[0] += 1;
                    }
                    Ok(Some(JobOutcome::InDoubt(_))) => seen[1] += 1,
                    Ok(Some(JobOutcome::Failed(f))) => {
                        assert!(!f.effect_started, "{what}");
                        assert_eq!(p.printed, 0, "{what}");
                        seen[2] += 1;
                    }
                    Err(e) => {
                        assert!(!e.effect_started && !p.job_started, "{what}");
                        seen[3] += 1;
                    }
                    _ => panic!("{what}"),
                }
                // Recovery: a new link and session print the whole job.
                let mut fresh = session(ScriptedQl::new(&clock, Plan::new()), &clock);
                assert_eq!(
                    run(&mut fresh, &mut job(2), &ticket(1)),
                    Ok(Some(JobOutcome::Printed)),
                    "{what}"
                );
            }
        }
    }
    // The matrix reached success, doubt and refusal.
    assert!(seen[0] > 0 && seen[1] > 0 && seen[3] > 0, "{seen:?}");
}
