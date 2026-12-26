//! # `replay`: a counterexample, run without the solver or the AIG
//!
//! A SAT model is only believed after two independent interpreters, neither of which saw the
//! circuits, disagree on it: the **Warrant evaluator** running `isa_step` on real records, and
//! the **Rust model** in `hw_proof::Concrete`. If they agree on a "counterexample", the
//! encoding is wrong, and that is reported as a fault of this program.
//!
//! The same two functions, over chosen cases, are the `tested` cross-check of the reader.

use crate::doc::{models_only, with_doc};
use crate::miter::WIDTH;
use crate::Error;
use coding_adventures_warrant_grammar::codegen::{CodegenLimits, EvalValue, Evaluator};
use coding_adventures_warrant_grammar::parser::{Expression, QualifiedName, WarrantFile};
use cpu_lockstep::ArchState;
use ingot4_isa::concrete::{fetch_addresses_scalar, step_one, Case};
use ingot4_isa::state::{field_widths, FIELD_NAMES};
use ingot4_isa::{Defect, Isa};
use std::collections::HashMap;

/// The compared outputs of one side, by name.
pub type Observed = Vec<(String, u32)>;

/// Turn a decoded SAT model (every input group by name) into a case.
pub fn case_of(values: &[(String, u32)]) -> Result<Case, Error> {
    let get = |name: &str| {
        values
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| *v)
            .ok_or_else(|| Error::Encode(format!("the model has no `{name}`")))
    };
    let mut regs = [0u8; 16];
    for (i, r) in regs.iter_mut().enumerate() {
        *r = get(&format!("r{i}"))? as u8;
    }
    let mut stack = [0u16; 3];
    for (i, s) in stack.iter_mut().enumerate() {
        *s = get(&format!("stack{i}"))? as u16;
    }
    Ok(Case {
        state: ArchState {
            pc: get("pc")? as u16,
            acc: get("acc")? as u8,
            carry: get("cy")? == 1,
            regs,
            stack,
            stack_ptr: get("sp")? as u8,
            halted: get("halted")? == 1,
        },
        byte0: get("byte0")? as u8,
        byte1: get("byte1")? as u8,
        test: get("test")? == 1,
    })
}

/// The 24 state values of an `ArchState`, in field order.
fn state_values(s: &ArchState) -> Vec<u32> {
    let mut v = vec![u32::from(s.pc), u32::from(s.acc), u32::from(s.carry)];
    v.extend(s.regs.iter().map(|&r| u32::from(r)));
    v.extend(s.stack.iter().map(|&a| u32::from(a)));
    v.extend([u32::from(s.stack_ptr), u32::from(s.halted)]);
    v
}

/// What the Rust model does on `case`.
pub fn rust(case: &Case, defect: Option<Defect>) -> Result<Observed, Error> {
    let enc = |e: ingot4_isa::IsaError| Error::Encode(format!("{e}"));
    let isa = Isa::new(WIDTH).map_err(enc)?;
    let o = step_one(&isa, case, defect).map_err(enc)?;
    let (_, fetch2) = fetch_addresses_scalar(&isa, &case.state).map_err(enc)?;
    let mut out: Observed = FIELD_NAMES
        .iter()
        .map(|n| n.to_string())
        .zip(state_values(&o.next))
        .collect();
    out.extend([
        ("consumed".to_string(), u32::from(o.consumed)),
        ("clocks".to_string(), u32::from(o.clocks)),
        ("done_1".to_string(), u32::from(o.clocks != 2)),
        ("fetch2".to_string(), u32::from(fetch2)),
    ]);
    Ok(out)
}

fn value(v: u32, width: usize, boolean: bool) -> EvalValue {
    if boolean {
        EvalValue::Bool(v == 1)
    } else {
        EvalValue::Bits {
            width: width as u32,
            value: v,
        }
    }
}

fn record(ty: &str, fields: Vec<EvalValue>) -> EvalValue {
    EvalValue::Con {
        ty: ty.to_string(),
        index: 0,
        ctor: ty.to_string(),
        record: true,
        fields,
    }
}

fn number(v: &EvalValue) -> Result<u32, Error> {
    match v {
        EvalValue::Bool(b) => Ok(u32::from(*b)),
        EvalValue::Bits { value, .. } => Ok(*value),
        other => Err(Error::Encode(format!("not a hardware value: {other:?}"))),
    }
}

