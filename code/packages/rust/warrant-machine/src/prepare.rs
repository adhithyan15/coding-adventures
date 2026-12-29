//! # A claim with every default written out
//!
//! The checker leaves some rows of a `refines` claim out (VER04y 5.4). Before anything is
//! lowered they are materialised here:
//!
//! | row left out | meaning |
//! |---|---|
//! | `inv` | the implementation machine's own `inv`; `True` (no invariant) if it has none |
//! | `boundary` | `True` |
//! | `done 1` (one-clock claim) | `true` |
//! | `ext 1` (one-clock claim) | the identity |
//!
//! `boundary` and `inv` are also split into **conjuncts** (the top-level `and` operands of the
//! model body, VER04y 7.4), each made into a model of its own in a copy of the document, so
//! that each can be controlled on its own. The copy is checked like any document.

use crate::diag::Diagnostic;
use crate::limits::DischargeLimits;
use coding_adventures_sha256::sha256_hex;
use coding_adventures_warrant_grammar::checker::{
    check_hardware_with_machine_limits, CheckedMachine, CheckedRefines, CheckedWarrantModule,
    CheckerLimits, FlatLeaf, MachineLimits,
};
use coding_adventures_warrant_grammar::parser::{
    BinaryOp, Declaration, Expression, ModelDecl, WarrantFile,
};
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// Everything one claim needs.
pub struct Prepared<'a, 'f> {
    /// The document, plus one model per `boundary` and `inv` conjunct.
    pub file: &'f WarrantFile<'a>,
    /// Its check.
    pub checked: &'f CheckedWarrantModule,
    /// The claim.
    pub claim: &'f CheckedRefines,
    /// The implementation machine.
    pub impl_m: &'f CheckedMachine,
    /// The specification machine.
    pub spec_m: &'f CheckedMachine,
    /// The models of the `boundary` conjuncts, with their printed names.
    pub boundary: Vec<(String, &'f str)>,
    /// The models of the `inv` conjuncts.
    pub inv: Vec<&'f str>,
    /// The checker's limits the document was admitted under.
    pub machine: MachineLimits,
}

/// The top-level `and` operands of `e`, left to right.
fn conjuncts<'e, 'a>(e: &'e Expression<'a>, out: &mut Vec<&'e Expression<'a>>) {
    match e {
        Expression::Grouped { inner, .. } => conjuncts(inner, out),
        Expression::Binary {
            op, left, right, ..
        } if *op == BinaryOp::And => {
            conjuncts(left, out);
            conjuncts(right, out);
        }
        other => out.push(other),
    }
}

fn models<'f, 'a>(file: &'f WarrantFile<'a>) -> BTreeMap<&'a str, &'f ModelDecl<'a>> {
    file.declarations
        .iter()
        .filter_map(|d| match d {
            Declaration::Model(m) => Some((m.name, m)),
            _ => None,
        })
        .collect()
}

/// The models reached from `root` (itself included).
fn reached<'a>(all: &BTreeMap<&'a str, &ModelDecl<'a>>, root: &str) -> BTreeSet<String> {
    let names: HashSet<&str> = all.keys().copied().collect();
    let mut seen = BTreeSet::new();
    let mut todo = vec![root.to_string()];
    while let Some(n) = todo.pop() {
        if !seen.insert(n.clone()) {
            continue;
        }
        if let Some(body) = all.get(n.as_str()).and_then(|m| m.body.as_ref()) {
            let mut out = BTreeSet::new();
            body.mentioned_names(&names, &mut out);
            todo.extend(out);
        }
    }
    seen
}

/// The names of the models both machines' `step` call (VER04y 7.1 `shared`), sorted.
pub fn shared_models(file: &WarrantFile<'_>, a: &str, b: &str) -> Vec<String> {
    let all = models(file);
    reached(&all, a)
        .intersection(&reached(&all, b))
        .cloned()
        .collect()
}

/// SHA-256 over the sorted `(machine, port, path, width, offset)` of both layouts.
pub fn layout_digest(machines: [&CheckedMachine; 2]) -> String {
    let mut lines = BTreeSet::new();
    for (side, m) in ["impl", "spec"].into_iter().zip(machines) {
        for (port, layout) in [
            ("state", &m.state_layout),
            ("inputs", &m.input_layout),
            ("out", &m.out_layout),
        ] {
            for FlatLeaf {
                path,
                width,
                offset,
            } in layout
            {
                lines.insert(format!("{side} {port} {path} {width} {offset}\n"));
            }
        }
    }
    sha256_hex(lines.into_iter().collect::<String>().as_bytes())
}

/// The bits of a layout.
pub fn bits_of(layout: &[FlatLeaf]) -> u64 {
    layout.iter().map(|l| u64::from(l.width)).sum()
}

