//! # Lane non-interference (obligations P5 and P5s, GPU00 section 7.3)
//!
//! The four lanes of Ingot-G1 are four instances of one module. P3 and P4 check, on a cut of the
//! real chip per lane, that lane `k` computes `lane_step(own state, shared signals, k)`. That says
//! nothing about what else lane `k` *reads*, and nothing about whether a lane is read by anything
//! it should not be. This file is the second half of the argument: the lanes do not touch each
//! other, and the shared side does not depend on any lane.
//!
//! ```text
//!   shared side: front (ir, done), brick (h, v, hs, vs), lead (f, grp, frm, hold sync)
//!        |  ^                           the display (6 colour flops) reads the four lanes' `d`
//!        v  |  nothing flows up         and nothing else of a lane
//!   lane 0   lane 1   lane 2   lane 3   45 flops each: r0..r3, moff, c, d
//!        \      |       |      /
//!         +-----+--d----+-----+----> display: d[h[3:2]] AND active --> colour flops
//! ```
//!
//! ## P5s: the structural check (kind `structural`)
//!
//! A traversal of the **flat** netlist of the whole chip, as a graph over its 229 flops. For each
//! flop, the *cone* is the set of flops and input pins its `D` and `R` pins read through
//! combinational cells only. Four findings are asserted:
//!
//! ```text
//!   (a) lane k reads only shared flops and its own      cone(lane k flops) has no other lane's
//!                                                        flop, no colour flop, no sync flop,
//!                                                        and of the pins only `rst_n`
//!   (b) the shared side is lane-free                     the TRANSITIVE closure of the cones of
//!                                                        h v f done ir grp frm hold hs vs and of
//!                                                        every pin but the colour pins holds no
//!                                                        lane flop (so a lane cannot perturb the
//!                                                        timing, the fetch or the strobes, ever)
//!   (c) colour sees a lane only through its `d`          each colour flop is `AND(shown, active)`;
//!                                                        `shown` reads exactly the four lanes' `d`
//!                                                        bit of ITS colour bit, and `h[2]` `h[3]`;
//!                                                        `active` reads no lane at all
//!   (d) nothing but a lane and the display reads a lane  follows from (a) and (b); stated here
//!                                                        because it is the direction a one-step
//!                                                        miter of a single lane does not see
//! ```
//!
//! That `shown` really is `d[h[3:2]]` (and not `d[h[1:0]]` or the reversed order) is a *function*,
//! not a graph property; it is checked by the engine on a cut of the chip per colour bit
//! ([`crate::display`], rows `top/display-b{i}`, rung `exhaustive` and `checked`), and (c) refuses
//! a select that reads any other counter bit.
//!
//! This traversal proves nothing about timing and nothing about what a lane computes. It is a
//! **structural** check: it reads the netlist's graph. It is reported under the kind
//! `structural` (never `exhaustive`) in `receipts/structure.txt`.
//!
//! ## P5: four two-copy SAT miters
//!
//! The graph argument is backed by a SAT question per lane `i`. Two copies of the chip's
//! next-state logic are put side by side (the **product** netlist, [`miter`]):
//!
//! ```text
//!                    +----------- copy A -----------+
//!   ui_in uio_in --->|  next-state logic of the chip |--> nextA[j]  --+
//!   rst_n ena        |                               |                +--> XOR --> diff[j]
//!   shared state --->|  (ONE set of state ports `q`: |--> nextB[j]  --+
//!   lane i state --->|   the two copies agree on it) |
//!   other lanes: a_k |  copy B reads its own b_k      |       diff must be 0 for every j
//!                    +-------------------------------+
//! ```
//!
//! * **inputs** are shared by both copies (every pin);
//! * **state** is one port per flop for the shared flops and lane `i`'s 45 flops, so the copies
//!   cannot differ there; the 135 flops of the three **other lanes** and the six **colour**
//!   flops have *two* ports each, `a` for copy A and `b` for copy B, and may differ arbitrarily;
//! * the question: can **any** next-state bit differ, among lane `i`'s 45 flops and the
//!   43 non-display shared flops (front, brick, lead and the two sync flops)? UNSAT, with a DRAT
//!   proof accepted by `drat-check`, says no.
//!
//! Each flop's *next value* is what the engine's step claims use: the `D` pin masked by the
//! asynchronous reset, `D AND NOT R`, and a flop's output as the cloud reads it is `Q AND NOT R`
//! (the engine's `q_eff`). The product netlist has no flop: the state is a set of free ports, as
//! in a lane cut, and the claim is combinational (`diff == 0`).
//!
//! The six colour flops are state of the shared side too, but they are **free per copy and not
//! compared**: their next value is `d[h[3:2]] AND active`, which depends on every lane by design
//! (it is the one place the lanes meet), so holding them equal in the two copies would not be an
//! inductive hypothesis (the next colour of copy A and of copy B differ as soon as the other lanes
//! do). Leaving them free is the sound reading: the compared bits must not read them at all. What
//! the colour flops may read is exactly what (c) and the display rows say.
//!
//! The miter does not assume symmetry between lanes, and fixing lane `i` while freeing every
//! other lane covers all ordered pairs `(i, j)` at once: four miters instead of twelve.
//!
//! ## What a single step does and does not say
//!
//! The miter is one step. The multi-step statement it supports is an induction, and it relies on
//! two structural clauses of P5s as well as the miter: (b), no lane flop and no colour flop is in
//! the closure of the shared side (the shared state follows from shared state and the pins alone),
//! and (a), each lane reads only shared nets and its own. Given these, and the miter's UNSAT (lane `i`'s next state and the 43 shared flops'
//! next states are equal in the two copies when the shared state, lane `i`'s state and the pins
//! are equal, whatever the other lanes and the colour flops hold), the pair of copies stay equal on
//! the 43 shared flops and lane `i`'s 45 flops forever when they start equal. The colour flops are
//! outside the induction: they are never read by what is compared. The one-step miter is the
//! machine-checked part; (a) and (b) are the structural part that has to hold on every step.
//!
//! ## What the P5 miters are worth on the real chip (and the honest limit)
//!
//! On the real chip the copies' cones of the compared flops read *only* shared ports and lane
//! `i`'s ports, so after the engine's structural hashing the XOR of copy A and copy B is the
//! constant 0: the row is a **collapsed miter** (a trivially unsatisfiable CNF), and the receipt
//! says so. That is the correct and expected result for a sound chip: there is nothing for a SAT
//! solver to search. Its value is in the **controls**: every planted cross-lane wire makes the
//! two copies differ and the miter SAT with a model that replays on two runs of the faulty chip
//! (`tests/noninterference.rs`).

