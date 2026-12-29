//! # Brick `mux-tree`, instance form
//!
//! An `n`-way, `w`-bit multiplexer built as a binary tree of two-way muxes: the module
//! `mux_tree_n<n>_w<w>` of `hnl-bricks-comb`, taken as the top of its own netlist.  The claim is
//! that `y` is the data input the select number names, for **every** select number.
//!
//! ## Parameters and the power-of-two rule
//!
//! Params `n=<inputs>;w=<width>` with `n` a power of two from 2 to 16 and `w` from 1 to 16.  For
//! `n` that is not a power of two the builder's documentation says a select past the end "clamps
//! to the last input"; that is **not** what the tree does for every `n` (for `n = 6` select 6
//! picks input 4), so no claim is made about it and the builder refuses nothing here: this brick
//! simply does not register such an `n`.
//!
//! ## Rows
//!
//! * the real instance `n=8;w=4` has 35 input bits, beyond the 24-bit enumeration bound, so it
//!   has the `miter` row only (SAT, DRAT checked, rung `checked`);
//! * the twin `n=4;w=2` (10 input bits) has `miter` and `exhaustive`.
//!
//! ## The model is independent
//!
//! The model comes from `brick-models` (`models/mux_tree.rs`).

use crate::kit::{claim_id, refusal, tag, BrickProof, Engine, Role, SetInfo};
use brick_kit::Params;
use brick_models::models::mux_tree::{
    native, Fault, MuxModel, FILES, MAX_INPUTS, MAX_WIDTH, MIN_INPUTS, MIN_WIDTH,
};
use hnl_bricks_comb::mux_tree_module;
use hnl_builder::NetlistBuilder;
use hnl_flat::{from_netlist, FlatNetlist};
use hw_proof::{BrickKind, Claim, Failure, Job};

/// The brick.
pub struct Brick;

/// The brick's name in the kit.
pub const NAME: &str = "mux-tree";

/// The registered sets: `(n, w, role)`.
const SETS: [(usize, usize, Role); 2] = [(8, 4, Role::Real), (4, 2, Role::Twin)];

/// The canonical params of `n` inputs of `w` bits.
fn params_of(n: usize, w: usize) -> String {
    Params::new()
        .int("n", n as u64)
        .int("w", w as u64)
        .canonical()
        .unwrap_or_default()
}

/// The `(n, w)` a canonical `n=<n>;w=<w>` string names, or why it is refused.  The string must be
/// exactly what [`params_of`] writes, `n` a power of two in range.
fn shape_of(params: &str) -> Result<(usize, usize), String> {
    let rest = params
        .strip_prefix("n=")
        .ok_or_else(|| "the params are `n=<inputs>;w=<width>`".to_string())?;
    let (n, w) = rest
        .split_once(";w=")
        .ok_or_else(|| "the params are `n=<inputs>;w=<width>`".to_string())?;
    let n: usize = n
        .parse()
        .map_err(|_| "n is a plain decimal number".to_string())?;
    let w: usize = w
        .parse()
        .map_err(|_| "w is a plain decimal number".to_string())?;
    if !(MIN_INPUTS..=MAX_INPUTS).contains(&n) || !n.is_power_of_two() {
        return Err(format!(
            "n is a power of two from {MIN_INPUTS} to {MAX_INPUTS}"
        ));
    }
    if !(MIN_WIDTH..=MAX_WIDTH).contains(&w) {
        return Err(format!("w is {MIN_WIDTH} to {MAX_WIDTH}"));
    }
    if params_of(n, w) != params {
        return Err("the params are not canonical".to_string());
    }
    Ok((n, w))
}

/// The module `mux_tree_n<n>_w<w>` as the top of a flat netlist.
fn module_as_top(n: usize, w: usize) -> Result<FlatNetlist, String> {
    let mut b = NetlistBuilder::new("brick_unused_root");
    let name = mux_tree_module(&mut b, n, w);
    let mut nl = b
        .finish()
        .map_err(|e| format!("the builder refused: {e:?}"))?;
    nl.top = name;
    from_netlist(&nl).map_err(|e| format!("the conversion refused: {e:?}"))
}

