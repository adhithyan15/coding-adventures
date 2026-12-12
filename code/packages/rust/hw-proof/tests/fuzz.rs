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
//! * The designs have 1 to 5 flops (so at most 2^5 states times 8 input points for the oracle).
//!   Half are shift chains (`chain_design`: depth in the reachable set), half random logic with
//!   a mix of `DFF`, `DFF_R`, `DFF_S` and `DFF_RS` flops (the latter two reset by `rst` and set
//!   by `a`), gated, held and unreset flops. The claims carry 1 to 3 conjuncts (the oracle checks
//!   the conjunction as the premise of every step row), a random environment over the input
//!   pins that restricts the oracle's transitions, a reset predicate that is any truth table over
//!   the pins `rst`, `a`, `b` (not only `rst`), and a random initial value. One scenario per
//!   three designs goes through `gen` with a reset claim, the invariant and a step claim stated
//!   under it (its specification is the design's own transition table), cross-checked against
//!   the oracle.
//! * **Predicates chosen to sit on the boundaries.** A random predicate is rarely interesting,
//!   so most rounds derive the conjuncts from the oracle's own reachability: the exact
//!   reachable set (inductive), a *loose* superset of it (a TRUE invariant that is usually
//!   not inductive: an unreachable state of the set steps outside it, the benign
//!   counterexample to induction), or the states within a few clocks of the reset image (it
//!   holds on the first clocks and fails at a known later one).
//! * **bmc depths chosen at the boundary.** Two thirds of the depths are the oracle's
//!   first-violation depth `d` (the claim must be refused: the violation is at the LAST clock
//!   of the unrolling) and `d - 1` (it must pass: no clock too many is read). An engine that
//!   skipped its last clock, or read one more, would be caught there and nowhere else; both
//!   are tallied.
//! * `HW06` (no control: the property is insensitive to every edit) and `HW07` (a vacuous
//!   constraint set) are no verdict, never a pass; they are counted. Anything else (an
//!   internal error, a code that makes no sense) fails the test.

mod common;
use common::*;
use gate_netlist_format::Netlist;
use hnl_builder::{NetlistBuilder, Sig};
use hnl_flat::{FlatNetlist, Machine};
use hw_proof::{BvDomain, Claim, Code, Failure, Job, Limits, Pred, SpecIo};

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
    let mut net = flat(nl);
    // Ids: 0 and 1 are the constants, then `clk` 2, `rst` 3, `a` 4, `b` 5. A `DFF_R` becomes a
    // `DFF_S` (set by `rst`) or a `DFF_RS` (reset by `rst`, set by `a`) a third of the time each.
    for f in &mut net.flops {
        if f.kind == hnl_flat::FlopKind::DffR {
            match rng.below(3) {
                0 => {
                    f.kind = hnl_flat::FlopKind::DffS;
                    f.s = f.r.take();
                }
                1 => {
                    f.kind = hnl_flat::FlopKind::DffRs;
                    f.s = Some(4);
                }
                _ => {}
            }
        }
    }
    net
}

/// A **shift chain**: `q0 <- f(a, b, q..)` for a random small `f`, then `q1 <- q0`,
/// `q2 <- q1`, ... every flop reset by `rst`. Same ports as [`random_design`].
///
/// The random designs above mostly fall into a fixed point one clock after reset, so their
/// reachable set has no depth and few interesting unreachable states. A chain has both:
///
/// ```text
///   clock after reset      0      1      2      3
///   bits that can be 1     none   q0     q0,q1  q0,q1,q2     (a new layer of states per clock)
/// ```
///
/// so "the states within r clocks of reset" is violated for the first time at a known later
/// clock (what a bmc depth on the boundary needs), and when `f` forbids some patterns (say
/// `q0 <- a & !q0`: never two adjacent ones) the reachable set is a true invariant whose
/// loose supersets are **not inductive**: an unreachable pattern shifts into another
/// unreachable pattern that the superset happens not to hold.
fn chain_design(rng: &mut Rng, k: usize) -> FlatNetlist {
    let mut b = NetlistBuilder::new("chain");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let a = b.input_bit("a");
    let inb = b.input_bit("b");
    let q: Vec<Sig> = (0..k).map(|i| b.wire(&format!("q{i}"))).collect();
    let mut pool: Vec<Sig> = vec![a, inb];
    pool.extend(&q);
    let mut f = a;
    for _ in 0..(1 + rng.below(3)) {
        let (x, y) = (pool[rng.below(pool.len())], pool[rng.below(pool.len())]);
        f = match rng.below(5) {
            0 => b.and(f, x),
            1 => b.or(f, x),
            2 => b.xor(f, x),
            3 => {
                let n = b.not(x);
                b.and(f, n)
            }
            _ => b.mux(x, f, y),
        };
        pool.push(f);
    }
    b.dff_r_into(f, clk, rst, q[0]);
    for i in 1..k {
        b.dff_r_into(q[i - 1], clk, rst, q[i]);
    }
    b.output_bus("q", &q);
    flat(b.finish().expect("builds"))
}