/// Call `model` on `args` in the Warrant evaluator.
fn call<'a>(
    file: &'a WarrantFile<'a>,
    model: &'a str,
    args: Vec<EvalValue>,
) -> Result<EvalValue, Error> {
    const NAMES: [&str; 2] = ["a0", "a1"];
    if args.len() > NAMES.len() {
        return Err(Error::Encode("too many arguments".into()));
    }
    let name = |n: &'a str| QualifiedName {
        segments: vec![n],
        span: (0, 0),
    };
    let refs = NAMES[..args.len()]
        .iter()
        .map(|&n| Expression::Reference {
            name: name(n),
            widths: Vec::new(),
            args: None,
            span: (0, 0),
        })
        .collect();
    let env: HashMap<&'a str, EvalValue> = NAMES.iter().copied().zip(args).collect();
    let expr = Expression::Reference {
        name: name(model),
        widths: Vec::new(),
        args: Some(refs),
        span: (0, 0),
    };
    Evaluator::new_hardware(
        file,
        CodegenLimits {
            max_depth: 64,
            max_work: 1_000_000,
            max_value_bytes: 1 << 16,
        },
    )
    .eval(&expr, &env)
    .map_err(|e| Error::Encode(format!("evaluator: {e:?}")))
}

/// What the Warrant models of `source` do on each case.
pub fn warrant(source: &str, cases: &[Case]) -> Result<Vec<Observed>, Error> {
    let text = models_only(source)?;
    with_doc(text, |file, _| {
        let widths = field_widths(WIDTH);
        cases
            .iter()
            .map(|case| {
                let s = &case.state;
                let fields = FIELD_NAMES
                    .iter()
                    .zip(state_values(s))
                    .zip(widths)
                    .map(|((n, v), w)| value(v, w, *n == "cy" || *n == "halted"))
                    .collect();
                let input = vec![
                    value(u32::from(case.byte0), 8, false),
                    value(u32::from(case.byte1), 8, false),
                    value(u32::from(case.test), 1, true),
                ];
                let next = call(
                    file,
                    "isa_step",
                    vec![record("IsaState", fields), record("IsaIn", input)],
                )?;
                let EvalValue::Con { fields, .. } = next else {
                    return Err(Error::Encode("isa_step did not return a record".into()));
                };
                let mut out = Vec::with_capacity(FIELD_NAMES.len() + 4);
                for (n, v) in FIELD_NAMES.iter().zip(&fields) {
                    out.push((n.to_string(), number(v)?));
                }
                let halted = EvalValue::Bool(s.halted);
                let byte0 = value(u32::from(case.byte0), 8, false);
                let pc = value(u32::from(s.pc), WIDTH, false);
                for (name, model, second) in [
                    ("consumed", "isa_consumed", &byte0),
                    ("clocks", "isa_clocks", &byte0),
                    ("done_1", "isa_done1", &byte0),
                    ("fetch2", "isa_fetch2", &pc),
                ] {
                    let v = call(file, model, vec![halted.clone(), second.clone()])?;
                    out.push((name.to_string(), number(&v)?));
                }
                Ok(out)
            })
            .collect()
    })
}

/// The names on which the two observations differ.
pub fn differences(a: &Observed, b: &Observed) -> Vec<String> {
    a.iter()
        .zip(b)
        .filter(|(x, y)| x != y)
        .map(|(x, _)| x.0.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_with_a_missing_input_is_refused() {
        assert!(case_of(&[]).is_err());
        assert!(number(&EvalValue::Nat(1)).is_err());
    }

    #[test]
    fn a_call_with_more_arguments_than_any_model_here_is_refused() {
        with_doc(models_only(crate::doc::SOURCE).unwrap(), |file, _| {
            let args = vec![EvalValue::Bool(true); 3];
            assert!(call(file, "isa_step", args).is_err());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn a_document_without_the_models_cannot_be_evaluated() {
        let case = Case {
            state: ArchState::default(),
            byte0: 0,
            byte1: 0,
            test: false,
        };
        assert!(warrant("warrant t v1 profile machine\n  machine M:\n", &[case]).is_err());
    }
}
