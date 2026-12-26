//! # `wiring`: reading the one record-typed model, `isa_step`
//!
//! `warrant-bitblast` lowers models over `Bool` and `Bits<N>` only; records are VER04y slice 5,
//! which is not on main. So the document keeps every rule in scalar models (which the
//! bit-blaster lowers) and keeps the record in **one** model, `isa_step`, that may contain
//! nothing but wiring. This module reads that model. It accepts exactly:
//!
//! ```text
//!   step  ::= StateRecord(e1, ..., en)          one argument per state field, in order
//!   e     ::= param.field                        a projection of the state or the input
//!           | model(e, ..., e)                   a call, lowered by warrant-bitblast
//!           | bits<N>(k)                         a constant
//!           | (e)
//! ```
//!
//! Anything else (an `if`, an operator, a nested record) is refused, so the reader cannot
//! quietly give a construct a meaning of its own. What it does interpret, projection and
//! positional construction, is the meaning VER04j section 4 gives them; `replay` runs the
//! same model in the Warrant evaluator as the second witness.

use crate::Error;
use coding_adventures_warrant_grammar::checker::CheckedWarrantModule;
use coding_adventures_warrant_grammar::parser::{
    Declaration, Expression, Literal, ModelDecl, WarrantFile, Width,
};
use warrant_bitblast::{lower, Backend, LowerLimits};

/// The fields of one record value: names in declaration order, each with its bits.
pub type Fields<V> = Vec<(String, V)>;

fn refuse<T>(what: impl Into<String>) -> Result<T, Error> {
    Err(Error::Document(format!("step wiring: {}", what.into())))
}

/// Find a model with a body.
pub fn model<'x, 'a>(file: &'x WarrantFile<'a>, name: &str) -> Option<&'x ModelDecl<'a>> {
    file.declarations.iter().find_map(|d| match d {
        Declaration::Model(m) if m.name == name && m.body.is_some() => Some(m),
        _ => None,
    })
}

struct Reader<'x, 'a, B: Backend> {
    b: &'x mut B,
    file: &'x WarrantFile<'a>,
    checked: &'x CheckedWarrantModule,
    /// Parameter name to the record it is bound to.
    params: Vec<(&'a str, &'x Fields<B::V>)>,
}

impl<'x, 'a, B: Backend> Reader<'x, 'a, B> {
    /// The recursion is bounded by the parser, which refuses a deeply nested expression.
    fn value(&mut self, e: &Expression<'a>) -> Result<B::V, Error> {
        match e {
            Expression::Grouped { inner, .. } => self.value(inner),
            Expression::Reference {
                name, widths, args, ..
            } => match (name.segments.as_slice(), args) {
                ([param, field], None) if widths.is_empty() => {
                    let found = self
                        .params
                        .iter()
                        .find(|(p, _)| p == param)
                        .and_then(|(_, fs)| fs.iter().find(|(n, _)| n == field));
                    match found {
                        Some((_, v)) => Ok(v.clone()),
                        None => refuse(format!("unknown projection {param}.{field}")),
                    }
                }
                (["bits"], Some(args)) => self.constant(widths, args),
                ([callee], Some(args)) if widths.is_empty() => {
                    if model(self.file, callee).is_none() {
                        return refuse(format!("`{callee}` is not a model"));
                    }
                    let mut values = Vec::with_capacity(args.len());
                    for a in args {
                        values.push(self.value(a)?);
                    }
                    lower(
                        self.b,
                        self.file,
                        self.checked,
                        callee,
                        &values,
                        LowerLimits::default(),
                    )
                    .map_err(|e| Error::Encode(format!("{e}")))
                }
                _ => refuse("only projections, model calls and bits<N>(k) are wiring"),
            },
            _ => refuse("not a wiring expression"),
        }
    }

    fn constant(&mut self, widths: &[Width<'a>], args: &[Expression<'a>]) -> Result<B::V, Error> {
        match (widths, args) {
            (
                [Width::Literal(n @ 1..=16)],
                [Expression::Literal {
                    lit: Literal::Int(k),
                    ..
                }],
            ) if u128::from(*k) < (1u128 << n) => {
                // Both fit in u32: n <= 16 and k < 2^n.
                Ok(self.b.constant(*n as u32, *k as u32))
            }
            _ => refuse("a constant is bits<N>(k) with 1 <= N <= 16 and k < 2^N"),
        }
    }
}

