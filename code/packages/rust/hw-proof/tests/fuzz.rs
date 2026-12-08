//! A structured fuzz of random small designs. The independent oracle is explicit-state
//! enumeration on `hnl_flat::Machine` (no AIG, no SAT, no code shared with the engine): the
//! engine's verdicts on `reset`, 1-induction and `bmc(N)` are compared with brute force.
//!
//! * **Soundness** (the point): an engine `Ok` for an invariant means the brute-force search
//!   finds no violation among the states reachable from the reset image, and for `reset` and
//!   `bmc` it means the property holds by enumeration.
//! * **Exactness of the decision** (a stronger check, true because every obligation is an
//!   exact SAT question): the engine's `Ok` is brute-force 1-induction (base and step), a
//!   `HW03` on a base row means a state of the reset image violates `P`, a `HW03` on a step
//!   row means a transition from a `P`-state to a non-`P`-state exists. A true but
//!   non-inductive invariant fails the step with a counterexample to induction (the start
//!   state unreachable): that is the expected, benign outcome and is counted.
//! * `HW06` (no control: the property is insensitive to every edit) and `HW07` (a vacuous
//!   constraint set) are no verdict, never a pass; they are counted. Anything else (an
//!   internal error, a code that makes no sense) fails the test.

mod common;
use common::*;
use gate_netlist_format::Netlist;
use hnl_builder::{NetlistBuilder, Sig};
use hnl_flat::{FlatNetlist, Machine};
use hw_proof::{BvDomain, Claim, Code, Failure, Limits, Pred, SpecIo};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n
    }
}

/// Ports: `clk`, `rst`, `a`, `b` (input port indices 0..4); flops `q0..`.
fn random_design(rng: &mut Rng, k: usize) -> FlatNetlist {
    let mut b = NetlistBuilder::new("fuzz");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let a = b.input_bit("a");
    let inb = b.input_bit("b");
    let q: Vec<Sig> = (0..k).map(|i| b.wire(&format!("q{i}"))).collect();
    let mut pool: Vec<Sig> = vec![a, inb];
    pool.extend(&q);
    for _ in 0..(2 + rng.below(7)) {
        let (x, y, z) = (
            pool[rng.below(pool.len())],
            pool[rng.below(pool.len())],
            pool[rng.below(pool.len())],
        );
        let s = match rng.below(8) {
            0 => b.and(x, y),
            1 => b.or(x, y),
            2 => b.xor(x, y),
            3 => b.nand(x, y),
            4 => b.nor(x, y),
            5 => b.xnor(x, y),
            6 => b.not(x),
            _ => b.mux(x, y, z),
        };
        pool.push(s);
    }
    let nrst = b.not(rst);
    for &qi in &q {
        // Prefer the later (cell) signals as D.
        let lo = pool.len().saturating_sub(6);
        let d = pool[lo + rng.below(pool.len() - lo)];
        match rng.below(9) {
            0..=3 => b.dff_r_into(d, clk, rst, qi),
            4..=6 => {
                let gated = b.and(nrst, d);
                b.dff_into(gated, clk, qi);
            }
            // A plain DFF with no reset path at all (the reset bug).
            7 => b.dff_into(d, clk, qi),
            // A hold-style flop: loads `d` when `a`, else keeps: no reset path either.
            _ => {
                let m = b.mux(qi, d, a);
                b.dff_into(m, clk, qi);
            }
        }
    }
    b.output_bus("q", &q);
    let nl: Netlist = b.finish().expect("builds");
    flat(nl)
}

/// A random predicate over the state bits in reverse Polish form.
#[derive(Clone, Debug)]
enum Op {
    Bit(usize),
    Not,
    And,
    Or,
    Xor,
}

#[derive(Clone, Debug)]
struct RandPred(Vec<Op>);

impl RandPred {
    fn random(rng: &mut Rng, k: usize) -> RandPred {
        let leaves = 2 + rng.below(3);
        let mut ops = vec![Op::Bit(rng.below(k))];
        let mut depth = 1;
        let mut remaining = leaves - 1;
        while remaining > 0 || depth > 1 {
            if remaining > 0 && (depth < 2 || rng.below(2) == 0) {
                ops.push(Op::Bit(rng.below(k)));
                depth += 1;
                remaining -= 1;
            } else if depth >= 2 {
                ops.push([Op::And, Op::Or, Op::Xor][rng.below(3)].clone());
                depth -= 1;
            }
            if rng.below(3) == 0 {
                ops.push(Op::Not);
            }
        }
        RandPred(ops)
    }

