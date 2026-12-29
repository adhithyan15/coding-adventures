//! # The worked brick: `ripple-adder`, instance form, real `width=4` and `width=8`, twin `width=2`
//!
//! A ripple-carry adder adds two `w`-bit numbers and a carry-in by chaining `w` full adders, the
//! carry rippling from bit 0 upward, like a column sum done by hand:
//!
//! ```text
//!   bit:        3     2     1     0
//!   a:          1     0     1     1        = 11
//!   b:          0     1     1     1        = 7
//!   cin:                          1        = 1      (carry in at the right)
//!               -----------------------
//!   sum:        0     0     1     1   cout 1        = 19 = 16 + 3
//! ```
//!
//! ## What is claimed
//!
//! The claim is about the **module** `ripple_adder_w<w>` of `hnl-bricks-comb`, taken as the top of
//! its own netlist (`module_as_top`), which is what a chip gets when it uses the *instance form*
//! `ripple_adder_inst`.  (A chip that calls the inline `ripple_adder` has no such module and can
//! cite nothing: ING05 2.1.)  For each of the three parameter sets there are two rows:
//!
//! * `<claim>/miter`: the SAT miter against the model is UNSAT, with a DRAT certificate that the
//!   independent checker accepted (rung `checked`);
//! * `<claim>/exhaustive`: every one of the `2^(2w+1)` inputs, compared against the native
//!   integer form (`domain: full`, rung `exhaustive`).  `width=4` has 512 inputs, `width=8` has
//!   131 072 and `width=2` has 32, so all three are enumerable here; the twin exists because a
//!   wider real instance (`width=16` has 8 589 934 592 inputs) soon is not.
//!
//! ## The model is independent
//!
//! The model files come from `brick-models` (`models/ripple_adder.rs`); nothing in this file
//! builds a netlist *and* states a specification.  This file builds the netlist (`build`) and
//! wires claims; the model says what the netlist must do.
//!
//! Registered parameters: `width` from 1 to 32 (`brick_models::models::ripple_adder`).

use crate::kit::{claim_id, refusal, tag, BrickProof, Engine, Role, SetInfo};
use brick_kit::Params;
use brick_models::models::ripple_adder::{native, AdderModel, Fault, FILES, MAX_WIDTH, MIN_WIDTH};
use hnl_bricks_comb::ripple_adder_module;
use hnl_builder::NetlistBuilder;
use hnl_flat::{from_netlist, FlatNetlist};
use hw_proof::{BrickKind, Claim, Failure, Job};

/// The brick.
pub struct Brick;

/// The brick's name in the kit.
pub const NAME: &str = "ripple-adder";

/// The real instance and its twin: `(width, role)`.
const SETS: [(usize, Role); 3] = [(4, Role::Real), (2, Role::Twin), (8, Role::Real)];

/// The canonical params of width `w`.
fn params_of(w: usize) -> String {
    Params::new()
        .int("width", w as u64)
        .canonical()
        .unwrap_or_default()
}

/// The width a canonical `width=<n>` string names, or why it is refused.  The string must be
/// exactly what [`params_of`] writes: `width=04` and a second key are refused, not tolerated.
fn width_of(params: &str) -> Result<usize, String> {
    let digits = params
        .strip_prefix("width=")
        .ok_or_else(|| "the params are `width=<n>`".to_string())?;
    let n: usize = digits
        .parse()
        .map_err(|_| "the width is a plain decimal number".to_string())?;
    if !(MIN_WIDTH..=MAX_WIDTH).contains(&n) {
        return Err(format!("the width is {MIN_WIDTH} to {MAX_WIDTH}"));
    }
    if params_of(n) != params {
        return Err("the params are not canonical".to_string());
    }
    Ok(n)
}

/// The module `ripple_adder_w<w>` as the top of a flat netlist.
fn module_as_top(w: usize) -> Result<FlatNetlist, String> {
    let mut b = NetlistBuilder::new("brick_unused_root");
    let name = ripple_adder_module(&mut b, w);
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
            .map(|&(w, role)| SetInfo {
                params: params_of(w),
                module: format!("ripple_adder_w{w}"),
                role,
                obligations: vec!["miter".to_string(), "exhaustive".to_string()],
            })
            .collect()
    }

    fn build(&self, params: &str) -> Result<FlatNetlist, String> {
        module_as_top(width_of(params)?)
    }

    fn hostile(&self) -> Vec<String> {
        [
            "",
            "width=0",
            "width=33",
            "width=04",
            "width=-1",
            "width=4;x=1",
            "x=4",
            "width=18446744073709551616",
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
        vec![
            "carry-in-inverted".to_string(),
            "carry-out-dropped".to_string(),
        ]
    }

    fn prove(&self, sabotage: Option<usize>, engine: &mut Engine<'_>) -> Result<String, Failure> {
        let fault = match sabotage {
            None => Fault::None,
            Some(0) => Fault::CarryInInverted,
            Some(1) => Fault::CarryOutDropped,
            Some(_) => return Err(refusal("no such model sabotage")),
        };
        let sets = self.sets();
        let widths: Vec<usize> = sets
            .iter()
            .map(|s| width_of(&s.params).map_err(refusal))
            .collect::<Result<_, _>>()?;
        let nets: Vec<FlatNetlist> = sets
            .iter()
            .map(|s| self.build(&s.params).map_err(refusal))
            .collect::<Result<_, _>>()?;
        let models: Vec<AdderModel> = widths
            .iter()
            .map(|&w| AdderModel::wrong(w, fault))
            .collect();
        let files: Vec<(&str, &[u8])> = FILES.iter().map(|(n, t)| (*n, t.as_bytes())).collect();
        let mut jobs = Vec::new();
        for (((s, net), model), &w) in sets.iter().zip(&nets).zip(&models).zip(&widths) {
            let id = claim_id(self, &s.params).map_err(|e| refusal(e.to_string()))?;
            let claim = Claim::comb(&id, "", model)
                .with_native(native(w))
                .with_brick(tag(self, &s.params).map_err(|e| refusal(e.to_string()))?)
                .with_model_files(&files)
                .map_err(|e| refusal(e.to_string()))?;
            jobs.push(Job { claim, net });
        }
        engine(&jobs)
    }
}
