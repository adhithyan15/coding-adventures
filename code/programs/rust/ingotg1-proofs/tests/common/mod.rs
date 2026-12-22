//! Shared helpers: the netlists built once, and the **replay** of a counterexample on the
//! concrete netlist by the AIG evaluator (64 patterns a word), independently of the engine's
//! verdict: the faulty netlist must behave differently from the fault-free one at the point the
//! engine named.
#![allow(dead_code)]

use hnl_aig::import;
use hnl_flat::FlatNetlist;
use hw_proof::{Claim, Counterexample, Failure};
use ingotg1_proofs::{limits, Blocks, Specs};
use std::sync::OnceLock;

pub fn blocks() -> &'static Blocks {
    static B: OnceLock<Blocks> = OnceLock::new();
    B.get_or_init(|| Blocks::build().expect("the netlists build"))
}

pub fn specs() -> &'static Specs {
    static S: OnceLock<Specs> = OnceLock::new();
    S.get_or_init(|| Specs::new(blocks()).expect("the specifications resolve"))
}

fn words(bits: &[bool]) -> Vec<u64> {
    bits.iter().map(|&b| if b { !0 } else { 0 }).collect()
}

/// `(outputs, next state)` of `net` at one point, as bit vectors.
pub fn step_at(net: &FlatNetlist, i: &[bool], s: &[bool]) -> (Vec<bool>, Vec<bool>) {
    let cut = import(net).expect("imports");
    let st = cut.step64(&words(i), &words(s)).expect("step");
    let bits = |w: &[u64]| w.iter().map(|x| x & 1 == 1).collect::<Vec<_>>();
    (bits(&st.o), bits(&st.d))
}

/// Run `claim` on `net` and return its counterexample; any other verdict fails the test.
pub fn rejected(claim: &Claim<'_>, net: &FlatNetlist) -> Counterexample {
    match hw_proof::prove(claim, net, &limits()) {
        Err(Failure::Counterexample(c)) => {
            assert!(!c.groups.is_empty(), "a counterexample names the groups");
            *c
        }
        other => panic!("expected a counterexample, got {other:?}"),
    }
}

/// Replay `c` on the faulty netlist and on the fault-free one: they must disagree there (the
/// outputs or the next state).
pub fn replays(faulty: &FlatNetlist, good: &FlatNetlist, c: &Counterexample) {
    assert_eq!(faulty.flops.len(), good.flops.len());
    let f = step_at(faulty, &c.i, &c.s);
    let g = step_at(good, &c.i, &c.s);
    assert_ne!(
        f, g,
        "the counterexample does not replay: the netlists agree there"
    );
}

/// The index of bit `bit` of the input port `name` in the AIG input vector of a counterexample
/// (`Counterexample::i`): the sum of the widths of the ports before it, **not** counting the
/// clock, which is not a variable (the position in the port list is not the position in `i`).
pub fn aig_input_index(net: &FlatNetlist, name: &str, bit: u32) -> usize {
    let mut at = 0usize;
    for (k, p) in net.inputs.iter().enumerate() {
        let is_clock = net
            .clock_id()
            .is_some_and(|c| c == 2 + net.inputs[..k].iter().map(|q| q.width).sum::<u32>());
        if p.name == name {
            assert!(
                !is_clock && bit < p.width,
                "{name}[{bit}] is not an AIG input bit"
            );
            return at + bit as usize;
        }
        if !is_clock {
            at += p.width as usize;
        }
    }
    panic!("no input {name}");
}

/// A scratch directory that is this call's alone: its name has the pid, a counter and the clock,
/// it is made with `create_dir` (which fails if the name exists, so two runs cannot share it), and
/// it is removed when the guard drops, also when the test fails by panicking.
pub struct Scratch(std::path::PathBuf);

impl Scratch {
    pub fn new(tag: &str) -> Scratch {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let d = std::env::temp_dir().join(format!(
            "ingotg1-{tag}-{}-{}-{nanos}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&d).expect("a fresh scratch directory");
        Scratch(d)
    }
}

impl std::ops::Deref for Scratch {
    type Target = std::path::PathBuf;
    fn deref(&self) -> &std::path::PathBuf {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