/// A random predicate over the state bits in reverse Polish form.
#[derive(Clone, Debug)]
enum Op {
    Bit(usize),
    Not,
    And,
    Or,
    Xor,
    /// A leaf: the state is a member of the set (indexed by the state as a number).
    Member(Vec<bool>),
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
                Op::Member(set) => {
                    let n = s
                        .iter()
                        .enumerate()
                        .fold(0, |a, (i, &b)| a | (usize::from(b) << i));
                    st.push(set[n]);
                }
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
                Op::Member(set) => {
                    let w = d.width(&io.state);
                    let mut acc = d.constant(1, 0);
                    for (n, _) in set.iter().enumerate().filter(|(_, &m)| m) {
                        let c = d.constant(w, n as u128);
                        let is = d.eq(&io.state, &c);
                        acc = d.or(&acc, &is);
                    }
                    st.push(acc);
                }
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

/// A predicate over the input pins `(rst, a, b)` that is true exactly on the points whose bit is
/// set in `mask` (point = `rst | a << 1 | b << 2`).
struct TruthPred(u8);

impl Pred for TruthPred {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let lit = |d: &mut D, v: &D::V, bit: bool| if bit { v.clone() } else { d.not(v) };
        let mut acc = d.constant(1, 0);
        for point in 0..8usize {
            if self.0 >> point & 1 == 0 {
                continue;
            }
            let r = lit(d, &io.inputs[1], point & 1 == 1);
            let a = lit(d, &io.inputs[2], point & 2 == 2);
            let b = lit(d, &io.inputs[3], point & 4 == 4);
            let ra = d.and(&r, &a);
            let term = d.and(&ra, &b);
            acc = d.or(&acc, &term);
        }
        acc
    }
}

/// The design's own transition and output tables as a step specification.
struct TableSpec {
    k: usize,
    next: Vec<[usize; 8]>,
    out: Vec<[usize; 8]>,
}

impl hw_proof::Spec for TableSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> hw_proof::SpecOut<D::V> {
        let ra = d.concat(&io.inputs[2], &io.inputs[1]);
        let inp = d.concat(&io.inputs[3], &ra);
        let mut next = d.constant(self.k, 0);
        let mut out = d.constant(self.k, 0);
        for s in 0..1usize << self.k {
            let cs = d.constant(self.k, s as u128);
            let is_s = d.eq(&io.state, &cs);
            for i in 0..8usize {
                let ci = d.constant(3, i as u128);
                let is_i = d.eq(&inp, &ci);
                let cond = d.and(&is_s, &is_i);
                let n = d.constant(self.k, self.next[s][i] as u128);
                let o = d.constant(self.k, self.out[s][i] as u128);
                next = d.mux(&cond, &n, &next);
                out = d.mux(&cond, &o, &out);
            }
        }
        hw_proof::SpecOut {
            outputs: vec![out],
            next: Some(next),
        }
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
    /// The outputs at the same points.
    out: Vec<[usize; 8]>,
    /// The input points the environment allows.
    env: [bool; 8],
    /// The input points that are a reset (and allowed).
    rst: [bool; 8],
}