use crate::blocks::LANES;
use crate::cutnet::flop_index_of;
use crate::timing_spec::SPEC_UO_COLOUR_BIT;
use hnl_flat::{Cell, CellKind, FlatNetlist, FlopKind, InputPort, OutputPort};
use hw_proof::{BvDomain, Spec, SpecIo, SpecOut};
use std::collections::HashMap;

// ------------------------------------------------------------------ roles --

/// What a flop of the chip is, as far as non-interference is concerned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// A flop of lane `k` (`u_lane{k}_*`): 45 of them per lane.
    Lane(usize),
    /// A display flop: the output register of colour bit `b` (`c[b]`), read directly by a pin.
    Colour(usize),
    /// One of the two sync flops `hs`, `vs` (the pin is the inversion of the flop).
    Sync,
    /// Everything else: the front end, the brick's counters, the glue: 41 flops.
    Shared,
}

/// The role of every flop of a chip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Roles {
    /// `of[k]` is the role of flop `k`.
    pub of: Vec<Role>,
}

/// The most flops the traversal's bit sets hold.
pub const MAX_FLOPS: usize = 256;

impl Roles {
    /// Classify the flops of the real chip. A netlist that does not have the shape (45 flops
    /// per lane, six colour flops read straight by pins, two sync flops behind inverters, 41
    /// others) is a refusal: the claims are about this chip, not about any netlist.
    pub fn of(top: &FlatNetlist) -> Result<Roles, String> {
        let n = top.flops.len();
        if n > MAX_FLOPS {
            return Err(format!(
                "{n} flops, the traversal holds at most {MAX_FLOPS}"
            ));
        }
        let mut of = vec![Role::Shared; n];
        for s in &top.symbols {
            let Some(k) = flop_index_of(top, s.id) else {
                continue;
            };
            for lane in 0..LANES {
                if s.name.starts_with(&format!("u_lane{lane}_")) {
                    of[k] = Role::Lane(lane);
                }
            }
        }
        let uo = crate::cutnet::output_bits(top, "uo_out")?;
        for (p, id) in uo.iter().enumerate() {
            match SPEC_UO_COLOUR_BIT[p] {
                Some(bit) => {
                    let k = flop_index_of(top, *id)
                        .ok_or_else(|| format!("uo_out[{p}] is not a flop output"))?;
                    of[k] = Role::Colour(bit);
                }
                None => {
                    let c0 = top.first_cell_id();
                    let cell = u64::from(*id)
                        .checked_sub(c0)
                        .and_then(|j| top.cells.get(j as usize))
                        .filter(|c| c.kind == CellKind::Not)
                        .ok_or_else(|| format!("uo_out[{p}] is not an inverter"))?;
                    let k = flop_index_of(top, cell.ins[0])
                        .ok_or_else(|| format!("uo_out[{p}] does not invert a flop"))?;
                    of[k] = Role::Sync;
                }
            }
        }
        let roles = Roles { of };
        let want = |r: Role| roles.of.iter().filter(|x| **x == r).count();
        let ok = (0..LANES).all(|k| want(Role::Lane(k)) == 45)
            && want(Role::Sync) == 2
            && (0..6).all(|b| want(Role::Colour(b)) == 1)
            && want(Role::Shared) == 41;
        if !ok {
            return Err(format!(
                "the roles of the flops are not the chip's (45 per lane, 6 colour, 2 sync, 41 shared): {:?}",
                [
                    want(Role::Lane(0)),
                    want(Role::Lane(1)),
                    want(Role::Lane(2)),
                    want(Role::Lane(3)),
                    want(Role::Sync),
                    want(Role::Shared)
                ]
            ));
        }
        if !top
            .flops
            .iter()
            .all(|f| f.kind == FlopKind::DffR && f.r.is_some() && f.s.is_none())
        {
            return Err("every flop must be a DFF_R with a reset pin".into());
        }
        Ok(roles)
    }

