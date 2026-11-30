//! Test-only graph phase for ADL-020.3b checked-goal dependency closure.
//!
//! This phase starts only from a kernel-checked goal in the final Claim file. It follows the
//! actual environment's type and declaration edges, but deliberately does not resolve those
//! names back to accepted-file provenance yet; that is the next bounded phase.

use crate::chain::Loaded;
use crate::control::Role;
use crate::error::CheckError;
use crate::goals::CheckedGoal;
use lean_kernel::{DeclKind, Expr, ExprKind, Name};
use std::collections::HashSet;

pub(crate) const DEFAULT_CLOSURE_WORK_FUEL: u64 = 1_000_000;

/// A single lower-only work counter shared by the subsequent closure phases.
#[derive(Clone, Debug)]
pub(crate) struct ClosureBudget {
    work_limit: u64,
    work_used: u64,
}

impl ClosureBudget {
    pub(crate) fn with_limit(work_limit: u64) -> Self {
        Self {
            work_limit: work_limit.min(DEFAULT_CLOSURE_WORK_FUEL),
            work_used: 0,
        }
    }

    fn unit(&mut self) -> Result<(), CheckError> {
        let Some(next) = self.work_used.checked_add(1) else {
            return Err(refused("work-fuel accounting overflow"));
        };
        if next > self.work_limit {
            return Err(refused("work fuel exhausted"));
        }
        self.work_used = next;
        Ok(())
    }
}

impl Default for ClosureBudget {
    fn default() -> Self {
        Self::with_limit(DEFAULT_CLOSURE_WORK_FUEL)
    }
}

#[derive(Clone)]
enum Work {
    Name(Name),
    Expr(Expr),
}

fn refused(why: &'static str) -> CheckError {
    CheckError::DependencyClosureRefused(why)
}

fn enqueue(work: &mut Vec<Work>, item: Work, budget: &mut ClosureBudget) -> Result<(), CheckError> {
    budget.unit()?;
    work.push(item);
    Ok(())
}

fn enqueue_expression_children(
    loaded: &Loaded,
    expr: Expr,
    pending: &mut Vec<Work>,
    budget: &mut ClosureBudget,
) -> Result<(), CheckError> {
    match loaded.env.store.kind(expr) {
        ExprKind::BVar(_) | ExprKind::Sort(_) => {}
        ExprKind::FVar(_) => return Err(refused("free-variable expression is unsupported")),
        ExprKind::Const(name, _) => enqueue(pending, Work::Name(name.clone()), budget)?,
        ExprKind::App(function, argument) => {
            enqueue(pending, Work::Expr(*function), budget)?;
            enqueue(pending, Work::Expr(*argument), budget)?;
        }
        ExprKind::Lam(_, ty, body) | ExprKind::Pi(_, ty, body) => {
            enqueue(pending, Work::Expr(*ty), budget)?;
            enqueue(pending, Work::Expr(*body), budget)?;
        }
        ExprKind::Let(_, ty, value, body) => {
            enqueue(pending, Work::Expr(*ty), budget)?;
            enqueue(pending, Work::Expr(*value), budget)?;
            enqueue(pending, Work::Expr(*body), budget)?;
        }
        ExprKind::Lit(_) => return Err(refused("literal expression is unsupported")),
        ExprKind::Proj(structure, _, value) => {
            enqueue(pending, Work::Name(structure.clone()), budget)?;
            enqueue(pending, Work::Expr(*value), budget)?;
        }
    }
    Ok(())
}