/// Lower the step model of `machine` on the given state and input records.
///
/// `state` must name the machine's state fields in its flat layout order; the result is the
/// next value of each, under the same names.
pub fn lower_step<B: Backend>(
    b: &mut B,
    file: &WarrantFile<'_>,
    checked: &CheckedWarrantModule,
    machine: &str,
    state: &Fields<B::V>,
    input: &Fields<B::V>,
) -> Result<Fields<B::V>, Error> {
    let Some(m) = checked.machines.get(machine) else {
        return refuse(format!("no machine `{machine}`"));
    };
    // The records the caller built must be the ones the checker laid out, leaf by leaf.
    for (what, given, layout) in [
        ("state", state, &m.state_layout),
        ("inputs", input, &m.input_layout),
    ] {
        let same = given.len() == layout.len()
            && given
                .iter()
                .zip(layout)
                .all(|((n, v), leaf)| *n == leaf.path && b.width(v) == leaf.width);
        if !same {
            return refuse(format!("the {what} record is not the machine's {what}"));
        }
    }
    let Some(decl) = model(file, &m.step) else {
        return refuse("the step model has no body");
    };
    let [s, e] = decl.params.as_slice() else {
        return refuse("the step model takes (state, inputs)");
    };
    let mut body = decl.body.as_ref();
    while let Some(Expression::Grouped { inner, .. }) = body {
        body = Some(inner);
    }
    let Some(Expression::Reference {
        name,
        widths,
        args: Some(args),
        ..
    }) = body
    else {
        return refuse("the body must construct the state record");
    };
    let constructs = name.segments.len() == 1
        && file.declarations.iter().any(|d| {
            matches!(d, Declaration::Record(r)
                if r.name == name.segments[0]
                    && r.fields.iter().map(|f| f.name).eq(state.iter().map(|(n, _)| n.as_str())))
        });
    if !constructs || !widths.is_empty() || args.len() != state.len() {
        return refuse("the body must construct the state record, one argument per field");
    }
    let mut reader = Reader {
        b,
        file,
        checked,
        params: vec![(s.name, state), (e.name, input)],
    };
    let mut next = Vec::with_capacity(state.len());
    for (arg, (field, old)) in args.iter().zip(state) {
        let v = reader.value(arg)?;
        if reader.b.width(&v) != reader.b.width(old) {
            return refuse(format!("field {field} got a value of another width"));
        }
        next.push((field.clone(), v));
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::with_doc;
    use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
    use coding_adventures_warrant_grammar::parser::{parse_hardware_document, ParserLimits};
    use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};
    use warrant_bitblast::AigBackend;

    fn doc(step: &str) -> String {
        format!(
            "warrant t v1 profile machine\n  \
             record S(a: Bits<2>, b: Bits<2>)\n  \
             record I(x: Bits<2>)\n  \
             model inc(v: Bits<2>) -> Bits<2> = v + bits<2>(1)\n  \
             model stp(s: S, e: I) -> S = {step}\n  \
             model ini(s: S) -> Bool = true\n  \
             machine M:\n    state S\n    inputs I\n    init ini\n    step stp\n"
        )
    }

    fn run(step: &str, names: [&str; 2], machine: &str) -> Result<usize, Error> {
        with_doc(&doc(step), |file, checked| {
            let mut b = AigBackend::new(1 << 10);
            let state: Fields<_> = names.iter().map(|n| (n.to_string(), b.input(2))).collect();
            let input = vec![("x".to_string(), b.input(2))];
            lower_step(&mut b, file, checked, machine, &state, &input).map(|n| n.len())
        })
    }

    #[test]
    fn wiring_is_accepted() {
        let n = run("(S((inc(s.a)), bits<2>(3)))", ["a", "b"], "M");
        assert_eq!(n.unwrap(), 2);
        assert_eq!(run("S(e.x, s.a)", ["a", "b"], "M").unwrap(), 2);
    }

    #[test]
    fn everything_else_is_refused() {
        for step in [
            "s",
            "if true then s else s",
            "S(s.a + s.b, s.b)",
            "S(if true then s.a else s.b, s.b)",
        ] {
            assert!(
                matches!(run(step, ["a", "b"], "M"), Err(Error::Document(_))),
                "{step}"
            );
        }
        assert!(run("S(s.a, s.b)", ["b", "a"], "M").is_err());
        assert!(run("S(s.a, s.b)", ["a", "b"], "N").is_err());
    }

    #[test]
    fn each_refusal_names_what_it_saw() {
        for (step, why) in [
            ("S(s.a, bit_not(s.b))", "is not a model"),
            ("S(s.a, bits<2>(s.b))", "a constant is"),
            ("S(s.a, s.b == s.b)", "not a wiring expression"),
            ("S(s.a, inc(s.b == s.b))", "not a wiring expression"),
        ] {
            let e = run(step, ["a", "b"], "M");
            // Some of these the checker refuses first; either way there is no circuit.
            let text = e.expect_err(step).to_string();
            assert!(text.contains(why) || text.contains("W0"), "{step}: {text}");
        }
    }

    /// The caller's records must be the machine's, leaf by leaf.
    #[test]
    fn records_of_another_shape_are_refused() {
        with_doc(&doc("S(s.a, s.b)"), |file, checked| {
            let mut b = AigBackend::new(1 << 10);
            let good = vec![("a".to_string(), b.input(2)), ("b".to_string(), b.input(2))];
            let wide = vec![("x".to_string(), b.input(3))];
            let e = lower_step(&mut b, file, checked, "M", &good, &wide).unwrap_err();
            assert!(e.to_string().contains("inputs record"), "{e}");
            Ok(())
        })
        .unwrap();
    }

    /// Parse `source` without checking it.
    fn parsed<T>(source: &str, f: impl FnOnce(&WarrantFile<'_>) -> T) -> T {
        let doc = SourceDocument::admit(source.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let file = parse_hardware_document(&layout, &doc, ParserLimits::default())
            .unwrap_or_else(|e| panic!("{e:?} in {source}"));
        f(&file)
    }

    /// The reader given a document the checker never saw, beside the checked module of a good
    /// one: the forms the checker would refuse are refused by the reader on its own, so it
    /// does not depend on the order in which the two run.
    #[test]
    fn the_reader_refuses_on_its_own() {
        let cases = [
            ("S(s.z, s.b)", "unknown projection s.z"),
            ("S(s.a, nope(s.b))", "`nope` is not a model"),
            ("S(s.a, bits<2>(4))", "a constant is"),
            ("S(s.a, s.a + s.b)", "not a wiring expression"),
            ("S(s.a, t)", "only projections"),
            ("S(s.a, bits<1>(0))", "another width"),
            ("S(s.a)", "one argument per field"),
            ("s.a", "must construct"),
        ];
        with_doc(&doc("S(s.a, s.b)"), |_, checked| {
            let mut bad: Vec<(String, &str)> =
                cases.iter().map(|(s, why)| (doc(s), *why)).collect();
            let good = doc("S(s.a, s.b)");
            let one = good.replace("model stp(s: S, e: I) -> S =", "model stp(s: S) -> S =");
            bad.push((one, "takes (state, inputs)"));
            let gone = good.replace("model stp(", "model other(");
            bad.push((gone, "no body"));
            // A call to a model the checker has no signature for fails in the lowering.
            let stray = doc("S(s.a, extra(s.b))").replace(
                "  model stp",
                "  model extra(v: Bits<2>) -> Bits<2> = v\n  model stp",
            );
            bad.push((stray, "extra"));
            for (text, why) in &bad {
                parsed(text, |file| {
                    let mut b = AigBackend::new(1 << 10);
                    let state = vec![("a".to_string(), b.input(2)), ("b".to_string(), b.input(2))];
                    let input = vec![("x".to_string(), b.input(2))];
                    let e = lower_step(&mut b, file, checked, "M", &state, &input).unwrap_err();
                    assert!(e.to_string().contains(why), "{why}: {e}");
                });
            }
            Ok(())
        })
        .unwrap();
    }
}
