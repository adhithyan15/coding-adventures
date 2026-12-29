//! # Brick `full-adder`, instance form
//!
//! One column of a hand addition: `a + b + cin` as a one-bit `sum` and a one-bit `cout`, five gates
//! (`xor`, `xor`, `and`, `and`, `or`).  The claim is about the module `full_adder` of
//! `hnl-bricks-comb`, taken as the top of its own netlist, which is what a chip gets from the
//! *instance form* `full_adder_inst` (the inline `full_adder` leaves no module to cite: ING05 2.1).
//!
//! ## One block, one registered set, no twin
//!
//! A full adder has no width, so the kit's "real instance and enumerable twin" (the same generator
//! at a small size) has nothing to scale.  A renamed copy of the same five gates would be a second
//! claim about one circuit, so the brick instead **declares that it has no size parameter**
//! ([`BrickProof::no_size_parameter`]) and registers exactly one set, `form=instance`, role real.
//! Conform row 6 then asks that this set itself be enumerated over the full domain (three input
//! bits, eight cases) rather than asking for a twin.
//!
//! The set has two rows: `<claim>/miter` (SAT, DRAT certificate checked, rung `checked`) and
//! `<claim>/exhaustive` (all eight inputs against the counting form, `domain: full`).
//!
//! ## The model is independent
//!
//! The model comes from `brick-models` (`models/full_adder.rs`).

use crate::kit::{claim_id, refusal, tag, BrickProof, Engine, Role, SetInfo};
use brick_kit::Params;
use brick_models::models::full_adder::{native, Fault, FullAdderModel, FILES};
use hnl_bricks_comb::full_adder_module;
use hnl_builder::NetlistBuilder;
use hnl_flat::{from_netlist, FlatNetlist};
use hw_proof::{BrickKind, Claim, Failure, Job};

/// The brick.
pub struct Brick;

/// The brick's name in the kit.
pub const NAME: &str = "full-adder";

/// The one registered set: `(params token, module)`.
const FORM: &str = "instance";

/// The canonical params of the one set.
fn params_of() -> String {
    Params::new()
        .token("form", FORM)
        .canonical()
        .unwrap_or_default()
}

/// Whether `params` is exactly the one registered string.
fn check_params(params: &str) -> Result<(), String> {
    if params == params_of() {
        Ok(())
    } else {
        Err("the params are `form=instance`".to_string())
    }
}

/// The module `full_adder` as the top of a flat netlist.
fn module_as_top() -> Result<FlatNetlist, String> {
    let mut b = NetlistBuilder::new("brick_unused_root");
    let name = full_adder_module(&mut b);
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
    /// A full adder has nothing to scale: one real set, enumerated in full, and no twin (row 6).
    fn no_size_parameter(&self) -> bool {
        true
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
        vec![SetInfo {
            params: params_of(),
            module: "full_adder".to_string(),
            role: Role::Real,
            obligations: vec!["miter".to_string(), "exhaustive".to_string()],
        }]
    }

    fn build(&self, params: &str) -> Result<FlatNetlist, String> {
        check_params(params)?;
        module_as_top()
    }

    fn hostile(&self) -> Vec<String> {
        [
            "",
            "form=",
            "form=other",
            "form=Instance",
            "form=instance;x=1",
            "variant=real",
            "variant=twin",
            "width=1",
            "x=instance",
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
        let nets: Vec<FlatNetlist> = sets
            .iter()
            .map(|s| self.build(&s.params).map_err(refusal))
            .collect::<Result<_, _>>()?;
        let model = FullAdderModel::wrong(fault);
        let files: Vec<(&str, &[u8])> = FILES.iter().map(|(n, t)| (*n, t.as_bytes())).collect();
        let mut jobs = Vec::new();
        for (s, net) in sets.iter().zip(&nets) {
            let id = claim_id(self, &s.params).map_err(|e| refusal(e.to_string()))?;
            let claim = Claim::comb(&id, "", &model)
                .with_native(native())
                .with_brick(tag(self, &s.params).map_err(|e| refusal(e.to_string()))?)
                .with_model_files(&files)
                .map_err(|e| refusal(e.to_string()))?;
            jobs.push(Job { claim, net });
        }
        engine(&jobs)
    }
}
