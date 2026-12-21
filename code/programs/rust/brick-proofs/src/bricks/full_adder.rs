//! # Brick `full-adder`, instance form
//!
//! One column of a hand addition: `a + b + cin` as a one-bit `sum` and a one-bit `cout`, five gates
//! (`xor`, `xor`, `and`, `and`, `or`).  The claim is about the module `full_adder` of
//! `hnl-bricks-comb`, taken as the top of its own netlist, which is what a chip gets from the
//! *instance form* `full_adder_inst` (the inline `full_adder` leaves no module to cite: ING05 2.1).
//!
//! ## One block, two registered sets
//!
//! A full adder has no width, so the kit's "real instance and enumerable twin" has nothing to
//! scale.  The block is as small as a twin already (three input bits, eight cases), so both
//! registered sets are enumerated in full and swept; they differ in **which module is claimed**:
//!
//! * `variant=real` is the shared module `full_adder` that adders instantiate;
//! * `variant=twin` is a separately named module `full_adder_twin` holding the same inline gates
//!   (`hnl_bricks_comb::full_adder`).  It exists so that the rows of the generator's gates are
//!   also filed under a second module name; it is a copy, **not a different size**, and the
//!   README and the contract say so.
//!
//! Each set has two rows: `<claim>/miter` (SAT, DRAT certificate checked, rung `checked`) and
//! `<claim>/exhaustive` (all eight inputs against the counting form, `domain: full`).
//!
//! ## The model is independent
//!
//! The model comes from `brick-models` (`models/full_adder.rs`).

use crate::kit::{claim_id, refusal, tag, BrickProof, Engine, Role, SetInfo};
use brick_kit::Params;
use brick_models::models::full_adder::{native, Fault, FullAdderModel, FILES};
use hnl_bricks_comb::{full_adder, full_adder_module};
use hnl_builder::NetlistBuilder;
use hnl_flat::{from_netlist, FlatNetlist};
use hw_proof::{BrickKind, Claim, Failure, Job};

/// The brick.
pub struct Brick;

/// The brick's name in the kit.
pub const NAME: &str = "full-adder";

/// The two registered variants: `(token, module, role)`.
const SETS: [(&str, &str, Role); 2] = [
    ("real", "full_adder", Role::Real),
    ("twin", "full_adder_twin", Role::Twin),
];

/// The canonical params of a variant token.
fn params_of(variant: &str) -> String {
    Params::new()
        .token("variant", variant)
        .canonical()
        .unwrap_or_default()
}

/// The variant a canonical `variant=<token>` string names, or why it is refused.  The string must
/// be exactly what [`params_of`] writes.
fn variant_of(params: &str) -> Result<&'static str, String> {
    SETS.iter()
        .map(|s| s.0)
        .find(|v| params_of(v) == params)
        .ok_or_else(|| "the params are `variant=real` or `variant=twin`".to_string())
}

/// The module of `variant` as the top of a flat netlist.
fn module_as_top(variant: &str) -> Result<FlatNetlist, String> {
    let mut b = NetlistBuilder::new("brick_unused_root");
    let name = if variant == "real" {
        full_adder_module(&mut b)
    } else {
        // The same five inline gates under a second module name.
        b.define_module("full_adder_twin", |m| {
            let a = m.input_bit("a");
            let x = m.input_bit("b");
            let c = m.input_bit("cin");
            let (s, co) = full_adder(m, a, x, c);
            m.output_sig("sum", s);
            m.output_sig("cout", co);
        });
        "full_adder_twin".to_string()
    };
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
    fn constrained_equivalents(&self, _params: &str) -> Option<(usize, String)> {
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
            .map(|&(v, module, role)| SetInfo {
                params: params_of(v),
                module: module.to_string(),
                role,
                obligations: vec!["miter".to_string(), "exhaustive".to_string()],
            })
            .collect()
    }

    fn build(&self, params: &str) -> Result<FlatNetlist, String> {
        module_as_top(variant_of(params)?)
    }

    fn hostile(&self) -> Vec<String> {
        [
            "",
            "variant=",
            "variant=other",
            "variant=Real",
            "variant=real;x=1",
            "width=1",
            "x=real",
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