    /// The flops with role `r`.
    pub fn flops(&self, r: Role) -> Vec<usize> {
        (0..self.of.len()).filter(|&k| self.of[k] == r).collect()
    }

    /// Is flop `k` a flop of some lane?
    pub fn is_lane(&self, k: usize) -> bool {
        matches!(self.of[k], Role::Lane(_))
    }

    /// A name for flop `k` in a message: its role.
    pub fn describe(&self, top: &FlatNetlist, k: usize) -> String {
        let name = top
            .symbols
            .iter()
            .find(|s| flop_index_of(top, s.id) == Some(k))
            .map_or_else(|| format!("flop {k}"), |s| format!("{}[{}]", s.name, s.bit));
        format!("{name} ({:?})", self.of[k])
    }
}

// ------------------------------------------------------------------ cones --

/// The flops and the pins a signal reads through combinational cells only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reach {
    /// Bit `k` of the 256-bit set: flop `k`.
    pub flops: [u64; 4],
    /// Bit `n`: the input bit with id `2 + n` (at most 64 input bits).
    pub inputs: u64,
}

impl Reach {
    fn add(&mut self, o: &Reach) {
        for (a, b) in self.flops.iter_mut().zip(o.flops) {
            *a |= b;
        }
        self.inputs |= o.inputs;
    }

    /// Does the set hold flop `k`?
    pub fn has(&self, k: usize) -> bool {
        self.flops[k / 64] >> (k % 64) & 1 == 1
    }

