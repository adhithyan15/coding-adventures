//! # The brick `gpio`: a port with a direction register (ING05 4.1, slice B4)
//!
//! ```text
//!   real  width=4 dir=1   29 free bits: SAT only (`checked`)
//!   real  width=3 dir=1   23 free bits: also enumerated in the receipt (`exhaustive`)
//!   twin  width=2 dir=1   17 free bits: enumerated in the receipt and on every mutant
//! ```
//!
//! Why three: the sweep (conform row 5c) wants its twin enumerated on every mutant, within a work
//! cap of 2^20 (ING05 2.14), and a sequential brick fits that at roughly 17 to 19 free bits.
//! Width 3 is past it, but its receipt still enumerates the whole domain, so it stays registered
//! as a second real instance (as `ripple-adder` has more than one).
//!
//! The register map and timing are in `hnl-bricks-io::gpio`.  The pins go through the
//! synchroniser, so the structural lint of `input-sync` is run on `gpio`'s netlists too.

use crate::kit::{
    check_synchronised_input, claim_id, limits, refusal, tag, BrickProof, Engine, Role, SetInfo,
};
use brick_models::models::gpio::{native, Fault, GpioModel, GpioRst, Params, FILES};
use hnl_bricks_io::{gpio_module, GpioCfg};
use hnl_builder::NetlistBuilder;
use hnl_flat::{from_netlist, FlatNetlist};
use hw_proof::{BrickKind, Claim, Failure, Job};

/// The brick.
pub struct Brick;

/// The brick's name in the kit.
pub const NAME: &str = "gpio";

/// The two real instances and the twin.
const SETS: [(Params, Role); 3] = [
    (
        Params {
            width: 4,
            dir: true,
        },
        Role::Real,
    ),
    (
        Params {
            width: 3,
            dir: true,
        },
        Role::Real,
    ),
    (
        Params {
            width: 2,
            dir: true,
        },
        Role::Twin,
    ),
];

/// The canonical keys.
const KEYS: [&str; 2] = ["dir", "width"];

/// The model sabotages.
const FAULTS: [(&str, Fault); 5] = [
    ("write-enable-inverted", Fault::WriteEnableInverted),
    ("reset-missing", Fault::ResetMissing),
    ("readback-returns-pin", Fault::ReadbackReturnsPin),
    ("direction-inverted", Fault::DirectionInverted),
    ("pin-direct", Fault::PinDirect),
];

/// The canonical params string of `p`.
fn params_of(p: &Params) -> String {
    brick_kit::Params::new()
        .flag("dir", p.dir)
        .int("width", p.width)
        .canonical()
        .unwrap_or_default()
}

/// The parameters from the values of [`KEYS`].
fn from_values(v: &[u64]) -> Result<Params, String> {
    if v[0] > 1 {
        return Err("dir is 0 or 1".to_string());
    }
    Ok(Params {
        width: v[1],
        dir: v[0] == 1,
    })
}

/// The builder's configuration of `p`, which has passed `Params::check`.
fn cfg_of(p: &Params) -> GpioCfg {
    GpioCfg {
        width: p.width as usize,
        dir: p.dir,
    }
}

/// The module of the builder for `p` as the top of a flat netlist, and its name.
fn module_as_top(p: &Params) -> Result<(FlatNetlist, String), String> {
    let mut b = NetlistBuilder::new("brick_unused_root");
    let name = gpio_module(&mut b, &cfg_of(p));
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

    /// The miter is expected to be real evidence: no collapse is declared.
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
        // The structural lint (ING05 4.1 and 9.8): each pin reaches logic only through two flops.
        for net in &nets {
            check_synchronised_input(net, "pin_in").map_err(refusal)?;
        }
        let models: Vec<GpioModel> = params.iter().map(|p| GpioModel::wrong(*p, fault)).collect();
        let rst = GpioRst;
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
            "width=4",
            "dir=1",
            "dir=1;width=0",
            "dir=1;width=17",
            "dir=1;width=04",
            "dir=2;width=4",
            "width=4;dir=1",
            "dir=1;width=4;x=1",
            "dir=1;width=18446744073709551616",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }
}
