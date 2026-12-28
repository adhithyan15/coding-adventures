//! # Saying again, with the evaluator only, why a SAT model refutes the claim
//!
//! The driver's counterexample is re-evaluated here from the document's own text: the
//! boundary, invariant, abstraction, specification and observation models are all run by the
//! evaluator, with no bit-blasted circuit in sight. A model the evaluator does not confirm is
//! a bug in the lowering and is W0821, never a refutation (VER04y 7.3).

use crate::prepare::Prepared;
use crate::value::flat;
use crate::witness::Judge;
use coding_adventures_warrant_grammar::codegen::EvalValue;
use hw_proof::{Failure, Replay};

fn truth(v: &EvalValue) -> bool {
    matches!(v, EvalValue::Bool(true))
}

/// The inputs of the claim's models on top of `a`: one argument per clock.
struct Claim<'j, 'p, 'a, 'f> {
    j: &'j Judge<'p, 'a, 'f>,
    p: &'p Prepared<'a, 'f>,
}

impl Claim<'_, '_, '_, '_> {
    fn holds(&self, model: &str, args: &[EvalValue]) -> Result<bool, Failure> {
        Ok(truth(&self.j.call(model, args)?))
    }

    /// `head` followed by the first `n` inputs, as the arguments of a clocked model. The
    /// evaluator takes each input as one value.
    fn with_inputs(&self, head: Vec<EvalValue>, is: &[EvalValue], n: usize) -> Vec<EvalValue> {
        let mut v = head;
        v.extend(is.iter().take(n).cloned());
        v
    }

    fn all(&self, models: &[(String, &str)], s: &EvalValue) -> Result<Vec<String>, Failure> {
        let mut bad = Vec::new();
        for (name, m) in models {
            if !self.holds(m, std::slice::from_ref(s))? {
                bad.push(name.clone());
            }
        }
        Ok(bad)
    }

    fn inv_models(&self) -> Vec<(String, &str)> {
        self.p
            .inv
            .iter()
            .enumerate()
            .map(|(j, m)| (format!("inv.{j}"), *m))
            .collect()
    }
}

/// The names of the parts of the obligation `row` that the point `(s, is)` violates, by the
/// evaluator. Empty: the point does not refute the claim (or breaks a premise).
pub fn confirm<'p, 'a, 'f>(
    j: &Judge<'p, 'a, 'f>,
    p: &'p Prepared<'a, 'f>,
    row: &str,
    s: &[bool],
    is: &[Vec<bool>],
) -> Result<Vec<String>, Failure> {
    let c = Claim { j, p };
    let state = j.state(s)?;
    let boundary: Vec<(String, &str)> = p.boundary.iter().map(|(n, m)| (n.clone(), *m)).collect();
    let inv = c.inv_models();
    let abs = j.call(&p.claim.abs, std::slice::from_ref(&state))?;
    let spec_inv = |a: &EvalValue| -> Result<bool, Failure> {
        match &p.spec_m.inv {
            Some(m) => c.holds(m, std::slice::from_ref(a)),
            None => Ok(true),
        }
    };
    let mut out = Vec::new();
    match row {
        "init" => {
            if !j.init(s)? {
                return Ok(out);
            }
            out.extend(
                c.all(&boundary, &state)?
                    .into_iter()
                    .map(|n| format!("init: boundary {n}")),
            );
            out.extend(
                c.all(&inv, &state)?
                    .into_iter()
                    .map(|n| format!("init: {n}")),
            );
            if !c.holds(&p.spec_m.init, std::slice::from_ref(&abs))? {
                out.push("init: A.init".to_string());
            }
            if !spec_inv(&abs)? {
                out.push("init: A.inv".to_string());
            }
        }
        "inv/base" => {
            if j.init(s)? {
                out.extend(
                    c.all(&inv, &state)?
                        .into_iter()
                        .map(|n| format!("inv/base: {n}")),
                );
            }
        }
        "inv/step" => {
            if !c.all(&inv, &state)?.is_empty() {
                return Ok(out);
            }
            let first = is.first().map(|i| j.input(i)).transpose()?;
            let next = j.states(&state, first.as_slice())?;
            if let Some(next) = next.first() {
                out.extend(
                    c.all(&inv, next)?
                        .into_iter()
                        .map(|n| format!("inv/step: {n}")),
                );
            }
        }
        "refine" => {
            if !c.all(&boundary, &state)?.is_empty() || !c.all(&inv, &state)?.is_empty() {
                return Ok(out);
            }
            refine(&c, &mut out, &state, &abs, is)?;
            if !spec_inv(&abs)? {
                out.push("refine (e)".to_string());
            }
        }
        _ => {}
    }
    Ok(out)
}