    fn set(&mut self, k: usize) {
        self.flops[k / 64] |= 1 << (k % 64);
    }

    /// The flops of the set, ascending.
    pub fn list(&self) -> Vec<usize> {
        (0..MAX_FLOPS).filter(|&k| self.has(k)).collect()
    }
}

/// The reach of every cell of a netlist.
#[derive(Clone, Debug)]
pub struct Cones {
    cell: Vec<Reach>,
    q0: u64,
    c0: u64,
}

impl Cones {
    /// Compute the reach of every cell (one pass: a cell reads only older ids).
    pub fn of(net: &FlatNetlist) -> Result<Cones, String> {
        if net.flops.len() > MAX_FLOPS || net.input_bits() > 64 {
            return Err("the netlist is too wide for the cone sets".into());
        }
        let (q0, c0) = (net.first_flop_id(), net.first_cell_id());
        let mut cones = Cones {
            cell: Vec::with_capacity(net.cells.len()),
            q0,
            c0,
        };
        for c in &net.cells {
            let mut r = Reach::default();
            for &i in &c.ins {
                let ri = cones.of_id(i);
                r.add(&ri);
            }
            cones.cell.push(r);
        }
        Ok(cones)
    }

    /// The reach of the signal `id` (a constant reads nothing; a flop output reads itself).
    pub fn of_id(&self, id: u32) -> Reach {
        let id = u64::from(id);
        let mut r = Reach::default();
        if id < 2 {
        } else if id < self.q0 {
            r.inputs = 1 << (id - 2);
        } else if id < self.c0 {
            r.set((id - self.q0) as usize);
        } else if let Some(c) = self.cell.get((id - self.c0) as usize) {
            r = *c;
        }
        r
    }

    /// The reach of the `D` and `R` pins of flop `k`: what its next value reads.
    pub fn of_flop(&self, net: &FlatNetlist, k: usize) -> Reach {
        let f = &net.flops[k];
        let mut r = self.of_id(f.d);
        if let Some(rr) = f.r {
            r.add(&self.of_id(rr));
        }
        r
    }
}

/// The findings of the structural check, and the facts that make them readable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Structure {
    /// One line per fact the check established (counts), deterministic.
    pub facts: Vec<String>,
    /// Everything the check found wrong; empty means the chip passes.
    pub violations: Vec<String>,
}

impl Structure {
    /// Did the chip pass?
    pub fn passes(&self) -> bool {
        self.violations.is_empty()
    }
}

/// The names of the input bits the set `m` holds, for a message.
fn pins(net: &FlatNetlist, m: u64) -> Vec<String> {
    let mut out = Vec::new();
    let mut first = 2u64;
    for p in &net.inputs {
        for b in 0..u64::from(p.width) {
            if m >> (first + b - 2) & 1 == 1 {
                out.push(format!("{}[{b}]", p.name));
            }
        }
        first += u64::from(p.width);
    }
    out
}

/// The flop at symbol `name[bit]`.
fn flop_at(top: &FlatNetlist, name: &str, bit: u32) -> Result<usize, String> {
    crate::blocks::symbol_flop(top, name, bit)
}

/// The two inputs of the `AND2` that drives colour flop `k`: `(shown, active)`, where `shown` is the
/// one that reads the lanes. `Err` says why the flop is not `AND(shown, active)`.
pub fn display_split(
    top: &FlatNetlist,
    roles: &Roles,
    cones: &Cones,
    k: usize,
) -> Result<(u32, u32), String> {
    let c0 = top.first_cell_id();
    let cell = u64::from(top.flops[k].d)
        .checked_sub(c0)
        .and_then(|j| top.cells.get(j as usize))
        .filter(|c| c.kind == CellKind::And2)
        .ok_or("it is not driven by an AND2")?;
    let reads_lane = |id: u32| cones.of_id(id).list().iter().any(|&j| roles.is_lane(j));
    match (reads_lane(cell.ins[0]), reads_lane(cell.ins[1])) {
        (true, false) => Ok((cell.ins[0], cell.ins[1])),
        (false, true) => Ok((cell.ins[1], cell.ins[0])),
        _ => Err("exactly one input of its AND2 must read the lanes".into()),
    }
}

