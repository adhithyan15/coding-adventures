//! Checked D005b2 by-value state-role metadata and source identities.
//!
//! This module deliberately does not change generated harness behavior yet. It
//! gives the report/runtime integration one typed, checked representation of
//! roles and the exact source spans they may observe.

use coding_adventures_sha256::sha256_hex;

use crate::binding::{EvidenceBindingFile, StateRole};
use crate::checker::{check_warrant, CheckedWarrantModule, Type};
use crate::codegen::{CodegenError, CodegenErrorKind, DiagnosticCode};
use crate::layout::{capture_layout, LayoutLimits};
use crate::parser::{
    parse_document, BinaryOp, Declaration, Expression, Literal, ParserLimits, ProjKey, UnaryOp,
    Version, WarrantFile,
};
use crate::source::SourceDocument;

/// Immutable source buffers that were actually parsed for role-enabled
/// generation. The SourceDocument retains both original UTF-8 and the CRLF map.
#[derive(Clone, Copy)]
pub struct EvidenceSourceContext<'doc, 'spec, 'bindings> {
    pub warrant: &'doc SourceDocument<'spec>,
    pub bindings: &'bindings [u8],
}

/// Source-derived closure-row identity for a step role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosureRowIdentity {
    pub row: u64,
    pub expression_sha256: String,
}

/// Source-derived named initializer-example identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitExampleIdentity {
    pub name: String,
    pub expression_sha256: String,
    pub argument: InitArgumentIdentity,
}

/// Source-derived selector for a checked initializer operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InitArgumentKind {
    NoArgument,
    Ground { config_type: String },
}

/// Identity attached to the selected initializer example.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InitArgumentIdentity {
    NoArgument,
    Ground {
        config_sha256: String,
        config_type: String,
    },
}

/// One fully type-checked, explicit by-value role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedStateRole {
    pub op: String,
    pub role: StateRole,
    pub role_inv: String,
    /// Canonical checked nominal name after alias resolution.
    pub state_type: String,
    /// `None` means the binding is valid but no exact closure row is declared.
    pub closure: Option<ClosureRowIdentity>,
    /// `None` is valid: the binding selected no named initializer witness.
    pub init_example: Option<InitExampleIdentity>,
    /// Source-derived initializer arity, also present when no example is selected.
    pub init_argument: Option<InitArgumentKind>,
}

/// Checked source-owned role metadata, in Warrant operation declaration order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedStateRolePlan {
    pub spec_sha256: String,
    pub bindings_sha256: String,
    pub roles: Vec<CheckedStateRole>,
}

fn refused(message: impl Into<String>, span: (usize, usize)) -> CodegenError {
    CodegenError {
        code: DiagnosticCode::W0701,
        kind: CodegenErrorKind::UnsupportedTarget(message.into()),
        span,
    }
}

fn raw_span(source: &str, span: (usize, usize)) -> Result<&[u8], String> {
    if span.0 > span.1 {
        return Err("reversed source span".into());
    }
    source
        .get(span.0..span.1)
        .map(str::as_bytes)
        .ok_or_else(|| "source span is outside the original UTF-8 source".into())
}

fn grouped<'e, 's>(expr: &'e Expression<'s>) -> &'e Expression<'s> {
    match expr {
        Expression::Grouped { inner, .. } => grouped(inner),
        other => other,
    }
}

fn span(expr: &Expression<'_>) -> (usize, usize) {
    match expr {
        Expression::Quantified { span, .. }
        | Expression::Conditional { span, .. }
        | Expression::Match { span, .. }
        | Expression::Binary { span, .. }
        | Expression::Unary { span, .. }
        | Expression::Literal { span, .. }
        | Expression::List { span, .. }
        | Expression::Reference { span, .. }
        | Expression::Grouped { span, .. }
        | Expression::Tuple { span, .. }
        | Expression::Project { span, .. } => *span,
    }
}

fn is_bare_reference(expr: &Expression<'_>, expected: &str) -> bool {
    matches!(
        grouped(expr),
        Expression::Reference { name, widths, args: None, .. }
            if widths.is_empty() && name.segments.as_slice() == [expected]
    )
}

