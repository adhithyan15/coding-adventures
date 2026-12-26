//! # The brick `cbus4`: the protocol monitor of the Ingot-4X memory bus (ING05 4.3, slice B-cbus)
//!
//! ```text
//!   core ──► src_strobe src cm_rom cm_ram opa wdata exec ──► slaves ──► rdata (OR)
//!                          │                                              │
//!                          └──────────────► monitor ◄─────────────────────┘
//!                                            bad[6] (this clock), seen[6] (sticky)
//! ```
//!
//! Rows per parameter set: `reset`, `miter` (the netlist equals the model from every state, SAT
//! and DRAT, `checked`) and, for the twin, `exhaustive` (every state and input, against the
//! plain-integer model too).  The real instance (`banks=4;data_w=4`, the bus of ING04 5.2) has
//! 28 input bits (`rst` included, `clk` not) and 6 state bits, 34 in all, too many to enumerate;
//! the twin has 14 and 6, so 2^20 cases.
//!
//! The claim is about the **monitor**: it flags what the six rules say.  That `rom-port-chip` and
//! `ram-reg-chip` satisfy the protocol is slice B11.  The planted slaves and the replay of the
//! 4004 simulator are tests of `hnl-bricks-bus`, `tested`, not receipt rows.
use crate::kit::{claim_id, limits, refusal, tag, BrickProof, Engine, Role, SetInfo};
use brick_models::models::cbus4::{native, Fault, MonitorModel, MonitorRst, Params, FILES};
use hnl_bricks_bus::{cbus4_monitor_module, Cbus4Cfg};
use hnl_builder::NetlistBuilder;
use hnl_flat::{from_netlist, FlatNetlist};
use hw_proof::{BrickKind, Claim, Failure, Job};

/// The brick.
pub struct Brick;

/// The brick's name in the kit.
pub const NAME: &str = "cbus4";

/// The real instance (the bus of ING04 5.2) and its twin.
const SETS: [(Params, Role); 2] = [
    (
        Params {
            banks: 4,
            data_w: 4,
        },
        Role::Real,
    ),
    (
        Params {
            banks: 2,
            data_w: 1,
        },
        Role::Twin,
    ),
];

/// The canonical keys, in order.
const KEYS: [&str; 2] = ["banks", "data_w"];

/// The model sabotages.
const FAULTS: [(&str, Fault); 6] = [
    ("opa-decoded-during-src", Fault::OpaDecodedDuringSrc),
    ("exec-ignored", Fault::ExecIgnored),
    ("rom-read-dropped", Fault::RomReadDropped),
    ("rom-during-src-allowed", Fault::RomDuringSrcAllowed),
    ("reset-missing", Fault::ResetMissing),
    ("not-sticky", Fault::NotSticky),
];

/// The canonical params string of `p`.
fn params_of(p: &Params) -> String {
    brick_kit::Params::new()
        .int("banks", p.banks)
        .int("data_w", p.data_w)
        .canonical()
        .unwrap_or_default()
}

/// The parameters from the values of [`KEYS`].
fn from_values(v: &[u64]) -> Result<Params, String> {
    Ok(Params {
        banks: v[0],
        data_w: v[1],
    })
}

/// The builder's configuration of `p`, which has passed `Params::check`.
fn cfg_of(p: &Params) -> Cbus4Cfg {
    Cbus4Cfg {
        banks: p.banks as usize,
        data_w: p.data_w as usize,
    }
}

/// The module of the builder for `p` as the top of a flat netlist, and its name.
fn module_as_top(p: &Params) -> Result<(FlatNetlist, String), String> {
    let mut b = NetlistBuilder::new("brick_unused_root");
    let name = cbus4_monitor_module(&mut b, &cfg_of(p));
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

    /// Every output is a function of the flags and this clock's signals: the step claim says all
    /// of it, so there is no 2.10 waveform pattern to run.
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
        let models: Vec<MonitorModel> = params
            .iter()
            .map(|p| MonitorModel::wrong(*p, fault))
            .collect();
        let rst = MonitorRst;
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
            "banks=4",
            "data_w=4",
            "banks=0;data_w=4",
            "banks=5;data_w=4",
            "banks=4;data_w=0",
            "banks=4;data_w=5",
            "banks=04;data_w=4",
            "banks=-1;data_w=4",
            "data_w=4;banks=4",
            "banks=4;data_w=4;x=1",
            "banks=4;data_w=18446744073709551616",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }
}