impl Oracle {
    fn new(net: &FlatNetlist, k: usize, env_mask: u8, rst_mask: u8) -> Oracle {
        let mut m = Machine::new(net).unwrap();
        let num = |v: &[bool]| {
            v.iter()
                .enumerate()
                .fold(0, |a, (i, &b)| a | (usize::from(b) << i))
        };
        let mut out = Vec::new();
        let next = (0..1usize << k)
            .map(|s| {
                let mut row = [0usize; 8];
                let mut orow = [0usize; 8];
                for (inp, slot) in row.iter_mut().enumerate() {
                    let u = [false, inp & 1 == 1, inp & 2 == 2, inp & 4 == 4];
                    m.set_state(&bits(s, k)).unwrap();
                    orow[inp] = num(&m.outputs(&u).unwrap());
                    *slot = num(&step(
                        &mut m,
                        &bits(s, k),
                        inp & 1 == 1,
                        inp & 2 == 2,
                        inp & 4 == 4,
                    ));
                }
                out.push(orow);
                row
            })
            .collect();
        let env: [bool; 8] = std::array::from_fn(|p| env_mask >> p & 1 == 1);
        let rst: [bool; 8] = std::array::from_fn(|p| env[p] && rst_mask >> p & 1 == 1);
        Oracle {
            k,
            next,
            out,
            env,
            rst,
        }
    }

    /// The reset image: every state reached by one clock on a reset input point, from any state.
    fn image(&self) -> Vec<usize> {
        let mut v: Vec<usize> = Vec::new();
        for row in &self.next {
            for inp in (0..8).filter(|&p| self.rst[p]) {
                if !v.contains(&row[inp]) {
                    v.push(row[inp]);
                }
            }
        }
        v
    }