/// Refuse a claim whose sizes are over the budgets, before anything is lowered.
///
/// `warrant_bitblast::lower_flat` has no input-bit limit of its own (VER04y 3.6 "As built"),
/// so the profile's limit is applied here, to each machine's `step`.
fn check_sizes(
    impl_m: &CheckedMachine,
    spec_m: &CheckedMachine,
    steps: u32,
    limits: &DischargeLimits,
) -> Result<(), Diagnostic> {
    let limit = u64::from(
        limits
            .blast
            .input_bit_limit(coding_adventures_warrant_grammar::parser::Profile::Machine),
    );
    for m in [impl_m, spec_m] {
        let bits = bits_of(&m.state_layout) + bits_of(&m.input_layout);
        if bits > limit {
            return Err(Diagnostic::new(
                "W0813",
                format!(
                    "input bits: one step of machine `{}` has {bits} state and input bits, over the limit {limit}",
                    m.name
                ),
            ));
        }
    }
    let free = bits_of(&impl_m.state_layout) + u64::from(steps) * bits_of(&impl_m.input_layout);
    if free > limits.max_free_bits {
        return Err(Diagnostic::new(
            "W0813",
            format!(
                "input bits: the refine obligation has {free} free bits (state + {steps} x inputs), over the limit {}",
                limits.max_free_bits
            ),
        ));
    }
    Ok(())
}

const RESERVED: &str =
    "a document model has a reserved conjunct name (`__boundary_conjunct`, `__inv_conjunct`)";

/// Materialise `claim` of `checked` and run `f` on it.
pub fn with_prepared<R>(
    file: &WarrantFile<'_>,
    checked: &CheckedWarrantModule,
    claim: &str,
    limits: &DischargeLimits,
    f: impl FnOnce(&Prepared<'_, '_>) -> Result<R, Diagnostic>,
) -> Result<R, Diagnostic> {
    let engine = |what: &str| Diagnostic::new("W0821", format!("the engine cannot run: {what}"));
    let Some(claim) = checked.refinements.get(claim) else {
        return Err(engine("the document has no such refines claim"));
    };
    // (The checker has resolved both machine names.)
    let impl_m = checked.machines.get(&claim.impl_machine);
    let spec_m = checked.machines.get(&claim.spec_machine);
    let (Some(impl_m), Some(spec_m)) = (impl_m, spec_m) else {
        return Err(engine("a machine of the claim is missing"));
    };
    limits.validate()?;
    check_sizes(impl_m, spec_m, claim.steps, limits)?;

    let all = models(file);
    let inv = claim.inv.as_deref().or(impl_m.inv.as_deref());
    // Every conjunct of the two predicates: (is it `inv`, the root model, its place, itself).
    let mut split: Vec<(bool, &ModelDecl<'_>, usize, &Expression<'_>)> = Vec::new();
    for (is_inv, root) in [(false, claim.boundary.as_deref()), (true, inv)] {
        let Some(root) = root else { continue };
        let m = all.get(root);
        let body = m.and_then(|m| m.body.as_ref());
        let (Some(m), Some(body)) = (m, body) else {
            return Err(engine("a predicate model has no body"));
        };
        let mut parts = Vec::new();
        conjuncts(body, &mut parts);
        for (j, e) in parts.into_iter().enumerate() {
            split.push((is_inv, *m, j, e));
        }
    }
    // The synthetic names borrow this vector, which outlives the copy of the document.
    let names: Vec<String> = split
        .iter()
        // The role is part of the name: one model may be both the boundary and the invariant.
        .map(|(is_inv, m, j, _)| {
            let role = if *is_inv { "inv" } else { "boundary" };
            format!("{}__{role}_conjunct{j}", m.name)
        })
        .collect();
    if names.iter().any(|n| all.contains_key(n.as_str())) {
        return Err(engine(RESERVED));
    }
    let mut copy: WarrantFile<'_> = file.clone();
    let mut boundary = Vec::new();
    let mut invs = Vec::new();
    for ((is_inv, m, j, part), name) in split.iter().zip(&names) {
        copy.declarations.push(Declaration::Model(ModelDecl {
            name,
            params: m.params.clone(),
            target_type: m.target_type.clone(),
            body: Some((*part).clone()),
            span: m.span,
        }));
        if *is_inv {
            invs.push(name.as_str());
        } else {
            boundary.push((format!("{}.{j}", m.name), name.as_str()));
        }
    }
    let copy_checked =
        check_hardware_with_machine_limits(&copy, CheckerLimits::default(), limits.machine)
            .map_err(|e| engine(&format!("a split conjunct does not check: {e}")))?;
    let (file, checked) = (&copy, &copy_checked);
    let inv = invs;
    let prepared = Prepared {
        file,
        checked,
        claim,
        impl_m,
        spec_m,
        boundary,
        inv,
        machine: limits.machine,
    };
    f(&prepared)
}
