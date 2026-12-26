//! # The time-dependent brick: `clock-enable-div` (ING05 4.2 and 2.10, slice B6)
//!
//! ```text
//!   real  div_w=16   (a baud divisor: 33 free bits, SAT only)
//!   twin  div_w=4    (9 free bits, enumerated)
//! ```
//!
//! ```text
//!   part 1  the netlist equals the spec machine                               receipt rows
//!   part 2  the spec machine ALONE, with `div` held, pulses every div clocks  run in `pattern`
//!             every div of every width 1..=8                                  exhaustive over that
//!   part 3  the netlist simulated from reset at the pins, `div` changing,
//!           against a timestamp oracle                                        tested
//! ```
//!
//! ## The invariant
//!
//! `count != 2^div_w - 1`: the count only rises while `count + 1 < div`, and `div` cannot exceed
//! all ones.  It holds for **any** sequence of `div` values.  (ING05 4.2 proposed `count < div`,
//! which is false as soon as `div` is lowered.)
//!
//! ## Rows per parameter set
//!
//! `reset`, `inv/base`, `inv/step`, `step/miter` (under the invariant), `miter` (from every
//! state); the twin also `step/exhaustive` and `exhaustive`.

use crate::kit::{
    claim_id, limits, refusal, tag, BrickProof, Engine, PatternPart, Role, Rung, SetInfo,
};
use brick_models::models::clock_enable_div::{
    check_held_divisors, native, DivInRange, DivModel, DivOracle, DivRst, Fault, Params, FILES,
};
use hnl_bricks_io::{clock_enable_div_module, ClockEnableDivCfg};
use hnl_builder::NetlistBuilder;
use hnl_flat::{from_netlist, FlatNetlist, Machine};
use hw_proof::{BrickKind, Claim, Failure, Job};

/// The brick.
pub struct Brick;

/// The brick's name in the kit.
pub const NAME: &str = "clock-enable-div";

/// The invariant's name: its rows are `<P>/inv/base` and `<P>/inv/step`.
const INVARIANT: &str = "inv";

/// The real instance and its twin.
const SETS: [(Params, Role); 2] = [
    (Params { div_w: 16 }, Role::Real),
    (Params { div_w: 4 }, Role::Twin),
];

/// The canonical keys.
const KEYS: [&str; 1] = ["div_w"];

/// The model sabotages: the two of ING05 4.2 and three more.
const FAULTS: [(&str, Fault); 5] = [
    ("period-one-too-long", Fault::PeriodOneTooLong),
    ("pulse-two-wide", Fault::PulseTwoWide),
    ("zero-ticks", Fault::ZeroTicks),
    ("reload-missing", Fault::ReloadMissing),
    ("reset-not-zero", Fault::ResetNotZero),
];

/// The canonical params string of `p`.
fn params_of(p: &Params) -> String {
    brick_kit::Params::new()
        .int("div_w", p.div_w)
        .canonical()
        .unwrap_or_default()
}

/// The parameters from the values of [`KEYS`].
fn from_values(v: &[u64]) -> Result<Params, String> {
    Ok(Params { div_w: v[0] })
}

/// The builder's configuration of `p`, which has passed `Params::check`.
fn cfg_of(p: &Params) -> ClockEnableDivCfg {
    ClockEnableDivCfg {
        div_w: p.div_w as usize,
    }
}