/// The traversal of P5s (see the module documentation): findings (a) to (d).
///
/// `Err` means the netlist has not the shape of the chip at all; a chip with a planted wire
/// returns `Ok` with `violations` naming it.
pub fn check_structure(top: &FlatNetlist) -> Result<Structure, String> {
    let roles = Roles::of(top)?;
    let cones = Cones::of(top)?;
    let mut facts = Vec::new();
    let mut bad = Vec::new();
    let n = top.flops.len();
    let describe = |k: usize| roles.describe(top, k);
    let rst_n = crate::blocks::input_bit_id(top, "rst_n", 0)? - 2;

    // (a) every lane reads only shared flops and its own.
    let mut lane_reads: Vec<Reach> = Vec::new();
    for lane in 0..LANES {
        let mut r = Reach::default();
        for k in roles.flops(Role::Lane(lane)) {
            r.add(&cones.of_flop(top, k));
        }
        for k in r.list() {
            match roles.of[k] {
                Role::Lane(j) if j == lane => {}
                Role::Shared => {}
                _ => bad.push(format!(
                    "(a) lane {lane} reads {}, which is neither shared nor its own",
                    describe(k)
                )),
            }
        }
        if r.inputs & !(1u64 << rst_n) != 0 {
            bad.push(format!(
                "(a) lane {lane} reads the pins {:?}, not only rst_n",
                pins(top, r.inputs)
            ));
        }
        let own = r
            .list()
            .iter()
            .filter(|&&k| roles.of[k] == Role::Lane(lane))
            .count();
        let shared = r
            .list()
            .iter()
            .filter(|&&k| roles.of[k] == Role::Shared)
            .count();
        facts.push(format!(
            "lane {lane} reads {own} own flops and {shared} shared flops and the pins {}",
            pins(top, r.inputs).join(", ")
        ));
        lane_reads.push(r);
    }

    // (b) the transitive closure of the shared side holds no lane flop and no colour flop.
    let mut roots: Vec<usize> = roles.flops(Role::Shared);
    roots.extend(roles.flops(Role::Sync));
    let mut seen = Reach::default();
    for &k in &roots {
        seen.set(k);
    }
    // The pins other than the colour pins are read too: uio_out, uio_oe, hsync_n and vsync_n.
    let mut out_reach = Reach::default();
    for p in &top.outputs {
        for (b, id) in p.bits.iter().enumerate() {
            let colour = p.name == "uo_out" && SPEC_UO_COLOUR_BIT[b].is_some();
            if !colour {
                out_reach.add(&cones.of_id(*id));
            }
        }
    }
    seen.add(&out_reach);
    loop {
        let before = seen;
        for k in seen.list() {
            seen.add(&cones.of_flop(top, k));
        }
        if seen == before {
            break;
        }
    }
    for k in seen.list() {
        if matches!(roles.of[k], Role::Lane(_) | Role::Colour(_)) {
            bad.push(format!("(b) the shared side depends on {}", describe(k)));
        }
    }
    let closure = seen.list().len();
    facts.push(format!(
        "the closure of the {} shared and sync flops and of every pin but the colour pins holds {closure} flops, none of a lane or a display",
        roots.len()
    ));

    // (c) each colour flop is AND(shown, active); shown reads the four d bits and h[2], h[3].
    let (h2, h3) = (flop_at(top, "u_vga_h_0", 2)?, flop_at(top, "u_vga_h_0", 3)?);
    for k in 0..n {
        let Role::Colour(bit) = roles.of[k] else {
            continue;
        };
        let (shown_id, active_id) = match display_split(top, &roles, &cones, k) {
            Ok(x) => x,
            Err(e) => {
                bad.push(format!("(c) {}: {e}", describe(k)));
                continue;
            }
        };
        let (shown, active) = (cones.of_id(shown_id), cones.of_id(active_id));
        let mut want = Reach::default();
        for lane in 0..LANES {
            want.set(flop_at(top, &format!("u_lane{lane}_d_0"), bit as u32)?);
        }
        want.set(h2);
        want.set(h3);
        if shown != want {
            let extra: Vec<String> = shown
                .list()
                .into_iter()
                .filter(|&j| !want.has(j))
                .map(describe)
                .collect();
            let missing: Vec<String> = want
                .list()
                .into_iter()
                .filter(|&j| !shown.has(j))
                .map(describe)
                .collect();
            bad.push(format!(
                "(c) the display of colour bit {bit} reads {extra:?} besides, and lacks {missing:?}; it must read exactly the four lanes' d[{bit}], h[2] and h[3]"
            ));
        }
        if shown.inputs != 0 {
            bad.push(format!(
                "(c) the display of colour bit {bit} reads the pins {:?}",
                pins(top, shown.inputs)
            ));
        }
        if active.list().iter().any(|&j| roles.is_lane(j)) {
            bad.push(format!(
                "(c) the active gate of colour bit {bit} reads a lane"
            ));
        }
    }
    facts.push(
        "each of the 6 colour flops is AND(shown, active); shown reads exactly the 4 lanes' d bit of its colour bit, h[2] and h[3]; active reads no lane"
            .to_string(),
    );

    // (d) who reads a lane flop: only its own lane and the display's d bits.
    let mut readers = 0usize;
    for k in 0..n {
        let r = cones.of_flop(top, k);
        for j in r.list() {
            if let Role::Lane(lj) = roles.of[j] {
                let ok = match roles.of[k] {
                    Role::Lane(lk) => lk == lj,
                    Role::Colour(_) => is_d_flop(top, j),
                    _ => false,
                };
                if !ok {
                    bad.push(format!("(d) {} reads {}", describe(k), describe(j)));
                }
                readers += 1;
            }
        }
    }
    facts.push(format!(
        "{readers} read edges from a flop to a lane flop, each from the same lane or from a display flop to a d flop"
    ));
    Ok(Structure {
        facts,
        violations: bad,
    })
}