fn applied_reference<'e, 's>(
    expr: &'e Expression<'s>,
    expected: &str,
    arity: usize,
) -> Option<&'e [Expression<'s>]> {
    match grouped(expr) {
        Expression::Reference {
            name,
            widths,
            args: Some(args),
            ..
        } if widths.is_empty() && name.segments.as_slice() == [expected] && args.len() == arity => {
            Some(args)
        }
        _ => None,
    }
}

fn exact_closure_row<'a>(expr: &'a Expression<'a>, model: &str, arg0: &str) -> bool {
    let Expression::Binary {
        op: BinaryOp::Implies,
        left,
        right,
        ..
    } = grouped(expr)
    else {
        return false;
    };
    let Some(lhs_args) = applied_reference(left, model, 1) else {
        return false;
    };
    if !is_bare_reference(&lhs_args[0], arg0) {
        return false;
    }
    let Some(rhs_args) = applied_reference(right, model, 1) else {
        return false;
    };
    matches!(
        grouped(&rhs_args[0]),
        Expression::Project { base, key: ProjKey::Index(1), .. }
            if is_bare_reference(base, "result")
    )
}

enum InitExampleArgument<'a> {
    NoArgument,
    Ground(&'a Expression<'a>),
}

fn exact_init_example<'a>(
    expr: &'a Expression<'a>,
    model: &str,
    init: &str,
) -> Option<InitExampleArgument<'a>> {
    let Expression::Binary {
        op: BinaryOp::Eq,
        left,
        right,
        ..
    } = grouped(expr)
    else {
        return None;
    };
    if !matches!(
        grouped(right),
        Expression::Literal {
            lit: Literal::Bool(true),
            ..
        }
    ) {
        return None;
    }
    let model_args = applied_reference(left, model, 1)?;
    let init_args = applied_reference(&model_args[0], init, 0)
        .map(|_| InitExampleArgument::NoArgument)
        .or_else(|| {
            applied_reference(&model_args[0], init, 1)
                .map(|args| InitExampleArgument::Ground(&args[0]))
        })?;
    Some(init_args)
}

fn is_ground_value(expr: &Expression<'_>, constructors: &[String]) -> bool {
    match grouped(expr) {
        Expression::Literal { .. } => true,
        Expression::Unary {
            op: UnaryOp::Neg,
            operand,
            ..
        } => matches!(
            grouped(operand),
            Expression::Literal {
                lit: Literal::U64(_) | Literal::U8(_) | Literal::Int(_) | Literal::Fixed(_, _),
                ..
            }
        ),
        Expression::List { elements, .. } | Expression::Tuple { elements, .. } => elements
            .iter()
            .all(|element| is_ground_value(element, constructors)),
        Expression::Reference {
            name,
            widths,
            args: None,
            ..
        } if widths.is_empty()
            && (name.segments.as_slice() == ["None"]
                || constructors
                    .iter()
                    .any(|ctor| ctor == &name.segments.join("."))) =>
        {
            true
        }
        Expression::Reference {
            name, widths, args, ..
        } if widths.is_empty()
            && name.segments.len() == 1
            && (name.segments[0] == "Some"
                || name.segments[0] == "Ok"
                || name.segments[0] == "Err"
                || constructors.iter().any(|ctor| ctor == name.segments[0])) =>
        {
            args.as_ref()
                .is_none_or(|args| args.iter().all(|arg| is_ground_value(arg, constructors)))
        }
        _ => false,
    }
}

fn constructors(file: &WarrantFile<'_>) -> Vec<String> {
    let mut out = Vec::new();
    for declaration in &file.declarations {
        match declaration {
            Declaration::Record(record) => out.push(record.name.to_string()),
            Declaration::Variant(variant) => {
                out.extend(variant.ctors.iter().map(|ctor| ctor.name.to_string()));
            }
            Declaration::Error(error) => out.extend(
                error
                    .variants
                    .iter()
                    .map(|variant| format!("{}.{}", error.name, variant)),
            ),
            _ => {}
        }
    }
    out
}