/// The module of the builder for `p` as the top of a flat netlist, and its name.
fn module_as_top(p: &Params) -> Result<(FlatNetlist, String), String> {
    let mut b = NetlistBuilder::new("brick_unused_root");
    let name = clock_enable_div_module(&mut b, &cfg_of(p));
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

    fn invariants(&self) -> Vec<String> {
        vec![INVARIANT.to_string()]
    }

    fn sets(&self) -> Vec<SetInfo> {
        SETS.iter()
            .map(|(p, role)| {
                let (module, fits) = match module_as_top(p) {
                    Ok((net, name)) => (name, enumerable(p, &net)),
                    Err(_) => (String::new(), false),
                };
                let mut obligations: Vec<String> =
                    ["reset", "inv/base", "inv/step", "step/miter", "miter"]
                        .iter()
                        .map(|s| s.to_string())
                        .collect();
                if fits {
                    obligations.push("step/exhaustive".to_string());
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

    fn time_dependent(&self) -> bool {
        true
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
        let models: Vec<DivModel> = params.iter().map(|p| DivModel::wrong(*p, fault)).collect();
        let ranges: Vec<DivInRange> = params.iter().map(|p| DivInRange { p: *p }).collect();
        let rst = DivRst;
        let files: Vec<(&str, &[u8])> = FILES.iter().map(|(n, t)| (*n, t.as_bytes())).collect();
        let mut jobs = Vec::new();
        for (k, s) in sets.iter().enumerate() {
            let id = claim_id(self, &s.params).map_err(|e| refusal(e.to_string()))?;
            let brick = || tag(self, &s.params).map_err(|e| refusal(e.to_string()));
            let (reset_id, inv_id) = (format!("{id}/reset"), format!("{id}/{INVARIANT}"));
            // Under the invariant (the states the brick can reach), and from every state.
            let step = Claim::step(&format!("{id}/step"), "", &models[k])
                .with_inv(&inv_id, &reset_id, &ranges[k])
                .with_rst(&rst)
                .with_brick(brick()?)
                .with_model_files(&files)
                .map_err(|e| refusal(e.to_string()))?;
            let mut every_state = Claim::step(&id, "", &models[k]);
            if enumerable(&params[k], &nets[k]) {
                every_state = every_state.with_native(native(params[k]));
            }
            let every_state = every_state
                .with_brick(brick()?)
                .with_model_files(&files)
                .map_err(|e| refusal(e.to_string()))?;
            jobs.push(Job {
                claim: step,
                net: &nets[k],
            });
            jobs.push(Job {
                claim: every_state,
                net: &nets[k],
            });
            // A wrong model changes only the step claims; the reset and the invariant do not
            // read a model.
            if sabotage.is_some() {
                continue;
            }
            let init = vec![false; params[k].state_bits()];
            let reset = Claim::reset(&reset_id, "", &rst, &init)
                .with_brick(brick()?)
                .with_model_files(&files)
                .map_err(|e| refusal(e.to_string()))?;
            let invariant: Claim = Claim::invariant(&inv_id, "", &rst)
                .with_predicate(&ranges[k])
                .into();
            let invariant = invariant
                .with_brick(brick()?)
                .with_model_files(&files)
                .map_err(|e| refusal(e.to_string()))?;
            jobs.push(Job {
                claim: reset,
                net: &nets[k],
            });
            jobs.push(Job {
                claim: invariant,
                net: &nets[k],
            });
        }
        engine(&jobs)
    }

    fn pattern(&self) -> Result<Vec<PatternPart>, String> {
        let (mut runs, mut clocks) = (0u64, 0u64);
        for div_w in 1..=8 {
            let (r, c) =
                check_held_divisors(Params { div_w }).map_err(|e| format!("part 2, {e}"))?;
            runs += r;
            clocks += c;
        }
        let mut pin_clocks = 0u64;
        for (p, _) in &SETS {
            pin_clocks += simulate_from_reset(p)?;
        }
        Ok(vec![
            PatternPart {
                part: 2,
                what: format!(
                    "the spec machine alone, with div held, pulses in exactly the clocks t with t mod div = div - 1 (never for div = 0), over this domain only: every div of every width 1..=8, three periods each ({runs} runs, {clocks} clocks); the 16-bit set is not in this domain"
                ),
                rung: Rung::Exhaustive,
                how: "run of the plain-integer spec machine against arithmetic on the clock number"
                    .to_string(),
            },
            PatternPart {
                part: 3,
                what: format!(
                    "the netlist simulated from the all-ones state, reset, then div changing pseudo-randomly and, for each registered set, its largest div held for two periods ({pin_clocks} clocks): tick on every clock equals the timestamp oracle"
                ),
                rung: Rung::Tested,
                how: "simulation of the flat netlist, compared with a second written model"
                    .to_string(),
            },
        ])
    }

    fn hostile(&self) -> Vec<String> {
        [
            "",
            "div_w=0",
            "div_w=17",
            "div_w=04",
            "div_w=-1",
            "div_w=4;x=1",
            "x=4",
            "div_w=18446744073709551616",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }
}

/// Part 3 for one parameter set: all flops 1, reset, then a pseudo-random stream in which `div`
/// is often small and sometimes changes, then the largest `div` held for two periods.  Returns
/// the number of clocks compared.
fn simulate_from_reset(p: &Params) -> Result<u64, String> {
    let (net, _) = module_as_top(p)?;
    let mut machine = Machine::new(&net).map_err(|e| format!("the netlist is invalid: {e:?}"))?;
    machine
        .set_state(&vec![true; net.flops.len()])
        .map_err(|e| format!("cannot set the state: {e}"))?;
    let max = (1u64 << p.div_w) - 1;
    let mut oracle = DivOracle::new(*p);
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut div = 3;
    let random = 20_000u64;
    let held = 2 * max + 2;
    for t in 0..random + held {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        if t >= random {
            div = max;
        } else if seed.is_multiple_of(29) {
            div = ((seed >> 20) % 12) & max;
        }
        let rst = t == 0 || t == random || (t < random && seed.is_multiple_of(997));
        let mut inputs = vec![false, rst];
        inputs.extend((0..p.div_w).map(|i| (div >> i) & 1 == 1));
        let out = machine
            .step(&inputs)
            .map_err(|e| format!("cannot step: {e}"))?;
        let want = oracle.tick(rst, div);
        if out != [want] {
            return Err(format!(
                "{p:?}: clock {t}, div {div}: the netlist shows {out:?}, the oracle {want}"
            ));
        }
        oracle.clock(rst, div);
    }
    Ok(random + held)
}