    /// The native reading (the oracle's own semantics).
    fn native(&self, s: &[bool]) -> bool {
        let mut st: Vec<bool> = Vec::new();
        for op in &self.0 {
            match op {
                Op::Bit(k) => st.push(s[*k]),
                Op::Not => {
                    let a = st.pop().unwrap();
                    st.push(!a);
                }
                Op::And | Op::Or | Op::Xor => {
                    let (b, a) = (st.pop().unwrap(), st.pop().unwrap());
                    st.push(match op {
                        Op::And => a & b,
                        Op::Or => a | b,
                        _ => a ^ b,
                    });
                }
            }
        }
        st.pop().unwrap()
    }
}

impl Pred for RandPred {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let mut st: Vec<D::V> = Vec::new();
        for op in &self.0 {
            match op {
                Op::Bit(k) => st.push(d.bit(&io.state, *k)),
                Op::Not => {
                    let a = st.pop().unwrap();
                    st.push(d.not(&a));
                }
                Op::And | Op::Or | Op::Xor => {
                    let (b, a) = (st.pop().unwrap(), st.pop().unwrap());
                    st.push(match op {
                        Op::And => d.and(&a, &b),
                        Op::Or => d.or(&a, &b),
                        _ => d.xor(&a, &b),
                    });
                }
            }
        }
        st.pop().unwrap()
    }
}

/// One clock on the cycle model: `u = [clk, rst, a, b]`.
fn step(m: &mut Machine, s: &[bool], rst: bool, a: bool, b: bool) -> Vec<bool> {
    m.set_state(s).unwrap();
    m.step(&[false, rst, a, b]).unwrap();
    m.state().to_vec()
}

fn bits(n: usize, k: usize) -> Vec<bool> {
    (0..k).map(|i| (n >> i) & 1 == 1).collect()
}

struct Oracle {
    k: usize,
    /// `next[s][input]`, input = rst | a << 1 | b << 2 (state and next as numbers).
    next: Vec<[usize; 8]>,
}

impl Oracle {
    fn new(net: &FlatNetlist, k: usize) -> Oracle {
        let mut m = Machine::new(net).unwrap();
        let num = |v: &[bool]| {
            v.iter()
                .enumerate()
                .fold(0, |a, (i, &b)| a | (usize::from(b) << i))
        };
        let next = (0..1usize << k)
            .map(|s| {
                let mut row = [0usize; 8];
                for (inp, slot) in row.iter_mut().enumerate() {
                    *slot = num(&step(
                        &mut m,
                        &bits(s, k),
                        inp & 1 == 1,
                        inp & 2 == 2,
                        inp & 4 == 4,
                    ));
                }
                row
            })
            .collect();
        Oracle { k, next }
    }

    /// The reset image: every state reached by one clock with `rst = 1`, from any state.
    fn image(&self) -> Vec<usize> {
        let mut v: Vec<usize> = Vec::new();
        for row in &self.next {
            for inp in (1..8).step_by(2) {
                if !v.contains(&row[inp]) {
                    v.push(row[inp]);
                }
            }
        }
        v
    }

    fn reset_ok(&self, init: usize) -> bool {
        self.image().iter().all(|&s| s == init)
    }

    fn holds(&self, p: &RandPred, s: usize) -> bool {
        p.native(&bits(s, self.k))
    }

    fn base_ok(&self, p: &RandPred) -> bool {
        self.image().iter().all(|&s| self.holds(p, s))
    }

    fn step_ok(&self, p: &RandPred) -> bool {
        (0..1usize << self.k)
            .filter(|&s| self.holds(p, s))
            .all(|s| self.next[s].iter().all(|&t| self.holds(p, t)))
    }

    /// Explicit-state reachability from the reset image: does `P` hold on every state?
    fn reachable_ok(&self, p: &RandPred) -> bool {
        let mut seen = vec![false; 1 << self.k];
        let mut todo = self.image();
        while let Some(s) = todo.pop() {
            if std::mem::replace(&mut seen[s], true) {
                continue;
            }
            if !self.holds(p, s) {
                return false;
            }
            todo.extend(self.next[s].iter().copied());
        }
        true
    }

    /// `P` on `s_0 .. s_{n-1}`: the image, then `n - 1` more clocks of any input.
    fn bounded_ok(&self, p: &RandPred, n: usize) -> bool {
        let mut layer = self.image();
        for step in 0..n {
            if layer.iter().any(|&s| !self.holds(p, s)) {
                return false;
            }
            if step + 1 < n {
                let mut nxt: Vec<usize> = Vec::new();
                for &s in &layer {
                    for &t in &self.next[s] {
                        if !nxt.contains(&t) {
                            nxt.push(t);
                        }
                    }
                }
                layer = nxt;
            }
        }
        true
    }
}