// ------------------------------------------------------------------ P5 --

/// Where the state of one chip flop sits in the product's input bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateAt {
    /// One port, read by both copies.
    Same(usize),
    /// One port for copy A and one for copy B.
    Split {
        /// Copy A's bit.
        a: usize,
        /// Copy B's bit.
        b: usize,
    },
}

/// The two-copy product of the chip's next-state logic for one lane (see the module
/// documentation).
#[derive(Clone, Debug)]
pub struct NiMiter {
    /// The lane `i` that is held equal.
    pub lane: usize,
    /// The product netlist: no flop, one output port `diff`.
    pub net: FlatNetlist,
    /// `compared[j]` is the chip flop whose next values `diff[j]` compares.
    pub compared: Vec<usize>,
    /// For every chip flop, its state bits in the product's input vector.
    pub state_at: Vec<StateAt>,
    /// How many pin bits (ui_in, uio_in, rst_n, ena: the chip's non-clock inputs) the product
    /// starts with; the state bits follow.
    pub pin_bits: usize,
}

/// The product of two copies of `top` for lane `lane`.
pub fn miter(top: &FlatNetlist, roles: &Roles, lane: usize) -> Result<NiMiter, String> {
    let n = top.flops.len();
    let clk = top.clock_id().ok_or("the chip has no clock")?;
    // ---- the input ports: every pin but the clock (the clock is not a variable), then state
    let mut inputs: Vec<InputPort> = Vec::new();
    let mut in_map: HashMap<u32, u32> = HashMap::new();
    let mut next = 2u32;
    let mut first = 2u32;
    for p in &top.inputs {
        let is_clock = p.width == 1 && first == clk;
        if !is_clock {
            inputs.push(p.clone());
            for b in 0..p.width {
                in_map.insert(first + b, next);
                next += 1;
            }
        }
        first += p.width;
    }
    let pin_bits = (next - 2) as usize;
    let mut state_at = Vec::with_capacity(n);
    // `(copy A id, copy B id)` of the raw Q of every flop
    let mut q_ids: Vec<(u32, u32)> = Vec::with_capacity(n);
    for (k, role) in roles.of.iter().enumerate().take(n) {
        let split = match role {
            Role::Lane(j) => *j != lane,
            Role::Colour(_) => true,
            _ => false,
        };
        let mut port = |name: String| {
            inputs.push(InputPort { name, width: 1 });
            next += 1;
            next - 1
        };
        if split {
            let a = port(format!("a{k}"));
            let b = port(format!("b{k}"));
            state_at.push(StateAt::Split {
                a: (a - 2) as usize,
                b: (b - 2) as usize,
            });
            q_ids.push((a, b));
        } else {
            let q = port(format!("q{k}"));
            state_at.push(StateAt::Same((q - 2) as usize));
            q_ids.push((q, q));
        }
    }
    // ---- the two copies
    let base = next;
    let mut cells: Vec<Cell> = Vec::new();
    let mut copies = [Copy::new(top, &in_map), Copy::new(top, &in_map)];
    let mut nexts: Vec<(u32, u32)> = Vec::new();
    let compared: Vec<usize> = (0..n)
        .filter(|&k| match roles.of[k] {
            Role::Lane(j) => j == lane,
            Role::Colour(_) => false,
            _ => true,
        })
        .collect();
    for &k in &compared {
        let f = &top.flops[k];
        let r = f.r.ok_or("a flop without a reset pin")?;
        let mut pair = [0u32; 2];
        for (c, copy) in copies.iter_mut().enumerate() {
            let q = |kk: usize| if c == 0 { q_ids[kk].0 } else { q_ids[kk].1 };
            let d = copy.copy(f.d, base, &mut cells, &q)?;
            let rr = copy.copy(r, base, &mut cells, &q)?;
            let nr = copy.not_of(rr, base, &mut cells);
            pair[c] = push(&mut cells, base, CellKind::And2, &[d, nr]);
        }
        nexts.push((pair[0], pair[1]));
    }
    let diff: Vec<u32> = nexts
        .iter()
        .map(|&(a, b)| push(&mut cells, base, CellKind::Xor2, &[a, b]))
        .collect();
    if diff.is_empty() {
        return Err("nothing to compare".into());
    }
    let net = FlatNetlist {
        top: format!("tt_um_ingot_g1_ni_lane{lane}"),
        inputs,
        outputs: vec![OutputPort {
            name: "diff".into(),
            bits: diff,
        }],
        flops: Vec::new(),
        cells,
        symbols: Vec::new(),
    };
    net.validate()
        .map_err(|e| format!("the product is not valid HNLF: {e:?}"))?;
    Ok(NiMiter {
        lane,
        net,
        compared,
        state_at,
        pin_bits,
    })
}

