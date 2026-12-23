//! # What the front end did with a source, for the coverage-guided fuzzer
//!
//! A fuzzer that keeps the inputs that reach something new needs to be told
//! what was reached. This module runs the stages of the front end and reports
//! each thing as a short **feature** name to a sink the caller passes in:
//!
//! ```text
//!   token:NAME>COLON        two token kinds in a row, in source that parses
//!   rule:step>core          a grammar rule entered below another
//!   ast:Repeat>Capture      a step holding a step
//!   link / check / lower    which stage was reached, and what lowering did
//!   diag:SFX-SYN-001        every refusal, from whichever stage
//! ```
//!
//! It exists only with the `observe` feature, which the crate's own tests turn
//! on. There is no global: without a sink nothing is recorded, and no other
//! entry point can attach one. It is not part of the library's interface.
//!
//! It deliberately stops before the VM's checks, which the fuzz target runs
//! and whose diagnostics the target reports itself.

use crate::ast::{File, Step, StepKind};
use crate::compiler::{budget, Options, Parameters};
use crate::diag::{Diagnostics, Severity};
use crate::link::{strip_hidden, Library};
use crate::loader::Modules;
use crate::lower::Lowerer;
use crate::{check, front};

/// The pairs of stops the language rules compare over every pattern of
/// `source`, linked. A test counts this to show that a stop list is compared
/// for the step that was written and not for each place it is used, however
/// loaded the machine is.
pub fn stop_comparisons(
    source: &str,
    modules: &Modules<'_>,
    options: &Options,
) -> Result<u64, Diagnostics> {
    let library = Library::load(source, modules, options)?;
    let mut total = 0;
    for pattern in &library.root().patterns {
        let linked = library.link(pattern)?;
        let (_, compared) = check::check_counted(
            &linked.pattern,
            &library.root().parameters,
            options.max_same_text_length,
        );
        total += compared;
    }
    Ok(total)
}

/// What `work` returned, and the steps the front end counted on this thread
/// while it ran. The count is the same however loaded the machine is; see the
/// `work` module for what it does and does not see.
pub fn steps<R>(work: impl FnOnce() -> R) -> (R, u64) {
    let before = crate::work::done();
    let result = work();
    (result, crate::work::done() - before)
}

/// The most patterns of one file taken through linking and lowering.
const MAX_PATTERNS: usize = 4;

/// Report the features of `source` to `sink`.
pub fn features(
    source: &str,
    modules: &Modules<'_>,
    options: &Options,
    sink: &mut dyn FnMut(&str),
) {
    let file = match front::parse_observed(source, &options.source, sink) {
        Ok(file) => file,
        Err(e) => return refusals(&e, sink),
    };
    steps_of(&file, sink);
    let library = match Library::load(source, modules, options) {
        Ok(library) => library,
        Err(e) => return refusals(&e, sink),
    };
    sink("stage:loaded");
    let parameters: Parameters = library
        .root()
        .parameters
        .iter()
        .map(|p| (p.text.clone(), "x".to_owned()))
        .collect();
    for pattern in library.root().patterns.iter().take(MAX_PATTERNS) {
        let linked = match library.link(pattern) {
            Ok(linked) => linked,
            Err(e) => {
                refusals(&e, sink);
                continue;
            }
        };
        sink("stage:linked");
        let found = check::check(
            &linked.pattern,
            &library.root().parameters,
            options.max_same_text_length,
        );
        for d in &found {
            sink(&format!("diag:{}", d.code.as_str()));
        }
        if found.iter().any(|d| d.code.severity() == Severity::Error) {
            continue;
        }
        let mut flat = linked.pattern.clone();
        strip_hidden(&mut flat.steps);
        let Some(scope) = flat.scope else { continue };
        sink(&format!("stage:lower:{scope:?}"));
        for probe in [false, true] {
            let lowered = Lowerer::new(budget(options), &parameters, probe)
                .observed(sink)
                .pattern(scope, &flat.steps, flat.name.span);
            if let Err(d) = lowered {
                sink(&format!("diag:{}", d.code.as_str()));
            }
        }
    }
}

fn refusals(e: &Diagnostics, sink: &mut dyn FnMut(&str)) {
    for d in &e.0 {
        sink(&format!("diag:{}", d.code.as_str()));
    }
}

/// Which step holds which, over every snippet and pattern of the file.
fn steps_of(file: &File, sink: &mut dyn FnMut(&str)) {
    let bodies = file
        .snippets
        .iter()
        .map(|s| (&s.steps, "snippet"))
        .chain(file.patterns.iter().map(|p| (&p.steps, "pattern")));
    for (steps, top) in bodies {
        let mut stack: Vec<(&str, &Step)> = steps.iter().map(|s| (top, s)).collect();
        while let Some((above, step)) = stack.pop() {
            let kind = kind_name(&step.kind);
            sink(&format!("ast:{above}>{kind}"));
            stack.extend(step.children().into_iter().map(|c| (kind, c)));
        }
    }
}

/// The variant's name.
pub(crate) fn kind_name(kind: &StepKind) -> &'static str {
    match kind {
        StepKind::Text(..) => "Text",
        StepKind::Param(_) => "Param",
        StepKind::Set(_) => "Set",
        StepKind::Plural(_) => "Plural",
        StepKind::Optional(_) => "Optional",
        StepKind::Repeat { .. } => "Repeat",
        StepKind::Separated { .. } => "Separated",
        StepKind::InlineEither(_) => "InlineEither",
        StepKind::BlockEither(_) => "BlockEither",
        StepKind::AllOf(_) => "AllOf",
        StepKind::Group(_) => "Group",
        StepKind::Capture { .. } => "Capture",
        StepKind::Context { .. } => "Context",
        StepKind::RestOfLine => "RestOfLine",
        StepKind::RestOfText => "RestOfText",
        StepKind::LineBreak { .. } => "LineBreak",
        StepKind::Position(_) => "Position",
        StepKind::UpTo { .. } => "UpTo",
        StepKind::WholeWord { .. } => "WholeWord",
        StepKind::Except { .. } => "Except",
        StepKind::SameName(_) => "SameName",
        StepKind::SameText(_) => "SameText",
        StepKind::SameCount { .. } => "SameCount",
        StepKind::RunSame(_) => "RunSame",
        StepKind::Use { .. } => "Use",
        StepKind::Wrapped { .. } => "Wrapped",
        StepKind::Nested { .. } => "Nested",
    }
}
