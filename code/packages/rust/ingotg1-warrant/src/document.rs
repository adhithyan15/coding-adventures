//! # Reading the Warrant document: two ways to run its machine
//!
//! The document `warrant/ingotg1-lane.warrant` is run by **two engines that share nothing but
//! the parser and checker**:
//!
//! ```text
//!   lowered:      document --> per-field scalar models --warrant_bitblast::lower--> BvDomain
//!                 (what the miter checks)
//!
//!   interpreted:  document --> Evaluator (walks the syntax tree, records and all)
//!                 (the second witness that replays counterexamples)
//! ```
//!
//! ## Why the lowering needs a small resolver
//!
//! `lower` accepts only models whose parameters and result are `Bool` or `Bits<N>`; records
//! are VER04y slice 5, which is not built. The document is therefore written as one scalar
//! model per next-state field, and the record-level `step` only *wires* them:
//!
//! ```text
//!   lane_step(s, e) = LaneState(next_r0(s.r0, .., e.byte, ..), .., next_done(s.done, ..))
//!                     ^^^^^^^^^ the state record, one call per field, in field order
//! ```
//!
//! [`lower_step`] reads that shape from the syntax tree and accepts nothing else: each
//! argument of the constructor must be a call of a model whose arguments are each `s.field` or
//! `e.field`. So the wiring is taken from the document, not assumed; and the interpreter,
//! which evaluates the record model itself, would disagree with the circuit if this reading
//! were wrong (`tests/engines.rs`).

use std::collections::HashMap;

use coding_adventures_warrant_grammar::checker::{check_hardware, CheckedWarrantModule};
use coding_adventures_warrant_grammar::codegen::{CodegenLimits, EvalValue, Evaluator};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{
    parse_hardware_document, Declaration, Expression, ModelDecl, ParserLimits, WarrantFile,
};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};
use hw_proof::BvDomain;
use warrant_bitblast::{lower, LowerLimits};

use crate::backend::DomainBackend;
use crate::layout::{INPUTS, INPUT_RECORD, STATE, STATE_RECORD};

/// The committed document.
pub const DOCUMENT: &str = include_str!("../warrant/ingotg1-lane.warrant");

/// The machine's name in the document.
pub const MACHINE: &str = "LaneMachine";

/// Parse (hardware lane) and check `src`, then hand the file and the checked module to `f`.
pub fn with_document<R>(
    src: &str,
    f: impl for<'a> FnOnce(&'a WarrantFile<'a>, &CheckedWarrantModule) -> Result<R, String>,
) -> Result<R, String> {
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default())
        .map_err(|e| format!("the document is not admitted: {e:?}"))?;
    let layout = capture_layout(&doc, LayoutLimits::default())
        .map_err(|e| format!("the document has no layout: {e:?}"))?;
    let file = parse_hardware_document(&layout, &doc, ParserLimits::default())
        .map_err(|e| format!("the document does not parse: {e}"))?;
    let checked = check_hardware(&file).map_err(|e| format!("{} {e}", e.code))?;
    f(&file, &checked)
}

/// The names the machine declaration gives for `init` and `step`.
fn machine_rows<'a>(file: &WarrantFile<'a>) -> Result<(&'a str, &'a str), String> {
    let machine = file
        .declarations
        .iter()
        .find_map(|d| match d {
            Declaration::Machine(m) if m.name == MACHINE => Some(m),
            _ => None,
        })
        .ok_or_else(|| format!("the document has no machine {MACHINE}"))?;
    let row = |word: &str| {
        machine
            .rows
            .iter()
            .find(|r| r.kind.word() == word)
            .map(|r| r.name)
            .ok_or_else(|| format!("machine {MACHINE} has no `{word}` row"))
    };
    Ok((row("init")?, row("step")?))
}

fn model<'x, 'a>(file: &'x WarrantFile<'a>, name: &str) -> Result<&'x ModelDecl<'a>, String> {
    file.declarations
        .iter()
        .find_map(|d| match d {
            Declaration::Model(m) if m.name == name => Some(m),
            _ => None,
        })
        .ok_or_else(|| format!("no model {name}"))
}

