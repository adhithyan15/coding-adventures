//! # The brick `read-reg`: the register of a synchronous read (ING05 4.1, slice B2)
//!
//! ```text
//!   real  width=8    (a data word, or the address of a 256-word ROM)
//!   twin  width=3    (the enumerable twin)
//! ```
//!
//! Rows per parameter set: `reset` (any state, one `rst` clock reaches 0), `miter` (the netlist
//! equals the model from every state, SAT and DRAT, `checked`) and `exhaustive` (all states and
//! inputs, against the plain-integer model too).  Both sets are small enough for the last one.
//!
//! ING05 names the sabotages "captures one clock late" and "enable ignored".  The first needs one
//! more flip-flop than the netlist has, so it cannot be a wrong *model* over the same state: it is
//! a netlist mutant in `tests/test_rom.rs`, caught by co-simulation.  The model sabotages here are
//! the enable ignored, the reset forgotten, and a read-through path.

use crate::kit::{claim_id, limits, refusal, tag, BrickProof, Engine, Role, SetInfo};
use brick_models::models::read_reg::{native, Fault, Params, ReadRegModel, ReadRegRst, FILES};
use hnl_bricks_mem::read_reg_module;
use hnl_builder::NetlistBuilder;
use hnl_flat::{from_netlist, FlatNetlist};
use hw_proof::{BrickKind, Claim, Failure, Job};

/// The brick.
pub struct Brick;

/// The brick's name in the kit.
pub const NAME: &str = "read-reg";

/// The real instance and its twin: `(width, role)`.
const SETS: [(u64, Role); 2] = [(8, Role::Real), (3, Role::Twin)];

/// The model sabotages.
const FAULTS: [(&str, Fault); 3] = [
    ("enable-ignored", Fault::EnableIgnored),
    ("reset-missing", Fault::ResetMissing),
    ("read-through", Fault::ReadThrough),
];

/// The canonical params of width `w`.
fn params_of(w: u64) -> String {
    brick_kit::Params::new()
        .int("width", w)
        .canonical()
        .unwrap_or_default()
}

/// The parameters a canonical `width=<n>` string names, or why it is refused.
fn parse(params: &str) -> Result<Params, String> {
    let digits = params
        .strip_prefix("width=")
        .ok_or_else(|| "the params are `width=<n>`".to_string())?;
    let width: u64 = digits
        .parse()
        .map_err(|_| "the width is a plain decimal number".to_string())?;
    let p = Params { width };
    p.check()?;
    if params_of(width) != params {
        return Err("the params are not canonical".to_string());
    }
    Ok(p)
}

/// The module of the builder for `p` as the top of a flat netlist, and its name.
fn module_as_top(p: &Params) -> Result<(FlatNetlist, String), String> {
    let mut b = NetlistBuilder::new("brick_unused_root");
    let name = read_reg_module(&mut b, p.width as usize);
    let mut nl = b
        .finish()
        .map_err(|e| format!("the builder refused: {e:?}"))?;
    nl.top = name.clone();
    let flat = from_netlist(&nl).map_err(|e| format!("the conversion refused: {e:?}"))?;
    Ok((flat, name))
}

/// State bits plus input bits, with the clock left out: what enumeration must cover.
fn enumerable(p: &Params, net: &FlatNetlist) -> bool {
    let free = p.state_bits() as u64 + net.input_bits().saturating_sub(1);
    free <= u64::from(limits().enum_bits)
}

impl BrickProof for Brick {
    fn name(&self) -> &str {
        NAME
    }

    fn version(&self) -> u32 {
        1
    }

    fn kind(&self) -> BrickKind {
        BrickKind::Seq
    }

    fn sets(&self) -> Vec<SetInfo> {
        SETS.iter()
            .map(|&(w, role)| {
                let p = Params { width: w };
                let (module, fits) = match module_as_top(&p) {
                    Ok((net, name)) => (name, enumerable(&p, &net)),
                    Err(_) => (String::new(), false),
                };
                let mut obligations = vec!["reset".to_string(), "miter".to_string()];
                if fits {
                    obligations.push("exhaustive".to_string());
                }
                SetInfo {
                    params: params_of(w),
                    module,
                    role,
                    obligations,
                }
            })
            .collect()
    }

    fn build(&self, params: &str) -> Result<FlatNetlist, String> {
        module_as_top(&parse(params)?).map(|(net, _)| net)
    }

    fn model_files(&self) -> Vec<(String, String)> {
        FILES
            .iter()
            .map(|(n, t)| (n.to_string(), t.to_string()))
            .collect()
    }

    /// One register answers each clock from its own flops: the step claim says all of it.
    fn time_dependent(&self) -> bool {
        false
    }

    /// None expected: the K4 sweep (row 5c) must find no mutant that only the claims' own
    /// environment keeps equivalent.
    fn constrained_equivalents(&self, _params: &str) -> Option<(usize, String)> {
        None
    }

    fn no_size_parameter(&self) -> bool {
        false
    }

    /// The miter does not collapse: the netlist has cells to compare.
    fn collapsed_miter_reason(&self, _params: &str) -> Option<&'static str> {
        None
    }

    fn sabotages(&self) -> Vec<String> {
        FAULTS.iter().map(|(name, _)| name.to_string()).collect()
    }

    fn prove(&self, sabotage: Option<usize>, engine: &mut Engine<'_>) -> Result<String, Failure> {
        let fault = match sabotage {
            None => Fault::None,
            Some(i) => match FAULTS.get(i) {
                Some((_, f)) => *f,
                None => return Err(refusal("no such model sabotage")),
            },
        };
        let sets = self.sets();
        let params: Vec<Params> = sets
            .iter()
            .map(|s| parse(&s.params).map_err(refusal))
            .collect::<Result<_, _>>()?;
        let nets: Vec<FlatNetlist> = sets
            .iter()
            .map(|s| self.build(&s.params).map_err(refusal))
            .collect::<Result<_, _>>()?;
        let models: Vec<ReadRegModel> = params
            .iter()
            .map(|p| ReadRegModel::wrong(*p, fault))
            .collect();
        let rst = ReadRegRst;
        let files: Vec<(&str, &[u8])> = FILES.iter().map(|(n, t)| (*n, t.as_bytes())).collect();
        let mut jobs = Vec::new();
        for (((s, net), model), p) in sets.iter().zip(&nets).zip(&models).zip(&params) {
            let id = claim_id(self, &s.params).map_err(|e| refusal(e.to_string()))?;
            let brick = || tag(self, &s.params).map_err(|e| refusal(e.to_string()));
            let mut step = Claim::step(&id, "", model)
                .with_brick(brick()?)
                .with_model_files(&files)
                .map_err(|e| refusal(e.to_string()))?;
            if enumerable(p, net) {
                step = step.with_native(native(*p));
            }
            jobs.push(Job { claim: step, net });
            // A wrong model changes only the step claim; the reset row reads no model.
            if sabotage.is_some() {
                continue;
            }
            let init = vec![false; p.state_bits()];
            let reset = Claim::reset(&format!("{id}/reset"), "", &rst, &init)
                .with_brick(brick()?)
                .with_model_files(&files)
                .map_err(|e| refusal(e.to_string()))?;
            jobs.push(Job { claim: reset, net });
        }
        engine(&jobs)
    }

    fn hostile(&self) -> Vec<String> {
        [
            "",
            "width=0",
            "width=17",
            "width=04",
            "width=-1",
            "width=8;x=1",
            "x=8",
            "width=18446744073709551616",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }
}