impl BrickProof for Brick {
    /// A combinational brick: no sequence of clocks, so no row 6b pattern (ING05 2.10).
    fn time_dependent(&self) -> bool {
        false
    }
    /// The brick has a size parameter (a width, a depth, a table shape): row 6 asks for a twin.
    fn no_size_parameter(&self) -> bool {
        false
    }
    fn constrained_equivalents(&self, _params: &str) -> Option<(usize, String)> {
        None
    }

    /// The miter is expected to be real evidence: no collapse is declared.
    fn collapsed_miter_reason(&self, _params: &str) -> Option<&'static str> {
        None
    }
    fn name(&self) -> &str {
        NAME
    }

    fn version(&self) -> u32 {
        1
    }

    fn kind(&self) -> BrickKind {
        BrickKind::Comb
    }

    fn sets(&self) -> Vec<SetInfo> {
        SETS.iter()
            .map(|&(n, w, role)| {
                let mut obligations = vec!["miter".to_string()];
                // 8 inputs of 4 bits and a 3-bit select are 35 input bits: past the bound
                if n * w + n.trailing_zeros() as usize <= 24 {
                    obligations.push("exhaustive".to_string());
                }
                SetInfo {
                    params: params_of(n, w),
                    module: format!("mux_tree_n{n}_w{w}"),
                    role,
                    obligations,
                }
            })
            .collect()
    }

    fn build(&self, params: &str) -> Result<FlatNetlist, String> {
        let (n, w) = shape_of(params)?;
        module_as_top(n, w)
    }

    fn hostile(&self) -> Vec<String> {
        [
            "",
            "n=1;w=4",
            "n=3;w=4",
            "n=6;w=1",
            "n=32;w=1",
            "n=4;w=0",
            "n=4;w=17",
            "n=04;w=2",
            "n=4",
            "w=2;n=4",
            "n=4;w=2;x=1",
            "n=18446744073709551616;w=1",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }

    fn model_files(&self) -> Vec<(String, String)> {
        FILES
            .iter()
            .map(|(n, t)| (n.to_string(), t.to_string()))
            .collect()
    }

    fn sabotages(&self) -> Vec<String> {
        vec!["select-reversed".to_string(), "first-always".to_string()]
    }

    fn prove(&self, sabotage: Option<usize>, engine: &mut Engine<'_>) -> Result<String, Failure> {
        let fault = match sabotage {
            None => Fault::None,
            Some(0) => Fault::SelectReversed,
            Some(1) => Fault::FirstAlways,
            Some(_) => return Err(refusal("no such model sabotage")),
        };
        let sets = self.sets();
        let shapes: Vec<(usize, usize)> = sets
            .iter()
            .map(|s| shape_of(&s.params).map_err(refusal))
            .collect::<Result<_, _>>()?;
        let nets: Vec<FlatNetlist> = sets
            .iter()
            .map(|s| self.build(&s.params).map_err(refusal))
            .collect::<Result<_, _>>()?;
        let models: Vec<MuxModel> = shapes
            .iter()
            .map(|&(n, w)| MuxModel::wrong(n, w, fault))
            .collect();
        let files: Vec<(&str, &[u8])> = FILES.iter().map(|(n, t)| (*n, t.as_bytes())).collect();
        let mut jobs = Vec::new();
        for (((s, net), model), &(n, w)) in sets.iter().zip(&nets).zip(&models).zip(&shapes) {
            let id = claim_id(self, &s.params).map_err(|e| refusal(e.to_string()))?;
            let mut claim = Claim::comb(&id, "", model)
                .with_brick(tag(self, &s.params).map_err(|e| refusal(e.to_string()))?)
                .with_model_files(&files)
                .map_err(|e| refusal(e.to_string()))?;
            // the native form is only used where the enumeration will run (inputs fit the bound)
            if s.obligations.iter().any(|o| o == "exhaustive") {
                claim = claim.with_native(native(n, w));
            }
            jobs.push(Job { claim, net });
        }
        engine(&jobs)
    }
}