/// Re-parse and re-check the exact immutable source buffers before deriving any
/// role metadata. This prevents a caller pairing one AST with another file's
/// digest or one parsed binding with another raw binding digest.
pub fn derive_checked_state_roles(
    file: &WarrantFile<'_>,
    checked: &CheckedWarrantModule,
    bindings: &EvidenceBindingFile,
    context: EvidenceSourceContext<'_, '_, '_>,
    expected_spec_sha256: &str,
) -> Result<CheckedStateRolePlan, CodegenError> {
    if !bindings.state_roles.is_empty() && file.version != Version::V1 {
        return Err(refused("D005b2 roles are v1-only", file.span));
    }
    let raw_spec = context.warrant.original().as_bytes();
    let spec_sha256 = sha256_hex(raw_spec);
    if spec_sha256 != expected_spec_sha256 {
        return Err(refused(
            "role source context does not match the pinned Warrant SHA-256",
            file.span,
        ));
    }
    let layout = capture_layout(context.warrant, LayoutLimits::default()).map_err(|error| {
        refused(
            format!("cannot re-parse role source context: {error}"),
            file.span,
        )
    })?;
    let reparsed =
        parse_document(&layout, context.warrant, ParserLimits::default()).map_err(|error| {
            refused(
                format!("cannot re-parse role source context: {error}"),
                file.span,
            )
        })?;
    if reparsed != *file {
        return Err(refused(
            "Warrant AST does not match the supplied original source context",
            file.span,
        ));
    }
    let rechecked = check_warrant(&reparsed).map_err(|error| {
        refused(
            format!("cannot re-check role source context: {error}"),
            error.span,
        )
    })?;
    if rechecked != *checked {
        return Err(refused(
            "checked Warrant module does not match the supplied source context",
            file.span,
        ));
    }
    let binding_text = std::str::from_utf8(context.bindings)
        .map_err(|_| refused("role binding source is not UTF-8", file.span))?;
    let reparsed_bindings =
        crate::binding::parse_evidence_bindings(binding_text).map_err(|error| {
            refused(
                format!("cannot re-parse role binding context: {error}"),
                file.span,
            )
        })?;
    if reparsed_bindings != *bindings {
        return Err(refused(
            "parsed evidence bindings do not match the supplied raw bytes",
            file.span,
        ));
    }
    let bindings_sha256 = sha256_hex(context.bindings);
    if bindings.state_roles.is_empty() {
        return Ok(CheckedStateRolePlan {
            spec_sha256,
            bindings_sha256,
            roles: Vec::new(),
        });
    }
    let constructors = constructors(file);
    let mut roles = Vec::with_capacity(bindings.state_roles.len());
    for declaration in &file.declarations {
        let Declaration::Op(source_op) = declaration else {
            continue;
        };
        let Some(role_binding) = bindings.state_roles.get(source_op.name) else {
            continue;
        };
        let op = checked.operations.get(source_op.name).ok_or_else(|| {
            refused(
                format!("role operation `{}` is not checked", source_op.name),
                source_op.span,
            )
        })?;
        let host = bindings
            .manifest
            .bindings
            .get(source_op.name)
            .ok_or_else(|| {
                refused(
                    format!("role operation `{}` has no direct binding", source_op.name),
                    source_op.span,
                )
            })?;
        if host.driver.is_some()
            || host.export.is_none()
            || source_op.params.iter().any(|param| param.inout)
        {
            return Err(refused(
                "D005b2 role requires a direct by-value export",
                source_op.span,
            ));
        }
        let model = checked.models.get(&role_binding.invariant).ok_or_else(|| {
            refused(
                format!(
                    "role invariant `{}` is not a checked model",
                    role_binding.invariant
                ),
                source_op.span,
            )
        })?;
        if model.params.len() != 1
            || model.target_type != Type::Bool
            || model.body_type != Type::Bool
        {
            return Err(refused(
                "role invariant must be a checked unary Bool model",
                model.span,
            ));
        }
        let state_ty = model.params[0].1.clone();
        let Type::Adt(state_name) = &state_ty else {
            return Err(refused(
                "role invariant parameter must be one nominal state type",
                model.span,
            ));
        };
        let mut closure = None;
        let mut init_example = None;
        let mut init_argument = None;
        match role_binding.role {
            StateRole::Step => {
                if op.params.first().map(|(_, ty)| ty) != Some(&state_ty) {
                    return Err(refused(
                        "step role first argument does not match role invariant state type",
                        op.span,
                    ));
                }
                let Type::Tuple(result) = &op.return_type else {
                    return Err(refused("step role requires a direct tuple result", op.span));
                };
                if result.get(1) != Some(&state_ty) {
                    return Err(refused(
                        "step role result tuple slot 1 does not match role invariant state type",
                        op.span,
                    ));
                }
                if let Some(ensures) = file.declarations.iter().find_map(|decl| match decl {
                    Declaration::Ensures(ensures) if ensures.op == source_op.name => Some(ensures),
                    _ => None,
                }) {
                    let arg0 = source_op
                        .params
                        .first()
                        .map(|param| param.name)
                        .unwrap_or("");
                    if let Some((index, row)) = ensures
                        .rows
                        .iter()
                        .enumerate()
                        .find(|(_, row)| exact_closure_row(row, &role_binding.invariant, arg0))
                    {
                        let bytes = raw_span(context.warrant.original(), span(row))
                            .map_err(|error| refused(error, span(row)))?;
                        closure = Some(ClosureRowIdentity {
                            row: u64::try_from(index + 1)
                                .map_err(|_| refused("closure row index overflow", span(row)))?,
                            expression_sha256: sha256_hex(bytes),
                        });
                    }
                }
            }
            StateRole::Init => {
                if !matches!(op.params.len(), 0 | 1) || op.return_type != state_ty {
                    return Err(refused("init role requires zero or one by-value parameter and a direct nominal state result", op.span));
                }
                init_argument = Some(if op.params.is_empty() {
                    InitArgumentKind::NoArgument
                } else {
                    InitArgumentKind::Ground {
                        config_type: op.params[0].1.display_name(),
                    }
                });
                if let Some(example_name) = &role_binding.init_example {
                    let example = file
                        .declarations
                        .iter()
                        .find_map(|decl| match decl {
                            Declaration::Example(example) if example.name == example_name => {
                                Some(example)
                            }
                            _ => None,
                        })
                        .ok_or_else(|| {
                            refused(
                                format!("selected init example `{example_name}` is missing"),
                                op.span,
                            )
                        })?;
                    let selected_argument = exact_init_example(
                        &example.body,
                        &role_binding.invariant,
                        source_op.name,
                    )
                    .ok_or_else(|| {
                        refused(
                            "selected init example does not have the exact D005b2 expression shape",
                            span(&example.body),
                        )
                    })?;
                    let argument = match (op.params.len(), selected_argument) {
                        (0, InitExampleArgument::NoArgument) => InitArgumentIdentity::NoArgument,
                        (1, InitExampleArgument::Ground(config)) => {
                            if !is_ground_value(config, &constructors) {
                                return Err(refused(
                                    "selected init configuration is not a closed ground value",
                                    span(config),
                                ));
                            }
                            let cfg_bytes = raw_span(context.warrant.original(), span(config))
                                .map_err(|error| refused(error, span(config)))?;
                            InitArgumentIdentity::Ground {
                                config_sha256: sha256_hex(cfg_bytes),
                                config_type: op.params[0].1.display_name(),
                            }
                        }
                        _ => return Err(refused(
                            "selected init example arity does not match the checked initializer",
                            span(&example.body),
                        )),
                    };
                    let example_bytes = raw_span(context.warrant.original(), span(&example.body))
                        .map_err(|error| refused(error, span(&example.body)))?;
                    init_example = Some(InitExampleIdentity {
                        name: example_name.clone(),
                        expression_sha256: sha256_hex(example_bytes),
                        argument,
                    });
                }
            }
        }
        roles.push(CheckedStateRole {
            op: source_op.name.to_string(),
            role: role_binding.role,
            role_inv: role_binding.invariant.clone(),
            state_type: state_name.clone(),
            closure,
            init_example,
            init_argument,
        });
    }
    if roles.len() != bindings.state_roles.len() {
        return Err(refused(
            "a state role names an operation absent from the checked Warrant source",
            file.span,
        ));
    }
    Ok(CheckedStateRolePlan {
        spec_sha256,
        bindings_sha256,
        roles,
    })
}