/// Refuse a record that does not have exactly the fields of the bit layout, in order.
fn check_record(file: &WarrantFile<'_>, name: &str, want: &[(&str, usize)]) -> Result<(), String> {
    let record = file
        .declarations
        .iter()
        .find_map(|d| match d {
            Declaration::Record(r) if r.name == name => Some(r),
            _ => None,
        })
        .ok_or_else(|| format!("no record {name}"))?;
    let got: Vec<&str> = record.fields.iter().map(|f| f.name).collect();
    let want: Vec<&str> = want.iter().map(|f| f.0).collect();
    if got == want {
        Ok(())
    } else {
        Err(format!(
            "record {name} has fields {got:?}, expected {want:?}"
        ))
    }
}

fn strip<'x, 'a>(mut e: &'x Expression<'a>) -> &'x Expression<'a> {
    while let Expression::Grouped { inner, .. } = e {
        e = inner;
    }
    e
}

/// A call `name(args)` with a plain name and no static argument.
fn as_call<'x, 'a>(e: &'x Expression<'a>) -> Option<(&'a str, &'x [Expression<'a>])> {
    match strip(e) {
        Expression::Reference {
            name,
            widths,
            args: Some(args),
            ..
        } if widths.is_empty() && name.segments.len() == 1 => {
            Some((name.segments[0], args.as_slice()))
        }
        _ => None,
    }
}

/// Lower the call `e`, whose arguments are all `record.field` of one of `scope`'s binders.
fn lower_call<D: BvDomain>(
    d: &mut D,
    file: &WarrantFile<'_>,
    checked: &CheckedWarrantModule,
    e: &Expression<'_>,
    scope: &HashMap<(&str, &str), D::V>,
) -> Result<D::V, String> {
    let (name, args) =
        as_call(e).ok_or("the wiring of a machine row must be a call of a scalar model")?;
    let values = args
        .iter()
        .map(|a| match strip(a) {
            Expression::Reference {
                name: n,
                widths,
                args: None,
                ..
            } if widths.is_empty() && n.segments.len() == 2 => scope
                .get(&(n.segments[0], n.segments[1]))
                .cloned()
                .ok_or_else(|| format!("no field {}.{}", n.segments[0], n.segments[1])),
            _ => Err(format!("an argument of {name} is not a record field")),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let out = lower(
        &mut DomainBackend::new(d),
        file,
        checked,
        name,
        &values,
        LowerLimits::default(),
    )
    .map_err(|e| e.to_string())?;
    match d.fault() {
        Some(f) => Err(f.to_string()),
        None => Ok(out),
    }
}

/// The parameter names of a machine row's model, which must take exactly `N`.
fn binders<'a, const N: usize>(m: &ModelDecl<'a>) -> Result<[&'a str; N], String> {
    let names: Vec<&'a str> = m.params.iter().map(|p| p.name).collect();
    <[&str; N]>::try_from(names)
        .map_err(|n| format!("{} takes {} parameters, not {N}", m.name, n.len()))
}

fn bind<'a, V: Clone>(
    scope: &mut HashMap<(&'a str, &'a str), V>,
    binder: &'a str,
    fields: &[(&'a str, usize)],
    values: &[V],
) -> Result<(), String> {
    if values.len() != fields.len() {
        return Err(format!(
            "{} values for {} fields",
            values.len(),
            fields.len()
        ));
    }
    for ((f, _), v) in fields.iter().zip(values) {
        scope.insert((binder, f), v.clone());
    }
    Ok(())
}

/// The machine's `step`, lowered into the domain `d`: one value per field of the state, given
/// one value per field of the state and of the input.
pub fn lower_step<D: BvDomain>(
    d: &mut D,
    src: &str,
    state: &[D::V],
    input: &[D::V],
) -> Result<Vec<D::V>, String> {
    with_document(src, |file, checked| {
        check_record(file, STATE_RECORD, &STATE)?;
        check_record(file, INPUT_RECORD, &INPUTS)?;
        let step = model(file, machine_rows(file)?.1)?;
        let [s, e] = binders(step)?;
        let body = step.body.as_ref().ok_or("step has no body")?;
        let (ctor, fields) = as_call(body).ok_or("step must build the state record")?;
        if ctor != STATE_RECORD || fields.len() != STATE.len() {
            return Err(format!(
                "step must be {STATE_RECORD}(..) with {} fields",
                STATE.len()
            ));
        }
        let mut scope = HashMap::new();
        bind(&mut scope, s, &STATE, state)?;
        bind(&mut scope, e, &INPUTS, input)?;
        fields
            .iter()
            .map(|f| lower_call(d, file, checked, f, &scope))
            .collect()
    })
}

/// The machine's `init`, lowered: one bit, 1 where the state is initial.
pub fn lower_init<D: BvDomain>(d: &mut D, src: &str, state: &[D::V]) -> Result<D::V, String> {
    with_document(src, |file, checked| {
        check_record(file, STATE_RECORD, &STATE)?;
        let init = model(file, machine_rows(file)?.0)?;
        let [s] = binders(init)?;
        let body = init.body.as_ref().ok_or("init has no body")?;
        let mut scope = HashMap::new();
        bind(&mut scope, s, &STATE, state)?;
        lower_call(d, file, checked, body, &scope)
    })
}

// ------------------------------------------------------------- the interpreter --

fn record(name: &str, fields: &[(&str, usize)], values: &[u32]) -> EvalValue {
    EvalValue::Con {
        ty: name.to_string(),
        index: 0,
        ctor: name.to_string(),
        record: true,
        fields: fields
            .iter()
            .zip(values)
            .map(|(&(_, w), &value)| EvalValue::Bits {
                width: u32::try_from(w).unwrap_or(0),
                value,
            })
            .collect(),
    }
}

/// Evaluate model `name` of `file` on `args` with the interpreter.
fn interpret<'a>(
    file: &'a WarrantFile<'a>,
    name: &str,
    args: Vec<EvalValue>,
) -> Result<EvalValue, String> {
    let m = model(file, name)?;
    if args.len() != m.params.len() {
        return Err(format!("{name} takes {} arguments", m.params.len()));
    }
    let env: HashMap<&str, EvalValue> = m.params.iter().map(|p| p.name).zip(args).collect();
    let body = m.body.as_ref().ok_or("a model with no body")?;
    // The interpreter refuses any document with a `machine` declaration until VER04y
    // slice 4 gives machines an evaluator. The declaration only names models, and the
    // models are what is evaluated, so it is left out of the interpreter's copy.
    let mut models_only = file.clone();
    models_only
        .declarations
        .retain(|d| !matches!(d, Declaration::Machine(_)));
    let mut ev = Evaluator::new_hardware(&models_only, CodegenLimits::default());
    ev.eval(body, &env).map_err(|e| format!("{e:?}"))
}

/// The machine's `step` on plain numbers, by the interpreter: the field values of the next
/// state.
pub fn interpret_step(src: &str, state: &[u32], input: &[u32]) -> Result<Vec<u32>, String> {
    with_document(src, |file, _| {
        let (_, step) = machine_rows(file)?;
        let out = interpret(
            file,
            step,
            vec![
                record(STATE_RECORD, &STATE, state),
                record(INPUT_RECORD, &INPUTS, input),
            ],
        )?;
        field_values(out)
    })
}

/// The numbers in a state record the interpreter returned.
fn field_values(out: EvalValue) -> Result<Vec<u32>, String> {
    let EvalValue::Con { fields, .. } = out else {
        return Err("step did not return a record".to_string());
    };
    fields
        .iter()
        .map(|f| match f {
            EvalValue::Bits { value, .. } => Ok(*value),
            other => Err(format!("a state field is not Bits: {other:?}")),
        })
        .collect()
}

/// The machine's `init` on plain numbers, by the interpreter.
pub fn interpret_init(src: &str, state: &[u32]) -> Result<bool, String> {
    with_document(src, |file, _| {
        let (init, _) = machine_rows(file)?;
        let out = interpret(file, init, vec![record(STATE_RECORD, &STATE, state)])?;
        out.as_bool().ok_or_else(|| "init is not Bool".to_string())
    })
}

// The checker already refuses every document that would reach these arms through the public
// functions. They stay (a reader must not panic on a tree it was not checked against) and are
// exercised here on parsed, unchecked documents.
#[cfg(test)]
mod tests {
    use super::*;

    fn parsed<R>(src: &str, f: impl for<'a> FnOnce(&'a WarrantFile<'a>) -> R) -> R {
        let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        f(&parse_hardware_document(&layout, &doc, ParserLimits::default()).unwrap())
    }

    const HEAD: &str = "warrant t v1 profile machine\n";

    #[test]
    fn missing_declarations_are_named() {
        let empty = format!("{HEAD}  model m(x: Bits<1>) -> Bits<1> = x\n");
        parsed(&empty, |f| {
            assert!(model(f, "nope").unwrap_err().contains("no model"));
            assert!(check_record(f, "Nope", &STATE)
                .unwrap_err()
                .contains("no record"));
            assert!(machine_rows(f).unwrap_err().contains("no machine"));
            assert!(interpret(f, "m", Vec::new())
                .unwrap_err()
                .contains("takes 1 arguments"));
        });
        let half = format!("{HEAD}  machine LaneMachine:\n    init a\n");
        parsed(&half, |f| {
            assert!(machine_rows(f).unwrap_err().contains("no `step` row"));
        });
    }

    #[test]
    fn a_wiring_argument_that_names_no_field_is_refused() {
        let src = format!("{HEAD}  model m(x: Bits<1>) -> Bits<1> = m(s.nope)\n");
        parsed(&src, |f| {
            let body = model(f, "m").unwrap().body.as_ref().unwrap();
            let mut d = hw_proof::Concrete::new();
            let scope = HashMap::new();
            // the checked module of another, valid document: the arm is reached first
            let got = with_document(DOCUMENT, |_, checked| {
                lower_call(&mut d, f, checked, body, &scope)
            });
            assert!(got.unwrap_err().contains("no field s.nope"));
        });
    }

    #[test]
    fn a_wiring_that_is_not_a_call_is_refused() {
        parsed(DOCUMENT, |f| {
            let body = model(f, "m_eff").unwrap().body.as_ref().unwrap();
            let mut d = hw_proof::Concrete::new();
            let got = with_document(DOCUMENT, |_, checked| {
                lower_call(&mut d, f, checked, body, &HashMap::new())
            });
            assert!(got.unwrap_err().contains("call of a scalar model"));
        });
    }

    #[test]
    fn only_a_record_of_bits_is_a_state() {
        assert!(field_values(EvalValue::Bool(true))
            .unwrap_err()
            .contains("record"));
        let mixed = EvalValue::Con {
            ty: STATE_RECORD.to_string(),
            index: 0,
            ctor: STATE_RECORD.to_string(),
            record: true,
            fields: vec![EvalValue::Bool(false)],
        };
        assert!(field_values(mixed).unwrap_err().contains("not Bits"));
    }

    #[test]
    fn a_row_model_with_the_wrong_number_of_parameters_is_refused() {
        parsed(DOCUMENT, |f| {
            let got = binders::<2>(model(f, "lane_init").unwrap());
            assert!(got.unwrap_err().contains("takes 1 parameters, not 2"));
        });
    }

    #[test]
    fn a_document_with_no_layout_is_refused() {
        let tabbed = "warrant t v1 profile machine\n\tmodel m(x: Bool) -> Bool = x\n";
        let got = with_document(tabbed, |_, _| Ok(()));
        assert!(got.is_err());
    }

    #[test]
    fn bind_refuses_the_wrong_number_of_values() {
        let mut scope: HashMap<(&str, &str), u8> = HashMap::new();
        assert!(bind(&mut scope, "s", &STATE, &[1]).is_err());
    }
}
