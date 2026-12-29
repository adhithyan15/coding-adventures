//! # The second engine: the Warrant evaluator
//!
//! A SAT model is believed only if the evaluator, which shares no code with the bit-blaster,
//! agrees (VER04y 7.3). This is hw-proof's [`Replay`] over the evaluator: it decodes flat bits
//! into values, runs the machine, and flattens what comes back.

use crate::prepare::Prepared;
use crate::value::{encode, flat};
use coding_adventures_warrant_grammar::codegen::{CodegenLimits, EvalValue, Evaluator};
use coding_adventures_warrant_grammar::parser::{Expression, QualifiedName};
use hw_proof::{ClockRun, Failure, Replay};
use std::cell::RefCell;
use std::collections::HashMap;

/// Parameter names for a model call: a model here takes at most a state and eight inputs.
const NAMES: [&str; 9] = ["a0", "a1", "a2", "a3", "a4", "a5", "a6", "a7", "a8"];

/// The expression `n(args)`, or the name `n`.
fn reference<'f>(n: &'f str, args: Option<Vec<Expression<'f>>>) -> Expression<'f> {
    let segments = vec![n];
    let name = QualifiedName {
        segments,
        span: (0, 0),
    };
    let (widths, span) = (Vec::new(), (0, 0));
    Expression::Reference {
        name,
        widths,
        args,
        span,
    }
}

/// The evaluator over the document of a claim.
pub struct Judge<'p, 'a, 'f> {
    p: &'p Prepared<'a, 'f>,
    eval: RefCell<Evaluator<'f>>,
}

fn broken(what: impl std::fmt::Display) -> Failure {
    Failure::Internal(format!("the evaluator cannot replay: {what}"))
}

impl<'p, 'a: 'f, 'f> Judge<'p, 'a, 'f> {
    /// An evaluator for `p`.
    pub fn new(p: &'p Prepared<'a, 'f>) -> Judge<'p, 'a, 'f> {
        Judge {
            p,
            eval: RefCell::new(
                Evaluator::new_hardware(p.file, CodegenLimits::default())
                    .with_machine_limits(p.machine),
            ),
        }
    }

    /// The result of model `name` on `args` (a state and at most eight inputs,
    /// since `K` is at most 8).
    pub fn call(&self, name: &str, args: &[EvalValue]) -> Result<EvalValue, Failure> {
        let env: HashMap<&str, EvalValue> = NAMES.into_iter().zip(args.iter().cloned()).collect();
        let models = &self.p.checked.models;
        let Some((model, _)) = models.get_key_value(name) else {
            return Err(broken(format!("there is no model {name}")));
        };
        let params = NAMES.into_iter().take(args.len());
        let params = params.map(|n| reference(n, None)).collect();
        let call = reference(model, Some(params));
        let mut eval = self.eval.borrow_mut();
        eval.reset_work();
        eval.eval(&call, &env).map_err(broken)
    }

    /// The implementation state whose flat bits are `s`.
    pub fn state(&self, s: &[bool]) -> Result<EvalValue, Failure> {
        let m = self.p.impl_m;
        let mut bits = s;
        encode(&m.records, &m.state, &mut bits)
            .filter(|_| bits.is_empty())
            .ok_or_else(|| broken("a state of the wrong shape"))
    }

    /// The implementation input whose flat bits are `i`.
    pub fn input(&self, i: &[bool]) -> Result<EvalValue, Failure> {
        let m = self.p.impl_m;
        let mut bits = i;
        encode(&m.records, &m.inputs, &mut bits)
            .filter(|_| bits.is_empty())
            .ok_or_else(|| broken("an input of the wrong shape"))
    }

    /// The states after each clock from `s`.
    pub fn states(&self, s: &EvalValue, is: &[EvalValue]) -> Result<Vec<EvalValue>, Failure> {
        self.eval
            .borrow_mut()
            .run_machine(&self.p.impl_m.name, s, is)
            .map_err(broken)
    }

    /// `out(s)` as flat bits (empty for a machine with no `out`).
    pub fn out(&self, s: &EvalValue) -> Result<Vec<bool>, Failure> {
        // A value that is not bits flattens to nothing, which the driver refuses as an
        // answer of the wrong shape.
        match &self.p.impl_m.out_model {
            Some(m) => Ok(flat(&self.call(m, std::slice::from_ref(s))?).unwrap_or_default()),
            None => Ok(Vec::new()),
        }
    }
}

impl Replay for Judge<'_, '_, '_> {
    fn run(&self, s: &[bool], is: &[Vec<bool>]) -> Result<ClockRun, Failure> {
        let start = self.state(s)?;
        let inputs = is
            .iter()
            .map(|i| self.input(i))
            .collect::<Result<Vec<_>, _>>()?;
        let states = self.states(&start, &inputs)?;
        // The output of clock t is read off the state BEFORE that clock's edge.
        let mut outs = Vec::with_capacity(is.len());
        for before in std::iter::once(&start).chain(&states).take(is.len()) {
            outs.push(self.out(before)?);
        }
        let states = states.iter().map(|v| flat(v).unwrap_or_default()).collect();
        Ok((states, outs))
    }

    fn init(&self, s: &[bool]) -> Result<bool, Failure> {
        let v = self.state(s)?;
        self.eval
            .borrow_mut()
            .machine_init_holds(&self.p.impl_m.name, &v)
            .map_err(broken)
    }

    fn name(&self) -> &str {
        "the Warrant evaluator"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::DischargeLimits;
    use crate::load::with_document;
    use crate::prepare::with_prepared;

    #[test]
    fn a_value_of_the_wrong_shape_or_an_unknown_model_is_an_error_not_a_guess() {
        let source = include_str!(
            "../../../../specs/fixtures/warrant-profile-machine-check-v1/pos-refines-two-clock.warrant"
        );
        let limits = DischargeLimits::default();
        with_document(source.as_bytes(), |file, checked| {
            with_prepared(file, checked, "acc_two_clock", &limits, |p| {
                let j = Judge::new(p);
                assert_eq!(j.name(), "the Warrant evaluator");
                // 11 state bits and 5 input bits, no more and no fewer.
                assert!(j.state(&[false; 11]).is_ok());
                assert!(j.state(&[false; 10]).is_err());
                assert!(j.state(&[false; 12]).is_err());
                assert!(j.input(&[false; 4]).is_err());
                assert!(j.run(&[false; 11], &[vec![false; 5]]).is_ok());
                assert!(j.run(&[false; 11], &[vec![false; 6]]).is_err());
                assert!(j.init(&[false; 3]).is_err());
                assert!(j.call("nope", &[]).is_err());
                assert!(j.call("acc_init", &[]).is_err());
                let bad = EvalValue::Bool(true);
                assert!(j.states(&bad, std::slice::from_ref(&bad)).is_err());
                Ok(())
            })
        })
        .unwrap()
        .unwrap();
    }
}