    /// Successors of `s` under the environment.
    fn succ(&self, s: usize) -> impl Iterator<Item = usize> + '_ {
        (0..8)
            .filter(|&p| self.env[p])
            .map(move |p| self.next[s][p])
    }

    /// Whether a reset point exists at all (otherwise `Rst and Env` is vacuous).
    fn has_reset(&self) -> bool {
        self.rst.iter().any(|&b| b)
    }

    fn reset_ok(&self, init: usize) -> bool {
        self.image().iter().all(|&s| s == init)
    }

    fn holds(&self, p: &RandPred, s: usize) -> bool {
        p.native(&bits(s, self.k))
    }

    fn holds_all(&self, ps: &[RandPred], s: usize) -> bool {
        ps.iter().all(|p| self.holds(p, s))
    }

    fn base_ok(&self, p: &RandPred) -> bool {
        self.image().iter().all(|&s| self.holds(p, s))
    }

    /// Step row `j` of a set: from every state where the whole set holds, every allowed
    /// successor satisfies conjunct `j`.
    fn step_ok(&self, ps: &[RandPred], j: usize) -> bool {
        (0..1usize << self.k)
            .filter(|&s| self.holds_all(ps, s))
            .all(|s| self.succ(s).all(|t| self.holds(&ps[j], t)))
    }

    fn rows_ok(&self, ps: &[RandPred]) -> bool {
        (0..ps.len()).all(|j| self.base_ok(&ps[j]) && self.step_ok(ps, j))
    }

    /// The states reachable from the reset image under the environment.
    fn reachable(&self) -> Vec<bool> {
        let mut seen = vec![false; 1 << self.k];
        let mut todo = self.image();
        while let Some(s) = todo.pop() {
            if !std::mem::replace(&mut seen[s], true) {
                todo.extend(self.succ(s));
            }
        }
        seen
    }

    /// The states within `r` clocks of the reset image (`r = 0`: the image itself).
    fn within(&self, r: usize) -> Vec<bool> {
        let mut seen = vec![false; 1 << self.k];
        let mut layer = self.image();
        for depth in 0..=r {
            let mut nxt: Vec<usize> = Vec::new();
            for &s in &layer {
                if !std::mem::replace(&mut seen[s], true) && depth < r {
                    nxt.extend(self.succ(s));
                }
            }
            layer = nxt;
        }
        seen
    }

    /// The smallest `n <= max` for which `bmc(n)` is false: the first clock at which some
    /// state violates the set is clock `n - 1`, the last one a `bmc(n)` unrolling reads.
    fn first_violation(&self, ps: &[RandPred], max: usize) -> Option<usize> {
        (1..=max).find(|&n| !self.bounded_ok(ps, n))
    }

    /// Explicit-state reachability from the reset image: does the set hold on every state?
    fn reachable_ok(&self, ps: &[RandPred]) -> bool {
        let mut seen = vec![false; 1 << self.k];
        let mut todo = self.image();
        while let Some(s) = todo.pop() {
            if std::mem::replace(&mut seen[s], true) {
                continue;
            }
            if !self.holds_all(ps, s) {
                return false;
            }
            todo.extend(self.succ(s));
        }
        true
    }

    /// The set on `s_0 .. s_{n-1}`: the image, then `n - 1` more clocks of any allowed input.
    fn bounded_ok(&self, ps: &[RandPred], n: usize) -> bool {
        let mut layer = self.image();
        for step in 0..n {
            if layer.iter().any(|&s| !self.holds_all(ps, s)) {
                return false;
            }
            if step + 1 < n {
                let mut nxt: Vec<usize> = Vec::new();
                for &s in &layer {
                    for t in self.succ(s) {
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

/// A predicate with state: the wrapped predicate on the symbolic calls whose index is
/// `phase` modulo `period`, the constant TRUE (the weakest predicate, which every obligation
/// about it proves at once) on the others. Its concrete form is always the wrapped one.
///
/// The engine calls a predicate once per build and compares the builds, so the only way such
/// a predicate is accepted is that its two faces are the same graph.
struct TwoFaced<'a> {
    inner: &'a RandPred,
    calls: std::cell::Cell<usize>,
    period: usize,
    phase: usize,
}

impl Pred for TwoFaced<'_> {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        if !std::any::type_name::<D>().ends_with("Symbolic") {
            return self.inner.eval(d, io);
        }
        let n = self.calls.get();
        self.calls.set(n + 1);
        if n % self.period == self.phase {
            self.inner.eval(d, io)
        } else {
            d.constant(1, 1)
        }
    }
}

#[derive(Default, Debug)]
struct Tally {
    /// The stateful mode: runs, runs refused because two builds differed, runs accepted
    /// (only ever with the honest rows).
    stateful: usize,
    stateful_drift: usize,
    stateful_ok: usize,
    ok: usize,
    cex_base: usize,
    cex_step_benign: usize,
    cex_step_real: usize,
    no_verdict: usize,
    reset_ok: usize,
    reset_bad: usize,
    bmc_ok: usize,
    bmc_bad: usize,
    multi_conjunct_ok: usize,
    with_env: usize,
    cite_ok: usize,
    cite_refused: usize,
    /// `bmc(d)` refused where `d >= 2` is the oracle's first-violation depth: the violation
    /// is at the last clock of the unrolling and at no earlier one.
    bmc_bad_at_last_clock: usize,
    /// `bmc(d - 1)` accepted: one clock short of the first violation.
    bmc_ok_just_before: usize,
    /// The predicate modes that were drawn.
    loose: usize,
    shallow: usize,
    chains: usize,
}

fn no_verdict(e: &Failure) -> bool {
    matches!(e.code(), Some(Code::Hw06 | Code::Hw07))
}

/// The index of the conjunct a row id names (`gate/f/inv/c1/step` is 1; an unnamed one is 0).
fn conjunct_of(row: &str, many: bool) -> usize {
    if !many {
        return 0;
    }
    let parts: Vec<&str> = row.split('/').collect();
    parts[parts.len() - 2][1..].parse().unwrap()
}

/// The claim under the environment `env`, when there is one.
fn wenv<'a>(has_env: bool, env: &'a TruthPred, c: Claim<'a>) -> Claim<'a> {
    if has_env {
        c.with_env("gate/f/env", env)
    } else {
        c
    }
}

#[test]
fn the_engine_agrees_with_explicit_state_enumeration_on_random_designs() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut t = Tally::default();
    for round in 0..300 {
        let k = 1 + rng.below(5);
        // Every other design is a shift chain (depth in its reachable set); the others are
        // random logic with every reset style.
        let chain = rng.below(2) == 0;
        let net = if chain {
            chain_design(&mut rng, k.max(2))
        } else {
            random_design(&mut rng, k)
        };
        let k = net.flops.len();
        t.chains += usize::from(chain);
        // The reset predicate: the pin `rst` or any truth table over (rst, a, b); the
        // environment: none, or any non-empty truth table over the input pins.
        let rst_mask = if rng.below(2) == 0 {
            0xAA
        } else {
            1 + rng.below(255) as u8
        };
        let env_mask = if rng.below(2) == 0 {
            0xFF
        } else {
            1 + rng.below(255) as u8
        };
        let rst = TruthPred(rst_mask);
        let env = TruthPred(env_mask);
        let has_env = env_mask != 0xFF;
        t.with_env += usize::from(has_env);
        let o = Oracle::new(&net, k, env_mask, rst_mask);
        let limits = Limits::default();

        // reset, to a random initial value (all zeros half of the time).
        let init_n = if rng.below(2) == 0 {
            0
        } else {
            rng.below(1 << k)
        };
        let claim = wenv(
            has_env,
            &env,
            Claim::reset("gate/f/reset", "fuzz", &rst, &bits(init_n, k)),
        );
        match prove(&claim, &net, &limits) {
            Ok(_) => {
                assert!(
                    o.has_reset() && o.reset_ok(init_n),
                    "round {round}: reset accepted but the oracle disagrees"
                );
                t.reset_ok += 1;
            }
            Err(Failure::Counterexample(_)) => {
                assert!(
                    !o.reset_ok(init_n),
                    "round {round}: reset refused but the oracle agrees"
                );
                t.reset_bad += 1;
            }
            Err(e) if no_verdict(&e) => t.no_verdict += 1,
            Err(e) => panic!("round {round}: reset: {e}"),
        }

        // 1-induction and bmc of one to three random conjuncts.
        let m = 1 + rng.below(3);
        // How the conjuncts are chosen (see the module documentation). Without a reset point
        // there is no image to derive anything from: random.
        //
        //   0 random     any predicate over the state bits
        //   1 informed   conjunct 0 is exactly the reachable set, the others supersets of it:
        //                inductive as a set, so the accepting paths get exercised
        //   2 loose      EVERY conjunct holds the reachable set and the same random unreachable
        //                states U, so the conjunction is reach + U: true on every reachable
        //                state, and not inductive as soon as a state of U steps outside
        //   3 shallow    the states within r clocks of the reset image: true for r + 1 clocks
        //                of a bmc and false at the next when the design keeps moving
        let mode = if o.has_reset() {
            [0, 0, 1, 1, 2, 2, 2, 3, 3, 3, 3, 3][rng.below(12)]
        } else {
            0
        };
        t.loose += usize::from(mode == 2);
        t.shallow += usize::from(mode == 3);
        let reach = o.reachable();
        let core: Vec<bool> = match mode {
            2 => reach.iter().map(|&r| r || rng.below(2) == 0).collect(),
            3 => o.within(rng.below(2)),
            _ => reach.clone(),
        };
        let ps: Vec<RandPred> = (0..m)
            .map(|j| {
                if mode == 0 {
                    RandPred::random(&mut rng, k)
                } else {
                    let set: Vec<bool> = core
                        .iter()
                        .map(|&r| r || (j > 0 && rng.below(3) == 0))
                        .collect();
                    RandPred(vec![Op::Member(set)])
                }
            })
            .collect();
        let build_inv = || {
            let mut c = Claim::invariant("gate/f/inv", "fuzz", &rst);
            if m == 1 {
                c = c.with_predicate(&ps[0]);
            } else {
                for (j, p) in ps.iter().enumerate() {
                    c = c.with_conjunct(&format!("c{j}"), p);
                }
            }
            wenv(has_env, &env, c.into())
        };
        let mut inv_accepted = false;
        match prove(&build_inv(), &net, &limits) {
            Ok(r) => {
                inv_accepted = true;
                assert_eq!(r.rows.len(), 2 * m);
                // SOUNDNESS: checked implies no reachable violation.
                assert!(
                    o.has_reset() && o.reachable_ok(&ps),
                    "round {round}: UNSOUND, accepted {ps:?} but a reachable state violates it"
                );
                assert!(o.rows_ok(&ps), "round {round}: {ps:?}");
                t.ok += 1;
                t.multi_conjunct_ok += usize::from(m > 1);
            }
            Err(Failure::Counterexample(c)) => {
                let j = conjunct_of(&c.claim, m > 1);
                // The rows run in the order base_0, step_0, base_1, step_1 ...: every row
                // before the refused one holds.
                for i in 0..j {
                    assert!(o.base_ok(&ps[i]) && o.step_ok(&ps, i), "round {round}");
                }
                if c.claim.ends_with("/base") {
                    assert!(
                        !o.base_ok(&ps[j]),
                        "round {round}: base refused, oracle holds"
                    );
                    t.cex_base += 1;
                } else {
                    assert!(c.claim.ends_with("/step"), "{}", c.claim);
                    assert!(
                        o.base_ok(&ps[j]),
                        "round {round}: the base would fail first"
                    );
                    assert!(
                        !o.step_ok(&ps, j),
                        "round {round}: step refused, oracle inductive"
                    );
                    if o.reachable_ok(&ps) {
                        t.cex_step_benign += 1;
                    } else {
                        t.cex_step_real += 1;
                    }
                }
            }
            Err(e) if no_verdict(&e) => t.no_verdict += 1,
            Err(e) => panic!("round {round}: invariant: {e}"),
        }

        // The depth. When the oracle finds a boundary, five depths in six sit on it: the first
        // depth `d` at which bmc is false (the violation is at the LAST clock read, so an
        // engine that dropped its last clock would accept), and `d - 1` (an engine that read a
        // clock too many would refuse).
        let first = o.first_violation(&ps, 6);
        let n = match (rng.below(6), first) {
            (1..=2, Some(d)) => d,
            (3..=5, Some(d)) if d >= 2 => d - 1,
            _ => 1 + rng.below(4),
        };
        let mut bmc = Claim::bmc("gate/f/bmc", "fuzz", &rst, n as u32);
        for (j, p) in ps.iter().enumerate() {
            bmc = bmc.with_conjunct(&format!("c{j}"), p);
        }
        match prove(&wenv(has_env, &env, bmc.into()), &net, &limits) {
            Ok(r) => {
                assert!(
                    o.has_reset() && o.bounded_ok(&ps, n),
                    "round {round}: bmc({n}) accepted {ps:?}, oracle disagrees"
                );
                assert_eq!(r.rows[0].bounded, Some(n as u32));
                t.bmc_ok += 1;
                t.bmc_ok_just_before += usize::from(first == Some(n + 1));
            }
            Err(Failure::Counterexample(_)) => {
                assert!(
                    !o.bounded_ok(&ps, n),
                    "round {round}: bmc({n}) refused {ps:?}, oracle holds"
                );
                t.bmc_bad += 1;
                t.bmc_bad_at_last_clock += usize::from(first == Some(n) && n >= 2);
            }
            Err(e) if no_verdict(&e) => t.no_verdict += 1,
            Err(e) => panic!("round {round}: bmc: {e}"),
        }

        // The stateful mode: the same conjuncts, each honest on one symbolic call in `period`
        // and TRUE on the others. Whatever the engine says, it must not accept a set the
        // oracle refuses; and it accepts only when the faces cannot be told apart.
        {
            let period = 2 + rng.below(3);
            let faced: Vec<TwoFaced<'_>> = ps
                .iter()
                .map(|p| TwoFaced {
                    inner: p,
                    calls: std::cell::Cell::new(0),
                    period,
                    phase: rng.below(period),
                })
                .collect();
            let as_bmc = rng.below(2) == 0;
            let mut c = if as_bmc {
                Claim::bmc("gate/f/two", "fuzz", &rst, n as u32)
            } else {
                Claim::invariant("gate/f/two", "fuzz", &rst)
            };
            for (j, p) in faced.iter().enumerate() {
                c = c.with_conjunct(&format!("c{j}"), p);
            }
            t.stateful += 1;
            let outcome = prove(&wenv(has_env, &env, c.into()), &net, &limits);
            match outcome {
                Ok(_) => {
                    let sound = if as_bmc {
                        o.bounded_ok(&ps, n)
                    } else {
                        o.reachable_ok(&ps) && o.rows_ok(&ps)
                    };
                    assert!(
                        o.has_reset() && sound,
                        "round {round}: UNSOUND, a two-faced {ps:?} accepted (bmc {as_bmc})"
                    );
                    t.stateful_ok += 1;
                }
                Err(e) => {
                    let m = e.to_string();
                    t.stateful_drift += usize::from(
                        e.code() == Some(Code::Hw10) && m.contains("changed between two builds"),
                    );
                }
            }
        }

        // The citation scenario: a reset claim, the invariant, and a step claim (the design's
        // own transition table as its specification) stated under the invariant. Run on
        // every small design whose invariant was accepted (so the closing path is common) and
        // on one design in three whatever the invariant did.
        if (round % 3 == 0 || inv_accepted) && k <= 3 {
            let spec = TableSpec {
                k,
                next: o.next.clone(),
                out: o.out.clone(),
            };
            // The reset value is the image's state when it is a single one.
            let cinit = o.image().first().copied().unwrap_or(0);
            let reset = wenv(
                has_env,
                &env,
                Claim::reset("gate/f/reset", "fuzz", &rst, &bits(cinit, k)),
            );
            let step = {
                let mut c = Claim::step("gate/f/step", "fuzz", &spec)
                    .with_inv("gate/f/inv", "gate/f/reset", &ps[0])
                    .with_rst(&rst);
                for p in &ps[1..] {
                    c = c.with_inv_conjunct(p);
                }
                wenv(has_env, &env, c)
            };
            let jobs = vec![
                Job {
                    claim: reset,
                    net: &net,
                },
                Job {
                    claim: build_inv(),
                    net: &net,
                },
                Job {
                    claim: step,
                    net: &net,
                },
            ];
            // With one conjunct the invariant claim states it unnamed; the digest of a set of
            // one is the same either way.
            match gen("f", &limits, &jobs) {
                Ok(g) => {
                    assert!(
                        o.has_reset() && o.reset_ok(cinit) && o.rows_ok(&ps),
                        "round {round}: the closure emitted rows the oracle does not support"
                    );
                    let rr = hw_proof::rungs(&g.rows);
                    for (row, rung) in g.rows.iter().zip(&rr) {
                        if row.id.starts_with("gate/f/step/miter") {
                            assert_eq!(*rung, hw_proof::Rung::Checked, "round {round}");
                            assert_eq!(row.cites.len(), 1 + 2 * m, "round {round}");
                        }
                    }
                    t.cite_ok += 1;
                }
                Err(e) if no_verdict(&e) => t.no_verdict += 1,
                Err(Failure::Counterexample(c)) => {
                    assert!(
                        !c.claim.starts_with("gate/f/step"),
                        "round {round}: the exact specification was refused: {c:?}"
                    );
                    if c.claim.starts_with("gate/f/reset") {
                        assert!(!o.reset_ok(cinit), "round {round}");
                    } else {
                        assert!(!o.rows_ok(&ps), "round {round}");
                    }
                    t.cite_refused += 1;
                }
                Err(e) => panic!("round {round}: citation scenario: {e}"),
            }
        }
    }
    eprintln!("fuzz tally: {t:?}");
    // The fuzz must actually exercise both verdicts of every claim kind, and the boundaries.
    // Observed on this seed: ok 94, multi 58, cex_base 26, step_real 44, step_benign 23,
    // reset_ok 62, reset_bad 211, bmc_ok 157, bmc_bad 43, of which 15 at the last clock of the
    // unrolling; 28 bmc accepted one clock short of the first violation; env 136, cite_ok 24,
    // cite_refused 50, no_verdict 251; 72 loose and 107 shallow predicate sets, 159 chains;
    // stateful 300, of which 259 refused on the build comparison and 0 accepted.
    //
    // Every bound is a LOWER bound at about half of the observed count (never the observed
    // count itself): a generator change that hollows a category out fails here, and one that
    // merely moves the numbers does not.
    assert!(t.ok >= 40 && t.multi_conjunct_ok >= 25, "{t:?}");
    assert!(t.cex_base >= 9 && t.cex_step_real >= 25, "{t:?}");
    assert!(t.cex_step_benign >= 10, "{t:?}");
    assert!(t.reset_ok >= 35 && t.reset_bad >= 100, "{t:?}");
    assert!(t.bmc_ok >= 70 && t.bmc_bad >= 24, "{t:?}");
    assert!(t.bmc_bad_at_last_clock >= 7, "{t:?}");
    assert!(t.bmc_ok_just_before >= 12, "{t:?}");
    assert!(t.with_env >= 75, "{t:?}");
    assert!(t.cite_ok >= 8 && t.cite_refused >= 20, "{t:?}");
    assert!(t.loose >= 35 && t.shallow >= 60 && t.chains >= 75, "{t:?}");
    assert!(t.no_verdict < 340, "too many undecided: {t:?}");
    // The stateful mode ran every round and most of its runs died on the build comparison.
    assert!(t.stateful >= 290 && t.stateful_drift >= 130, "{t:?}");
}