/// Return the final Claim-file index and the structured names reachable from one checked goal.
pub(crate) fn reachable_names(
    loaded: &Loaded,
    goal: &CheckedGoal,
    budget: &mut ClosureBudget,
) -> Result<(usize, HashSet<Name>), CheckError> {
    let final_index = loaded
        .files
        .len()
        .checked_sub(1)
        .ok_or_else(|| refused("loaded chain is empty"))?;
    let final_file = &loaded.files[final_index];
    if final_file.role != Role::Claim
        || !final_file
            .goals
            .iter()
            .any(|entry| entry.claim_id == goal.claim_id && entry.theorem == goal.theorem)
    {
        return Err(refused("selected goal is not from the final Claim file"));
    }

    let root_decl = loaded
        .env
        .get(&goal.theorem)
        .ok_or_else(|| refused("checked theorem has no environment declaration"))?;
    if root_decl.name != goal.theorem || !matches!(root_decl.kind, DeclKind::Theorem { .. }) {
        return Err(refused("selected Claim goal root is not a theorem"));
    }

    let mut pending = Vec::new();
    enqueue(&mut pending, Work::Name(goal.theorem.clone()), budget)?;
    let mut reached_names = HashSet::new();
    let mut seen_exprs = HashSet::new();

    while let Some(item) = pending.pop() {
        match item {
            Work::Name(name) => {
                budget.unit()?;
                if !reached_names.insert(name.clone()) {
                    continue;
                }
                let declaration = loaded
                    .env
                    .get(&name)
                    .ok_or_else(|| refused("dependency has no environment declaration"))?;
                if declaration.name != name {
                    return Err(refused(
                        "environment lookup returned a different declaration name",
                    ));
                }
                enqueue(&mut pending, Work::Expr(declaration.ty), budget)?;
                match &declaration.kind {
                    DeclKind::Axiom => {}
                    DeclKind::Definition { value, .. }
                    | DeclKind::Theorem { value }
                    | DeclKind::Opaque { value } => {
                        enqueue(&mut pending, Work::Expr(*value), budget)?;
                    }
                    DeclKind::Inductive(info) => {
                        for member in &info.ctors {
                            enqueue(&mut pending, Work::Name(member.clone()), budget)?;
                        }
                        enqueue(&mut pending, Work::Name(info.rec.clone()), budget)?;
                    }
                    DeclKind::Constructor(info) => {
                        enqueue(&mut pending, Work::Name(info.induct.clone()), budget)?;
                    }
                    DeclKind::Recursor(info) => {
                        enqueue(&mut pending, Work::Name(info.induct.clone()), budget)?;
                        for rule in &info.rules {
                            enqueue(&mut pending, Work::Name(rule.ctor.clone()), budget)?;
                            enqueue(&mut pending, Work::Expr(rule.rhs), budget)?;
                        }
                    }
                }
            }
            Work::Expr(expr) => {
                budget.unit()?;
                if !seen_exprs.insert(expr) {
                    continue;
                }
                enqueue_expression_children(loaded, expr, &mut pending, budget)?;
            }
        }
    }

    Ok((final_index, reached_names))
}

#[cfg(test)]
mod tests {
    use super::{enqueue, enqueue_expression_children, reachable_names, ClosureBudget, Work};
    use crate::dependency_closure_fixture::{fixture, goal};
    use crate::error::CheckError;
    use lean_kernel::Name;

    #[test]
    fn graph_reaches_hidden_bodies_and_structured_name_components() {
        let fixture = fixture();
        let mut budget = ClosureBudget::default();
        let (final_index, reached) =
            reachable_names(&fixture.loaded, goal(&fixture, "closure.root"), &mut budget).unwrap();

        assert_eq!(final_index, 3);
        for name in [
            Name::from_dotted("Claim.root"),
            Name::from_dotted("Proof.helper"),
            Name::from_dotted("Lib.Type"),
            Name::from_dotted("Lib.opaque"),
            Name::from_dotted("Lib.hidden"),
            Name::from_dotted("Lib.assumption"),
        ] {
            assert!(reached.contains(&name), "missing {name}");
        }
        assert_ne!(fixture.string_three, fixture.numeric_three);
        assert!(reached.contains(&fixture.string_three));
        assert!(reached.contains(&fixture.numeric_three));
        assert!(!reached.contains(&Name::from_dotted("Lib.unrelated")));
    }

    #[test]
    fn graph_refuses_free_variables_and_literals() {
        let mut fixture = fixture();
        let fvar_id = fixture.loaded.env.store.fresh_fvar_id();
        let fvar = fixture.loaded.env.store.fvar(fvar_id);
        let literal = fixture.loaded.env.store.str_lit("unsupported");
        let mut pending = Vec::new();
        let mut budget = ClosureBudget::default();

        assert_eq!(
            enqueue_expression_children(&fixture.loaded, fvar, &mut pending, &mut budget),
            Err(CheckError::DependencyClosureRefused(
                "free-variable expression is unsupported"
            ))
        );
        assert_eq!(
            enqueue_expression_children(&fixture.loaded, literal, &mut pending, &mut budget),
            Err(CheckError::DependencyClosureRefused(
                "literal expression is unsupported"
            ))
        );
        assert!(pending.is_empty());
    }

    #[test]
    fn work_limits_only_lower_and_are_checked_before_enqueue() {
        let raised = ClosureBudget::with_limit(ClosureBudget::default().work_limit + 1);
        assert_eq!(raised.work_limit, ClosureBudget::default().work_limit);

        let mut pending = Vec::new();
        let mut zero = ClosureBudget::with_limit(0);
        assert_eq!(
            enqueue(
                &mut pending,
                Work::Name(Name::from_dotted("Claim.root")),
                &mut zero
            ),
            Err(CheckError::DependencyClosureRefused("work fuel exhausted"))
        );
        assert!(pending.is_empty());
        assert_eq!(zero.work_used, 0);

        let fixture = fixture();
        let mut low = ClosureBudget::with_limit(1);
        assert_eq!(
            reachable_names(&fixture.loaded, goal(&fixture, "closure.root"), &mut low),
            Err(CheckError::DependencyClosureRefused("work fuel exhausted"))
        );
        assert_eq!(low.work_used, 1);
    }
}
