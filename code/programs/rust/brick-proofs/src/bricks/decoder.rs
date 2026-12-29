//! # Brick `decoder`, instance form
//!
//! A binary decoder with enable: the module `decoder_s<bits>` of `hnl-bricks-comb`, taken as the
//! top of its own netlist.  Output `i` of the `2^bits` outputs is raised exactly when `en` is 1
//! and the select number is `i`.
//!
//! ## Rows
//!
//! Params `bits=<n>`, 1 to 6.  The real instance `bits=4` (16 outputs, 5 input bits) and the twin
//! `bits=2` both fit the enumeration bound, so each has `miter` (SAT, DRAT checked, rung
//! `checked`) and `exhaustive` (every input, `domain: full`).
//!
//! ## The model is independent
//!
//! The model comes from `brick-models` (`models/decoder.rs`).

use crate::kit::{claim_id, refusal, tag, BrickProof, Engine, Role, SetInfo};
use brick_kit::Params;
use brick_models::models::decoder::{native, DecoderModel, Fault, FILES, MAX_BITS, MIN_BITS};
use hnl_bricks_comb::decoder_module;
use hnl_builder::NetlistBuilder;
use hnl_flat::{from_netlist, FlatNetlist};
use hw_proof::{BrickKind, Claim, Failure, Job};

/// The brick.
pub struct Brick;

/// The brick's name in the kit.
pub const NAME: &str = "decoder";

/// The real instance and its twin: `(width, role)`.
const SETS: [(usize, Role); 2] = [(4, Role::Real), (2, Role::Twin)];

/// The canonical params of width `w`.
fn params_of(w: usize) -> String {
    Params::new()
        .int("bits", w as u64)
        .canonical()
        .unwrap_or_default()
}

/// The width a canonical `bits=<n>` string names, or why it is refused.  The string must be
/// exactly what [`params_of`] writes: `bits=04` and a second key are refused, not tolerated.
fn width_of(params: &str) -> Result<usize, String> {
    let digits = params
        .strip_prefix("bits=")
        .ok_or_else(|| "the params are `bits=<n>`".to_string())?;
    let n: usize = digits
        .parse()
        .map_err(|_| "the bits are a plain decimal number".to_string())?;
    if !(MIN_BITS..=MAX_BITS).contains(&n) {
        return Err(format!("the bits are {MIN_BITS} to {MAX_BITS}"));
    }
    if params_of(n) != params {
        return Err("the params are not canonical".to_string());
    }
    Ok(n)
}

/// The module `decoder_s<bits>` as the top of a flat netlist.
fn module_as_top(w: usize) -> Result<FlatNetlist, String> {
    let mut b = NetlistBuilder::new("brick_unused_root");
    let name = decoder_module(&mut b, w);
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
                module: format!("decoder_s{w}"),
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
            "bits=0",
            "bits=7",
            "bits=04",
            "bits=-1",
            "bits=4;x=1",
            "x=4",
            "bits=18446744073709551616",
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
        vec!["enable-ignored".to_string(), "outputs-reversed".to_string()]
    }

    fn prove(&self, sabotage: Option<usize>, engine: &mut Engine<'_>) -> Result<String, Failure> {
        let fault = match sabotage {
            None => Fault::None,
            Some(0) => Fault::EnableIgnored,
            Some(1) => Fault::OutputsReversed,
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
        let models: Vec<DecoderModel> = widths
            .iter()
            .map(|&w| DecoderModel::wrong(w, fault))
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