#[derive(Default, Debug)]
struct Tally {
    ok: usize,
    cex_base: usize,
    cex_step_benign: usize,
    cex_step_real: usize,
    no_verdict: usize,
    reset_ok: usize,
    reset_bad: usize,
    bmc_ok: usize,
    bmc_bad: usize,
}

fn no_verdict(e: &Failure) -> bool {
    matches!(e.code(), Some(Code::Hw06 | Code::Hw07))
}

#[test]
fn the_engine_agrees_with_explicit_state_enumeration_on_random_designs() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut t = Tally::default();
    for round in 0..400 {
        let k = 1 + rng.below(5);
        let net = random_design(&mut rng, k);
        let o = Oracle::new(&net, k);
        let rst = RstInput;
        let limits = Limits::default();

        // reset (init all 0).
        let claim = Claim::reset("gate/f/reset", "fuzz", &rst, &vec![false; k]);
        match prove(&claim, &net, &limits) {
            Ok(_) => {
                assert!(
                    o.reset_ok(0),
                    "round {round}: reset accepted but the oracle disagrees"
                );
                t.reset_ok += 1;
            }
            Err(Failure::Counterexample(_)) => {
                assert!(
                    !o.reset_ok(0),
                    "round {round}: reset refused but the oracle agrees"
                );
                t.reset_bad += 1;
            }
            Err(e) if no_verdict(&e) => t.no_verdict += 1,
            Err(e) => panic!("round {round}: reset: {e}"),
        }

        // 1-induction and bmc of a random predicate.
        let p = RandPred::random(&mut rng, k);
        let inv = Claim::invariant("gate/f/inv", "fuzz", &rst).with_predicate(&p);
        match prove(&inv, &net, &limits) {
            Ok(r) => {
                assert_eq!(r.rows.len(), 2);
                // SOUNDNESS: checked implies no reachable violation.
                assert!(
                    o.reachable_ok(&p),
                    "round {round}: UNSOUND, accepted {p:?} but a reachable state violates it"
                );
                assert!(o.base_ok(&p) && o.step_ok(&p), "round {round}: {p:?}");
                t.ok += 1;
            }
            Err(Failure::Counterexample(c)) => {
                if c.claim.ends_with("/base") {
                    assert!(!o.base_ok(&p), "round {round}: base refused, oracle holds");
                    assert!(
                        !o.reachable_ok(&p),
                        "round {round}: an image state violates P"
                    );
                    t.cex_base += 1;
                } else {
                    assert!(c.claim.ends_with("/step"), "{}", c.claim);
                    assert!(
                        o.base_ok(&p),
                        "round {round}: the base would have failed first"
                    );
                    assert!(
                        !o.step_ok(&p),
                        "round {round}: step refused, oracle inductive"
                    );
                    if o.reachable_ok(&p) {
                        t.cex_step_benign += 1;
                    } else {
                        t.cex_step_real += 1;
                    }
                }
            }
            Err(e) if no_verdict(&e) => t.no_verdict += 1,
            Err(e) => panic!("round {round}: invariant: {e}"),
        }

        let n = 1 + rng.below(4);
        let bmc = Claim::bmc("gate/f/bmc", "fuzz", &rst, n as u32).with_predicate(&p);
        match prove(&bmc, &net, &limits) {
            Ok(r) => {
                assert!(
                    o.bounded_ok(&p, n),
                    "round {round}: bmc({n}) accepted {p:?}, oracle disagrees"
                );
                assert_eq!(r.rows[0].bounded, Some(n as u32));
                t.bmc_ok += 1;
            }
            Err(Failure::Counterexample(_)) => {
                assert!(
                    !o.bounded_ok(&p, n),
                    "round {round}: bmc({n}) refused {p:?}, oracle holds"
                );
                t.bmc_bad += 1;
            }
            Err(e) if no_verdict(&e) => t.no_verdict += 1,
            Err(e) => panic!("round {round}: bmc: {e}"),
        }
    }
    eprintln!("fuzz tally: {t:?}");
    // The fuzz must actually exercise both verdicts of every claim kind.
    assert!(t.ok >= 5, "{t:?}");
    assert!(t.cex_base >= 3 && t.cex_step_real >= 3, "{t:?}");
    assert!(t.cex_step_benign >= 1, "{t:?}");
    assert!(t.reset_ok >= 3 && t.reset_bad >= 3, "{t:?}");
    assert!(t.bmc_ok >= 3 && t.bmc_bad >= 3, "{t:?}");
    assert!(t.no_verdict < 400 * 3 / 2, "too many undecided: {t:?}");
}
