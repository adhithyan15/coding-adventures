//! # The time-dependent brick: `timer` (ING05 4.2 and the 2.10 pattern, slice B6)
//!
//! ```text
//!   real  cnt_w=8 pre_w=4 compare=1 reload=1     (38 free bits: SAT only)
//!   twin  cnt_w=3 pre_w=2 compare=1 reload=1     (21 free bits: every state and input)
//! ```
//!
//! A timer is about a *sequence of clocks*, so the claim is made in the three parts of 2.10:
//!
//! ```text
//!   part 1  the netlist equals the spec machine from EVERY state              receipt rows
//!             real: SAT miter with the DRAT check                             checked
//!             twin: also enumerated over every state and input                exhaustive
//!   part 2  the spec machine ALONE, run free, against closed-form arithmetic  run in `pattern`
//!             every cmp and both modes over a stated grid                     exhaustive over that grid
//!   part 3  the netlist, simulated from reset at the pins on pseudo-random
//!           streams, against a countdown oracle                               tested
//! ```
//!
//! ## No invariant
//!
//! ING05 4.2 proposed `prescaler < 2^pre_w`.  A `pre_w`-bit register cannot hold anything else,
//! so no mutation of the netlist could break it and HW06 would find no engine control.  Every
//! state of this brick is reachable (the counter is writable), so the `miter` row is simply from
//! every state.
//!
//! ## Rows per parameter set
//!
//! `reset` (from any state one `rst` clock reaches 0), `miter` (netlist equals the model from
//! every state) and, for the twin, `exhaustive`.

use crate::kit::{
    claim_id, limits, refusal, tag, BrickProof, Engine, PatternPart, Role, Rung, SetInfo,
};
use brick_models::models::timer::{
    check_free_running, native, Fault, Params, TimerIn, TimerModel, TimerOracle, TimerRst, FILES,
};
use hnl_bricks_io::{timer_module, TimerCfg};
use hnl_builder::NetlistBuilder;
use hnl_flat::{from_netlist, FlatNetlist, Machine};
use hw_proof::{BrickKind, Claim, Failure, Job};

/// The brick.
pub struct Brick;

/// The brick's name in the kit.
pub const NAME: &str = "timer";

/// The real instance and its twin.
const SETS: [(Params, Role); 2] = [
    (
        Params {
            cnt_w: 8,
            pre_w: 4,
            compare: true,
            reload: true,
        },
        Role::Real,
    ),
    (
        Params {
            cnt_w: 3,
            pre_w: 2,
            compare: true,
            reload: true,
        },
        Role::Twin,
    ),
];

/// The canonical keys.
const KEYS: [&str; 4] = ["cnt_w", "compare", "pre_w", "reload"];

/// The model sabotages: the five of ING05 4.2 and four more.
const FAULTS: [(&str, Fault); 9] = [
    ("terminal-off-by-one", Fault::TerminalOffByOne),
    ("flag-not-sticky", Fault::FlagNotSticky),
    ("prescaler-early", Fault::PrescalerEarly),
    ("clear-beats-set", Fault::ClearBeatsSet),
    ("write-and-increment", Fault::WriteAndIncrement),
    ("enable-ignored", Fault::EnableIgnored),
    ("reload-missing", Fault::ReloadMissing),
    ("stops-instead-of-wrapping", Fault::Saturates),
    ("reset-not-zero", Fault::ResetNotZero),
];

/// The canonical params string of `p`.
fn params_of(p: &Params) -> String {
    brick_kit::Params::new()
        .int("cnt_w", p.cnt_w)
        .flag("compare", p.compare)
        .int("pre_w", p.pre_w)
        .flag("reload", p.reload)
        .canonical()
        .unwrap_or_default()
}

/// The parameters from the values of [`KEYS`].
fn from_values(v: &[u64]) -> Result<Params, String> {
    if v[1] > 1 || v[3] > 1 {
        return Err("compare and reload are 0 or 1".to_string());
    }
    Ok(Params {
        cnt_w: v[0],
        compare: v[1] == 1,
        pre_w: v[2],
        reload: v[3] == 1,
    })
}

/// The builder's configuration of `p`, which has passed `Params::check`.
fn cfg_of(p: &Params) -> TimerCfg {
    TimerCfg {
        cnt_w: p.cnt_w as usize,
        pre_w: p.pre_w as usize,
        compare: p.compare,
        reload: p.reload,
    }
}

