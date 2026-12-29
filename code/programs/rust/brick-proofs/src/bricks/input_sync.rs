//! # The brick `input-sync`: the two-flop synchroniser (ING05 4.1, slice B4)
//!
//! ```text
//!   pin_in ──► D Q ──► D Q ──► q          real width=4, twin width=3
//! ```
//!
//! Three kinds of evidence, and none is a statement about metastability (M11):
//!
//! * rows `reset`, `miter`, `exhaustive`: the netlist is a delay line of two clocks;
//! * the **structural lint** (`check_synchronised_input`), run inside `prove`, so `gen`,
//!   `check` and `conform` all fail if a pin ever reaches logic or an output directly;
//! * the assumption ids `gate.sequential.ideal-dff` and `gate.cdc.async-input-synchronised`,
//!   stated in the contract.

use crate::kit::{
    check_synchronised_input, claim_id, limits, refusal, tag, BrickProof, Engine, Role, SetInfo,
};
use brick_models::models::input_sync::{native, Fault, Params, SyncModel, SyncRst, FILES};
use hnl_bricks_io::{input_sync_module, InputSyncCfg};
use hnl_builder::NetlistBuilder;
use hnl_flat::{from_netlist, FlatNetlist};
use hw_proof::{BrickKind, Claim, Failure, Job};

/// The brick.
pub struct Brick;

/// The brick's name in the kit.
pub const NAME: &str = "input-sync";

/// The real instance and its twin.
const SETS: [(Params, Role); 2] = [
    (Params { width: 4 }, Role::Real),
    (Params { width: 3 }, Role::Twin),
];

/// Why the `/miter` rows say `collapsed constant-fold`.  The function is `q = rst ? 0 : s2` and
/// `(s1', s2') = rst ? (0, 0) : (pin_in, s1)`: multiplexers and wires, which any faithful model
/// writes with the very nodes the netlist has.  The evidence is elsewhere (the `exhaustive` row,
/// the model sabotages, the sweep for flop and reset edits, and the wiring sabotages of conform
/// row 6c).
pub const COLLAPSE_REASON: &str = "wiring and registers only (q = rst ? 0 : s2, next = rst ? 0 : {s1, pin}): any faithful model hashes to the netlist's own AIG nodes";

/// The canonical keys.
const KEYS: [&str; 1] = ["width"];

/// The model sabotages.
const FAULTS: [(&str, Fault); 3] = [
    ("reset-missing", Fault::ResetMissing),
    ("one-stage", Fault::OneStage),
    ("pin-direct", Fault::PinDirect),
];

/// The canonical params string of `p`.
fn params_of(p: &Params) -> String {
    brick_kit::Params::new()
        .int("width", p.width)
        .canonical()
        .unwrap_or_default()
}

/// The parameters from the values of [`KEYS`].
fn from_values(v: &[u64]) -> Result<Params, String> {
    Ok(Params { width: v[0] })
}

/// The builder's configuration of `p`, which has passed `Params::check`.
fn cfg_of(p: &Params) -> InputSyncCfg {
    InputSyncCfg {
        width: p.width as usize,
    }
}

/// The module of the builder for `p` as the top of a flat netlist, and its name.
fn module_as_top(p: &Params) -> Result<(FlatNetlist, String), String> {
    let mut b = NetlistBuilder::new("brick_unused_root");
    let name = input_sync_module(&mut b, &cfg_of(p));
    let mut nl = b
        .finish()
        .map_err(|e| format!("the builder refused: {e:?}"))?;
    nl.top = name.clone();
    let flat = from_netlist(&nl).map_err(|e| format!("the conversion refused: {e:?}"))?;
    Ok((flat, name))
}

/// The parameters a canonical string names, or why it is refused.  The string must be exactly
/// what [`params_of`] writes.
fn parse(params: &str) -> Result<Params, String> {
    let pairs: Vec<&str> = params.split(';').collect();
    if pairs.len() != KEYS.len() {
        return Err(format!("the params are the keys {KEYS:?}"));
    }
    let mut values = Vec::new();
    for (pair, key) in pairs.iter().zip(KEYS) {
        let (k, text) = pair
            .split_once('=')
            .ok_or_else(|| "each pair is key=value".to_string())?;
        if k != key {
            return Err(format!("expected the key {key}"));
        }
        let n: u64 = text
            .parse()
            .map_err(|_| "a value is a plain decimal number".to_string())?;
        values.push(n);
    }
    let p = from_values(&values)?;
    p.check()?;
    if params_of(&p) != params {
        return Err("the params are not canonical".to_string());
    }
    Ok(p)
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
            .map(|(p, role)| {
                let (module, fits) = match module_as_top(p) {
                    Ok((net, name)) => (name, enumerable(p, &net)),
                    Err(_) => (String::new(), false),
                };
                let mut obligations = vec!["reset".to_string(), "miter".to_string()];
                if fits {
                    obligations.push("exhaustive".to_string());
                }
                SetInfo {
                    params: params_of(p),
                    module,
                    role: *role,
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

    /// A port answers each clock from its own registers: the step claim says all of it, so
    /// there is no 2.10 waveform pattern to run.
    fn time_dependent(&self) -> bool {
        false
    }

    /// The brick has a width parameter, so row 6 wants its enumerable twin.
    fn no_size_parameter(&self) -> bool {
        false
    }

    /// None expected: the K4 sweep (row 5c) must find no mutant that only the claims' own
    /// environment keeps equivalent.
    fn constrained_equivalents(&self, _params: &str) -> Option<(usize, String)> {
        None
    }

    /// The one declared exception of the kit (conform row 6c): the block is wiring and
    /// registers, so its miter collapses for every honest model.
    fn collapsed_miter_reason(&self, _params: &str) -> Option<&'static str> {
        Some(COLLAPSE_REASON)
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
        // The structural lint (ING05 4.1 and 9.8): each pin reaches logic only through two flops.
        for net in &nets {
            check_synchronised_input(net, "pin_in").map_err(refusal)?;
        }
        let models: Vec<SyncModel> = params.iter().map(|p| SyncModel::wrong(*p, fault)).collect();
        let rst = SyncRst;
        let files: Vec<(&str, &[u8])> = FILES.iter().map(|(n, t)| (*n, t.as_bytes())).collect();
        let mut jobs = Vec::new();
        for (((s, net), model), p) in sets.iter().zip(&nets).zip(&models).zip(&params) {
            let id = claim_id(self, &s.params).map_err(|e| refusal(e.to_string()))?;
            let brick = || tag(self, &s.params).map_err(|e| refusal(e.to_string()));
            // The functional claim: the netlist equals the model from every state.  The plain
            // integer form joins in wherever the space is small enough to enumerate.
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
            "width=4;x=1",
            "x=4",
            "width=18446744073709551616",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }
}
