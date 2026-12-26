//! # The specification side: the Rust `BvDomain` lane model
//!
//! GPU00 section 7.4 names `ingotg1-isa` as the Rust form of the machine. The claim uses its
//! **array** step, not a re-typed lane wrapper:
//!
//! ```text
//!   s (one lane + done)  --copy into all four lanes-->  array_step  --mux by lane_id--> s'
//! ```
//!
//! `array_step` itself decides what `X` and `LANE` lane `k` sees (`4*g + k` and `k`), so the
//! miter checks the Warrant document's `concat(g, lane_id)` against the Rust wiring and not
//! against a second copy of it written here. The other three lanes of the copy are thrown
//! away: they cannot influence lane `lane_id`, because `array_step` steps each lane from its
//! own state and the shared inputs.
//!
//! The initial states are the reset image: every flop zero (GPU00 section 7.7).

use hw_proof::{BvDomain, FieldDef, Machine, SpecIo};
use ingotg1_isa::state::{ArrayInputs, ArrayState, LaneState};
use ingotg1_isa::step::array_step;

use crate::layout::{INPUTS, STATE};

/// The Rust model as the specification machine of the refine driver.
#[derive(Clone, Copy, Debug, Default)]
pub struct RustLane;

/// One clock of the Rust model: the values are in [`STATE`] and [`INPUTS`] order.
pub fn rust_step<D: BvDomain>(d: &mut D, s: &[D::V], e: &[D::V]) -> Result<Vec<D::V>, String> {
    let ([r0, r1, r2, r3, moff, c, disp, done], [byte, g, y, f, t, lane_id]) = (s, e) else {
        return Err(format!(
            "{} state and {} input values",
            STATE.len(),
            INPUTS.len()
        ));
    };
    let lane = LaneState {
        r: [r0.clone(), r1.clone(), r2.clone(), r3.clone()],
        moff: moff.clone(),
        c: c.clone(),
        d: disp.clone(),
    };
    let array = ArrayState {
        lanes: std::array::from_fn(|_| lane.clone()),
        done: done.clone(),
    };
    let inputs = ArrayInputs {
        byte: byte.clone(),
        t: t.clone(),
        g: g.clone(),
        y: y.clone(),
        f: f.clone(),
    };
    let next = array_step(d, &array, &inputs).map_err(|e| e.to_string())?;
    // Lane `lane_id` of the result: two levels of muxes on its two bits.
    let lo = d.bit(lane_id, 0);
    let hi = d.bit(lane_id, 1);
    let [n0, n1, n2, n3] = next.lanes;
    let pick = |d: &mut D, v: [&D::V; 4]| {
        let a = d.mux(&lo, v[1], v[0]);
        let b = d.mux(&lo, v[3], v[2]);
        d.mux(&hi, &b, &a)
    };
    let mut out = Vec::with_capacity(STATE.len());
    for i in 0..4 {
        out.push(pick(d, [&n0.r[i], &n1.r[i], &n2.r[i], &n3.r[i]]));
    }
    out.push(pick(d, [&n0.moff, &n1.moff, &n2.moff, &n3.moff]));
    out.push(pick(d, [&n0.c, &n1.c, &n2.c, &n3.c]));
    out.push(pick(d, [&n0.d, &n1.d, &n2.d, &n3.d]));
    out.push(next.done);
    match d.fault() {
        Some(f) => Err(f.to_string()),
        None => Ok(out),
    }
}

impl Machine for RustLane {
    fn fields(&self) -> Vec<FieldDef> {
        STATE.iter().map(|&(n, w)| FieldDef::new(n, w)).collect()
    }

    fn step<D: BvDomain>(&self, d: &mut D, a: &[D::V], e: &[D::V]) -> Result<Vec<D::V>, String> {
        rust_step(d, a, e)
    }

    fn init<D: BvDomain>(&self, d: &mut D, a: &[D::V]) -> Result<D::V, String> {
        let mut all = d.constant(1, 1);
        for (v, &(_, w)) in a.iter().zip(&STATE) {
            let zero = d.constant(w, 0);
            let eq = d.eq(v, &zero);
            all = d.and(&all, &eq);
        }
        Ok(all)
    }

    fn ext<D: BvDomain>(
        &self,
        _: &mut D,
        _: usize,
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        Ok(ins.first().ok_or("no clock")?.inputs.clone())
    }

    fn done<D: BvDomain>(
        &self,
        d: &mut D,
        _: usize,
        _: &[D::V],
        _: &[SpecIo<D::V>],
    ) -> Result<D::V, String> {
        Ok(d.constant(1, 1)) // one instruction retires per clock (GPU00 section 2.1)
    }

    fn obs<D: BvDomain>(
        &self,
        _: &mut D,
        _: usize,
        _: &[D::V],
        _: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        Ok(Vec::new()) // the machine has no output: its whole state is compared
    }
}