/// Append a cell to the product and return its id.
fn push(cells: &mut Vec<Cell>, base: u32, kind: CellKind, ins: &[u32]) -> u32 {
    cells.push(Cell {
        kind,
        ins: ins.to_vec(),
    });
    base + cells.len() as u32 - 1
}

/// One copy of the chip's combinational logic inside the product: a memo from the chip's ids to
/// the product's ids, so a shared sub-expression is copied once per copy.
struct Copy<'a> {
    src: &'a FlatNetlist,
    in_map: &'a HashMap<u32, u32>,
    memo: HashMap<u32, u32>,
    inverted: HashMap<u32, u32>,
}

impl<'a> Copy<'a> {
    fn new(src: &'a FlatNetlist, in_map: &'a HashMap<u32, u32>) -> Copy<'a> {
        Copy {
            src,
            in_map,
            memo: HashMap::new(),
            inverted: HashMap::new(),
        }
    }

    /// `NOT id`, one cell per signal.
    fn not_of(&mut self, id: u32, base: u32, cells: &mut Vec<Cell>) -> u32 {
        if let Some(&n) = self.inverted.get(&id) {
            return n;
        }
        let n = push(cells, base, CellKind::Not, &[id]);
        self.inverted.insert(id, n);
        n
    }

    /// The product id of the chip's signal `root`. A flop's output as the logic reads it is
    /// `Q AND NOT R` (the reset wins), with `Q` the state port `q`.
    fn copy(
        &mut self,
        root: u32,
        base: u32,
        cells: &mut Vec<Cell>,
        q: &dyn Fn(usize) -> u32,
    ) -> Result<u32, String> {
        let (q0, c0) = (self.src.first_flop_id(), self.src.first_cell_id());
        let mut stack = vec![root];
        while let Some(&id) = stack.last() {
            if self.memo.contains_key(&id) {
                stack.pop();
                continue;
            }
            let idl = u64::from(id);
            if id < 2 {
                self.memo.insert(id, id);
            } else if idl < q0 {
                let m = *self
                    .in_map
                    .get(&id)
                    .ok_or("a cone reads the clock, which is not a variable")?;
                self.memo.insert(id, m);
            } else if idl < c0 {
                let k = (idl - q0) as usize;
                let r = self.src.flops[k].r.ok_or("a flop without a reset pin")?;
                match self.memo.get(&r).copied() {
                    None => stack.push(r),
                    Some(rr) => {
                        let nr = self.not_of(rr, base, cells);
                        let eff = push(cells, base, CellKind::And2, &[q(k), nr]);
                        self.memo.insert(id, eff);
                    }
                }
            } else {
                let cell = &self.src.cells[(idl - c0) as usize];
                let todo: Vec<u32> = cell
                    .ins
                    .iter()
                    .copied()
                    .filter(|i| !self.memo.contains_key(i))
                    .collect();
                if todo.is_empty() {
                    let ins: Vec<u32> = cell.ins.iter().map(|i| self.memo[i]).collect();
                    let new = push(cells, base, cell.kind, &ins);
                    self.memo.insert(id, new);
                } else {
                    stack.extend(todo);
                }
            }
        }
        Ok(self.memo[&root])
    }
}

