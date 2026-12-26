//! # The brick `reset-sync`: assert at once, release on a clock edge (ING05 4.2, slice B9)
//!
//! ```text
//!   rst_in ──reset──► every stage     1 ──► D Q ──► D Q ──► D Q ──► NOT ──► rst_out
//!                                      real stages=3, twin stages=2
//! ```
//!
//! Three kinds of evidence, and none is a statement about metastability:
//!
//! * rows `reset`, `miter`, `exhaustive`: in whole clocks, `rst_out` is high in the clock
//!   `rst_in` is high and for `stages` clocks after it, from every state;
//! * the **structural lint** (`check_reset_synchroniser`), run inside `prove`, so `gen`, `check`
//!   and `conform` all fail if the assert misses a flop or the release is not only registered;
//! * the assumption ids `gate.sequential.ideal-dff`, `gate.cdc.async-input-synchronised`
//!   (proposed), `gate.reset.async-controls-state-independent` (proposed),
//!   `gate.reset.single-clock` (proposed) and `gate.reset.recovery-removal-met` (proposed), stated
//!   in the contract.

use crate::kit::{
    check_reset_synchroniser, claim_id, limits, refusal, tag, BrickProof, Engine, Role, SetInfo,
};
use brick_models::models::reset_sync::{native, Fault, Params, ResetModel, ResetRst, FILES};
use hnl_bricks_io::{reset_sync_module, ResetSyncCfg};
use hnl_builder::NetlistBuilder;
use hnl_flat::{from_netlist, FlatNetlist};
use hw_proof::{BrickKind, Claim, Failure, Job};

/// The brick.
pub struct Brick;

/// The brick's name in the kit.
pub const NAME: &str = "reset-sync";

/// The real instance and its twin.
const SETS: [(Params, Role); 2] = [
    (Params { stages: 3 }, Role::Real),
    (Params { stages: 2 }, Role::Twin),
];

/// The canonical keys.
const KEYS: [&str; 1] = ["stages"];

/// The model sabotages.
const FAULTS: [(&str, Fault); 5] = [
    ("release-async", Fault::ReleaseAsync),
    ("stage-short", Fault::StageShort),
    ("polarity-inverted", Fault::PolarityInverted),
    ("assert-sync", Fault::AssertSync),
    ("reset-missing", Fault::ResetMissing),
];

/// The canonical params string of `p`.
fn params_of(p: &Params) -> String {
    brick_kit::Params::new()
        .int("stages", p.stages)
        .canonical()
        .unwrap_or_default()
}

/// The parameters from the values of [`KEYS`].
fn from_values(v: &[u64]) -> Result<Params, String> {
    Ok(Params { stages: v[0] })
}

/// The builder's configuration of `p`, which has passed `Params::check`.
fn cfg_of(p: &Params) -> ResetSyncCfg {
    ResetSyncCfg {
        stages: p.stages as usize,
    }
}

/// The module of the builder for `p` as the top of a flat netlist, and its name.
fn module_as_top(p: &Params) -> Result<(FlatNetlist, String), String> {
    let mut b = NetlistBuilder::new("brick_unused_root");
    let name = reset_sync_module(&mut b, &cfg_of(p));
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

    /// Every output is a function of the registers and `rst_in` in the same clock: the step claim
    /// says all of it, so there is no 2.10 waveform pattern to run.
    fn time_dependent(&self) -> bool {
        false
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
        // The structural lint (ING05 4.2): assert reaches every flop, only release registered.
        for (net, p) in nets.iter().zip(&params) {
            check_reset_synchroniser(net, p.state_bits()).map_err(refusal)?;
        }
        let models: Vec<ResetModel> = params
            .iter()
            .map(|p| ResetModel::wrong(*p, fault))
            .collect();
        let rst = ResetRst;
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
            // Under reset every stage is clear: nothing has been released.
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
            "stages=0",
            "stages=1",
            "stages=9",
            "stages=03",
            "stages=-1",
            "stages=3;x=1",
            "x=3",
            "stages=18446744073709551616",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }
}