/// The module of the builder for `p` as the top of a flat netlist, and its name.
fn module_as_top(p: &Params) -> Result<(FlatNetlist, String), String> {
    let mut b = NetlistBuilder::new("brick_unused_root");
    let name = timer_module(&mut b, &cfg_of(p));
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
        let models: Vec<TimerModel> = params
            .iter()
            .map(|p| TimerModel::wrong(*p, fault))
            .collect();
        let rst = TimerRst;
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

    fn pattern(&self) -> Result<Vec<PatternPart>, String> {
        let mut grid = Vec::new();
        for cnt_w in 1..=4 {
            for pre_w in 0..=2 {
                for (compare, reload) in [(false, false), (true, false), (true, true)] {
                    grid.push(Params {
                        cnt_w,
                        pre_w,
                        compare,
                        reload,
                    });
                }
            }
        }
        grid.extend(SETS.iter().map(|(p, _)| *p));
        let mut runs = 0u64;
        let mut clocks = 0u64;
        for p in &grid {
            let (r, c) = check_free_running(*p).map_err(|e| format!("part 2, {e}"))?;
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
                    "the spec machine alone, enabled and never written, gives the count, the strobes and the flag of closed-form arithmetic (with clear_flag low, and with it high, where the flag shows the event of the clock before), over this domain only: cnt_w 1..=4, pre_w 0..=2 in all three flag combinations and the registered sets, every cmp, both modes, two periods of the free counter each ({runs} runs, {clocks} clocks); no writes"
                ),
                rung: Rung::Exhaustive,
                how: "run of the plain-integer spec machine against arithmetic on the clock number"
                    .to_string(),
            },
            PatternPart {
                part: 3,
                what: format!(
                    "the netlist simulated from the all-ones state (every flop 1), reset, then pseudo-random inputs ({pin_clocks} clocks over the {} registered sets): every pin on every clock equals the countdown oracle",
                    SETS.len()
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
            "cnt_w=8",
            "cnt_w=0;compare=1;pre_w=4;reload=1",
            "cnt_w=17;compare=1;pre_w=4;reload=1",
            "cnt_w=8;compare=1;pre_w=17;reload=1",
            "cnt_w=8;compare=2;pre_w=4;reload=1",
            "cnt_w=8;compare=0;pre_w=4;reload=1",
            "cnt_w=08;compare=1;pre_w=4;reload=1",
            "cnt_w=-1;compare=1;pre_w=4;reload=1",
            "compare=1;cnt_w=8;pre_w=4;reload=1",
            "cnt_w=8;compare=1;pre_w=4;reload=1;x=1",
            "cnt_w=18446744073709551616;compare=1;pre_w=4;reload=1",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }
}

/// `x`'s low `n` bits, bit 0 first.
fn push_bits(out: &mut Vec<bool>, x: u64, n: u64) {
    out.extend((0..n).map(|i| (x >> i) & 1 == 1));
}

/// The word of a run of bits, bit 0 first.
fn word(bits: &[bool]) -> u64 {
    bits.iter()
        .enumerate()
        .map(|(i, &b)| u64::from(b) << i)
        .sum()
}

/// Part 3 for one parameter set: start the netlist with every flop 1, reset it, then drive
/// pseudo-random inputs and compare every pin with the countdown oracle on every clock.  Returns
/// the number of clocks compared.
fn simulate_from_reset(p: &Params) -> Result<u64, String> {
    let (net, _) = module_as_top(p)?;
    let mut machine = Machine::new(&net).map_err(|e| format!("the netlist is invalid: {e:?}"))?;
    machine
        .set_state(&vec![true; net.flops.len()])
        .map_err(|e| format!("cannot set the state: {e}"))?;
    let mut oracle = TimerOracle::new(*p);
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    // Long enough for the free counter of the real set to wrap several times.
    let clocks = 40_000u64;
    for t in 0..clocks {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        // Writes are rare enough for long counting stretches; `cmp` changes every 4096 clocks.
        let mask = (1u64 << p.cnt_w) - 1;
        let i = TimerIn {
            rst: t == 0 || seed.is_multiple_of(9973),
            en: (seed >> 8) & 15 != 0,
            wr_ctl: t == 1 || (seed >> 12) & 1023 == 0,
            ctl_d: if t == 1 { 3 } else { ((seed >> 22) & 3) | 1 },
            wr_cnt: (seed >> 24) & 1023 == 0,
            wdata: (seed >> 34) & mask,
            cmp: ((t / 4096) * 37 + 5) & mask,
            clear_flag: (seed >> 50) & 63 == 0,
        };
        let mut inputs = vec![false, i.rst, i.en, i.wr_ctl];
        push_bits(&mut inputs, i.ctl_d, 1 + u64::from(p.reload));
        inputs.push(i.wr_cnt);
        push_bits(&mut inputs, i.wdata, p.cnt_w);
        if p.compare {
            push_bits(&mut inputs, i.cmp, p.cnt_w);
        }
        inputs.push(i.clear_flag);
        let out = machine
            .step(&inputs)
            .map_err(|e| format!("cannot step: {e}"))?;
        let w = p.cnt_w as usize;
        let mut got = vec![word(&out[..w])];
        got.extend(out[w..].iter().map(|&b| u64::from(b)));
        let pins = oracle.pins(&i);
        let mut want = vec![pins.cnt, u64::from(pins.overflow)];
        if p.compare {
            want.push(u64::from(pins.matched));
        }
        want.push(u64::from(pins.flag));
        if got != want {
            return Err(format!(
                "{p:?}: clock {t}: the netlist shows {got:?}, the oracle {want:?}"
            ));
        }
        oracle.clock(&i);
    }
    Ok(clocks)
}
