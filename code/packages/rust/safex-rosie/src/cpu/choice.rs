//! Eligibility is separate from syntax and from the checked VM constructor.
//! Common positive byte width makes every successful arm leave a capture-free
//! continuation at the same offset. It does not reproduce PEG fuel or captures.
use super::*;
use crate::choices::{parse_choices, BranchBudget, ChoiceLimits};

pub const CHOICE_MATCH_PROFILE: &str = "rosie-v1.4.1-r0d-fixed-width-choice-cpu";
#[derive(Clone, Copy, Debug, Default)]
pub struct ChoiceOptions {
    pub base: Options,
    pub choices: ChoiceLimits,
}

/// Typed causes remain inspectable; a core refusal still identifies this
/// requested frontend profile rather than borrowing the legacy profile id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChoiceCompileError {
    cause: CompileError,
}
impl ChoiceCompileError {
    pub fn cause(&self) -> &CompileError {
        &self.cause
    }
    pub fn code(&self) -> &'static str {
        self.cause.code()
    }
    pub fn profile(&self) -> &'static str {
        CHOICE_MATCH_PROFILE
    }
    pub fn span(&self) -> Range<usize> {
        self.cause.span()
    }
}
impl std::fmt::Display for ChoiceCompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.cause.fmt(f)
    }
}
impl std::error::Error for ChoiceCompileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}
fn wrap(mut cause: CompileError) -> ChoiceCompileError {
    if let CompileError::Frontend(error) = &mut cause {
        error.profile = CHOICE_MATCH_PROFILE;
    }
    ChoiceCompileError { cause }
}

pub fn translate_choices(
    source: &str,
    options: &ChoiceOptions,
) -> Result<Translation, ChoiceCompileError> {
    translate_under(source, options, Rule::Sound).map_err(wrap)
}
/// Compile raw choices only after a bounded fixed-width proof.
///
/// ```
/// use safex_rosie::{compile_choices, ChoiceOptions};
/// let p = compile_choices(r#"{{"a" / [bc]} "!"}"#, &ChoiceOptions::default()).unwrap();
/// assert_eq!(p.find("b!suffix"), Ok(Some(0..2)));
/// ```
pub fn compile_choices(
    source: &str,
    options: &ChoiceOptions,
) -> Result<CompiledPattern, ChoiceCompileError> {
    let translation = translate_choices(source, options)?;
    checked_translation(source, &options.base, translation).map_err(wrap)
}
fn translate_under(
    source: &str,
    options: &ChoiceOptions,
    rule: Rule,
) -> Result<Translation, CompileError> {
    let ast = parse_choices(source, &options.base.source, &options.choices).map_err(frontend)?;
    let mut work = Work {
        spent: 0,
        bound: options.base.max_lowering_work.min(MAX_LOWERING_WORK),
        _rule: rule,
    };
    width(
        &ast.root,
        &mut work,
        &mut BranchBudget::default(),
        options.choices.attenuated(),
        rule,
    )?;
    lower(ast, &options.base, rule, work, CHOICE_MATCH_PROFILE)
}

/// This allocation-free postorder walk charges each node, edge and inspected
/// literal/class item before the final sizing/emission arena can be reserved.
fn width(
    expression: &Expression,
    work: &mut Work,
    budget: &mut BranchBudget,
    limits: ChoiceLimits,
    _rule: Rule,
) -> Result<usize, CompileError> {
    #[cfg(test)]
    let charge = _rule != Rule::OmitWidthWork;
    #[cfg(not(test))]
    let charge = true;
    if charge {
        work.charge(1, expression.span.clone())?;
    }
    match &expression.kind {
        ExpressionKind::Literal(text) => {
            if charge {
                work.charge(text.len(), expression.span.clone())?;
            }
            if text.is_empty() || !text.is_ascii() {
                return Err(failure(
                    "SFX-ROS-017",
                    Category::UnsupportedProfile,
                    expression.span.clone(),
                    "positive ASCII literal width required",
                ));
            }
            Ok(text.len())
        }
        ExpressionKind::AsciiClass(class) => {
            if charge {
                work.charge(class.item_count(), expression.span.clone())?;
            }
            let ascii = match class {
                crate::AsciiClass::List(items) => {
                    !items.is_empty() && items.iter().all(u8::is_ascii)
                }
                crate::AsciiClass::Range { first, last } => first < last && last.is_ascii(),
            };
            if !ascii {
                return Err(failure(
                    "SFX-ROS-017",
                    Category::UnsupportedProfile,
                    expression.span.clone(),
                    "positive ASCII class width required",
                ));
            }
            Ok(1)
        }
        ExpressionKind::RawGroup(children) | ExpressionKind::Choice(children) => {
            let choice = matches!(expression.kind, ExpressionKind::Choice(_));
            #[cfg(test)]
            let admit_choice = choice && _rule != Rule::OmitChoiceBudget;
            #[cfg(not(test))]
            let admit_choice = choice;
            if admit_choice {
                budget
                    .admit(
                        children.len(),
                        true,
                        children.len(),
                        limits,
                        Phase::Lowering,
                        expression.span.clone(),
                    )
                    .map_err(frontend)?;
            }
            let mut common = None;
            let mut sum = 0usize;
            for child in children {
                if charge {
                    work.charge(1, child.span.clone())?;
                }
                let value = width(child, work, budget, limits, _rule)?;
                #[cfg(test)]
                let check = _rule != Rule::SkipWidthCheck;
                #[cfg(not(test))]
                let check = true;
                if value == 0 || (check && choice && common.is_some_and(|prior| prior != value)) {
                    return Err(failure(
                        "SFX-ROS-017",
                        Category::UnsupportedProfile,
                        expression.span.clone(),
                        "choice arms need one identical positive ASCII byte width",
                    ));
                }
                common.get_or_insert(value);
                sum = add_width(sum, value, expression.span.clone())?;
            }
            if children.is_empty() {
                return Err(storage(expression.span.clone()));
            }
            Ok(if choice {
                common.ok_or_else(|| storage(expression.span.clone()))?
            } else {
                sum
            })
        }
    }
}

fn add_width(sum: usize, value: usize, span: Range<usize>) -> Result<usize, CompileError> {
    sum.checked_add(value).ok_or_else(|| {
        failure(
            "SFX-ROS-018",
            Category::AnalysisLimit,
            span,
            "fixed byte width overflowed",
        )
    })
}

#[cfg(test)]
mod tests;