/// Obligations (a) to (d) of VER04y 6.1.
fn refine(
    c: &Claim<'_, '_, '_, '_>,
    out: &mut Vec<String>,
    state: &EvalValue,
    a: &EvalValue,
    is: &[Vec<bool>],
) -> Result<(), Failure> {
    let (j, p) = (c.j, c.p);
    let k = is.len();
    let inputs = is
        .iter()
        .map(|i| j.input(i))
        .collect::<Result<Vec<_>, _>>()?;
    let mut states = vec![state.clone()];
    states.extend(j.states(state, &inputs)?);
    // The first clock at which the specification says the instruction is done.
    let mut done_at = None;
    for t in 1..=k {
        let done = match u32::try_from(t).ok().and_then(|t| p.claim.done.get(&t)) {
            Some(m) => c.holds(m, &c.with_inputs(vec![a.clone()], &inputs, t))?,
            None => true,
        };
        if done {
            done_at = Some(t);
            break;
        }
    }
    let Some(done) = done_at else {
        out.push("refine (a): no done_k holds".to_string());
        return Ok(());
    };
    let Some(end) = states.get(done) else {
        return Ok(());
    };
    for (name, m) in &p.boundary {
        if !c.holds(m, std::slice::from_ref(end))? {
            out.push(format!("refine (b): boundary {name} at clock {done}"));
        }
    }
    for m in &p.inv {
        if !c.holds(m, std::slice::from_ref(end))? {
            out.push(format!("refine (b): inv at clock {done}"));
        }
    }
    for t in 1..done {
        let Some(mid) = states.get(t) else { continue };
        let mut all = true;
        for (_, m) in &p.boundary {
            all &= c.holds(m, std::slice::from_ref(mid))?;
        }
        if all {
            out.push(format!("refine (b'): state after clock {t} is a boundary"));
        }
    }
    // (c): abs(s_c) = step_A(a, ext_c(i_1..i_c)).
    let ext = match u32::try_from(done).ok().and_then(|t| p.claim.ext.get(&t)) {
        Some(m) => j.call(m, &c.with_inputs(Vec::new(), &inputs, done))?,
        None => match inputs.first() {
            Some(i) => i.clone(),
            None => return Ok(()),
        },
    };
    let spec_next = j.call(&p.spec_m.step, &[a.clone(), ext])?;
    let impl_next = j.call(&p.claim.abs, std::slice::from_ref(end))?;
    if flat(&spec_next) != flat(&impl_next) {
        out.push(format!("refine (c): abs differs at clock {done}"));
    }
    // (d): the output of the state before clock t is what `obs t` says.
    for t in 1..=done {
        let Some(m) = u32::try_from(t).ok().and_then(|t| p.claim.obs.get(&t)) else {
            continue;
        };
        let want = j.call(m, &c.with_inputs(vec![a.clone()], &inputs, t - 1))?;
        let Some(before) = states.get(t - 1) else {
            continue;
        };
        if flat(&want) != Some(j.out(before)?) {
            out.push(format!("refine (d): out differs at clock {t}"));
        }
    }
    Ok(())
}