/// `(pins, state of copy A, state of copy B)`, one bool per bit.
pub type SplitVector = (Vec<bool>, Vec<bool>, Vec<bool>);

impl NiMiter {
    /// Split a counterexample's input vector (one bit per product input, in port order) into the
    /// chip's pins and the raw state of copy A and of copy B.
    pub fn split(&self, i: &[bool]) -> Result<SplitVector, String> {
        if i.len() != self.net.input_bits() as usize {
            return Err(format!(
                "{} input bits, the product has {}",
                i.len(),
                self.net.input_bits()
            ));
        }
        let pins = i[..self.pin_bits].to_vec();
        let (mut a, mut b) = (Vec::new(), Vec::new());
        for at in &self.state_at {
            match *at {
                StateAt::Same(q) => {
                    a.push(i[q]);
                    b.push(i[q]);
                }
                StateAt::Split { a: pa, b: pb } => {
                    a.push(i[pa]);
                    b.push(i[pb]);
                }
            }
        }
        Ok((pins, a, b))
    }
}

/// The specification of the miter: `diff` is zero in every bit.
#[derive(Clone, Copy, Debug)]
pub struct NiSpec {
    /// The width of `diff`.
    pub width: usize,
}

impl Spec for NiSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, _io: &SpecIo<D::V>) -> SpecOut<D::V> {
        SpecOut {
            outputs: vec![d.constant(self.width, 0)],
            next: None,
        }
    }
}

/// The claim id of lane `i`'s miter.
pub fn ni_id(lane: usize) -> String {
    format!("gate/ingotg1/top/lane{lane}-noninterference")
}

/// Is flop `k` a bit of a lane's display register `d` (`u_lane{n}_d_0`)?
fn is_d_flop(top: &FlatNetlist, k: usize) -> bool {
    top.symbols.iter().any(|s| {
        flop_index_of(top, s.id) == Some(k)
            && s.name.starts_with("u_lane")
            && s.name.ends_with("_d_0")
    })
}
