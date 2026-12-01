//! Bounded dependency-closure diagnostic for an already checked goal.
//!
//! This phase starts only from a kernel-checked goal in the final Claim file. It follows the
//! actual environment's type and declaration edges, resolves accepted provenance, validates
//! inductive families, and builds a bounded internal per-file/per-kind count summary.

use crate::chain::Loaded;
use crate::control::Role;
use crate::error::CheckError;
use crate::goals::CheckedGoal;
use lean_kernel::pif::{Accepted, Kind};
use lean_kernel::{DeclKind, Expr, ExprKind, Name};
use std::collections::{HashMap, HashSet};

pub(crate) const DEFAULT_CLOSURE_WORK_FUEL: u64 = 1_000_000;
pub(crate) const MAX_CLOSURE_ROWS: usize = 1_000_000;

/// A stable reference into the accepted declarations of one loaded file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct DeclRef {
    pub(crate) file_index: usize,
    pub(crate) decl_index: usize,
}

/// Count-only projection of the exact closure, including a zero-filled row for every file.
#[derive(Clone, Debug)]
pub(crate) struct ClosureSummary {
    pub(crate) claim_id: String,
    pub(crate) cardinality: usize,
    pub(crate) files: Vec<FileKindCounts>,
}

#[derive(Clone, Debug)]
pub(crate) struct FileKindCounts {
    pub(crate) file_index: usize,
    pub(crate) role: &'static str,
    pub(crate) digest: String,
    /// Ordered as axiom, definition, theorem, opaque, inductive, constructor, recursor.
    pub(crate) counts: [u64; 7],
}

/// A single lower-only counter shared across graph, provenance and summary phases.
#[derive(Clone, Debug)]
pub(crate) struct ClosureBudget {
    work_limit: u64,
    work_used: u64,
    row_limit: usize,
    rows_used: usize,
}

impl ClosureBudget {
    pub(crate) fn with_limits(work_limit: u64, row_limit: usize) -> Self {
        Self {
            work_limit: work_limit.min(DEFAULT_CLOSURE_WORK_FUEL),
            work_used: 0,
            row_limit: row_limit.min(MAX_CLOSURE_ROWS),
            rows_used: 0,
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

    fn row(&mut self) -> Result<(), CheckError> {
        self.unit()?;
        let Some(next) = self.rows_used.checked_add(1) else {
            return Err(refused("row accounting overflow"));
        };
        if next > self.row_limit {
            return Err(refused("row limit exceeded"));
        }
        self.rows_used = next;
        Ok(())
    }
}

impl Default for ClosureBudget {
    fn default() -> Self {
        Self::with_limits(DEFAULT_CLOSURE_WORK_FUEL, MAX_CLOSURE_ROWS)
    }
}

#[derive(Clone, Copy)]
enum Owner {
    Unique(DeclRef),
    Ambiguous,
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

fn accepted_at(loaded: &Loaded, reference: DeclRef) -> Result<&Accepted, CheckError> {
    loaded
        .files
        .get(reference.file_index)
        .and_then(|file| file.decls.get(reference.decl_index))
        .ok_or_else(|| refused("declaration reference is outside loaded provenance"))
}

fn kind_matches(accepted: Kind, actual: &DeclKind) -> bool {
    matches!(
        (accepted, actual),
        (Kind::Axiom, DeclKind::Axiom)
            | (Kind::Definition, DeclKind::Definition { .. })
            | (Kind::Theorem, DeclKind::Theorem { .. })
            | (Kind::Opaque, DeclKind::Opaque { .. })
            | (Kind::Inductive, DeclKind::Inductive(_))
            | (Kind::Constructor, DeclKind::Constructor(_))
            | (Kind::Recursor, DeclKind::Recursor(_))
    )
}

fn checked_declaration(
    loaded: &Loaded,
    reference: DeclRef,
) -> Result<(&Accepted, &lean_kernel::Declaration), CheckError> {
    let accepted = accepted_at(loaded, reference)?;
    let actual = loaded
        .env
        .get(&accepted.name)
        .ok_or_else(|| refused("accepted declaration has no environment owner"))?;
    if actual.name != accepted.name
        || !kind_matches(accepted.kind, &actual.kind)
        || accepted.ty != actual.ty
    {
        return Err(refused(
            "accepted provenance differs from environment declaration",
        ));
    }
    Ok((accepted, actual))
}

fn unique_owner(owners: &HashMap<Name, Owner>, name: &Name) -> Result<DeclRef, CheckError> {
    match owners.get(name) {
        Some(Owner::Unique(reference)) => Ok(*reference),
        Some(Owner::Ambiguous) => Err(refused("dependency has ambiguous loaded provenance")),
        None => Err(refused("dependency has no loaded provenance")),
    }
}

fn count_outer_pis(
    loaded: &Loaded,
    ty: Expr,
    budget: &mut ClosureBudget,
) -> Result<usize, CheckError> {
    let mut count = 0usize;
    let mut current = ty;
    loop {
        budget.unit()?;
        match loaded.env.store.kind(current) {
            ExprKind::Pi(_, _, body) => {
                count = count
                    .checked_add(1)
                    .ok_or_else(|| refused("constructor Pi count overflow"))?;
                current = *body;
            }
            _ => return Ok(count),
        }
    }
}

fn validate_family(
    loaded: &Loaded,
    owner_name: &Name,
    owners: &HashMap<Name, Owner>,
    budget: &mut ClosureBudget,
) -> Result<(), CheckError> {
    budget.unit()?;
    let owner_ref = unique_owner(owners, owner_name)?;
    let (owner_accepted, owner_decl) = checked_declaration(loaded, owner_ref)?;
    let DeclKind::Inductive(inductive) = &owner_decl.kind else {
        return Err(refused("family owner is not an inductive declaration"));
    };
    if owner_accepted.kind != Kind::Inductive {
        return Err(refused("family owner provenance is not an inductive"));
    }
    let file = &loaded.files[owner_ref.file_index];
    let mut ctor_refs = Vec::new();
    for (ordinal, ctor_name) in inductive.ctors.iter().enumerate() {
        budget.unit()?;
        let ctor_ref = unique_owner(owners, ctor_name)?;
        let expected_index = owner_ref
            .decl_index
            .checked_add(ordinal)
            .and_then(|index| index.checked_add(1))
            .ok_or_else(|| refused("inductive constructor index overflow"))?;
        if ctor_ref.file_index != owner_ref.file_index || ctor_ref.decl_index != expected_index {
            return Err(refused(
                "inductive family members are not co-located and ordered",
            ));
        }
        let (accepted, decl) = checked_declaration(loaded, ctor_ref)?;
        let DeclKind::Constructor(constructor) = &decl.kind else {
            return Err(refused("inductive member is not a constructor"));
        };
        if accepted.kind != Kind::Constructor
            || accepted.name != *ctor_name
            || constructor.induct != *owner_name
            || constructor.index != ordinal
            || constructor.num_params != inductive.num_params
        {
            return Err(refused(
                "constructor metadata disagrees with its inductive family",
            ));
        }
        let pi_count = count_outer_pis(loaded, accepted.ty, budget)?;
        let fields = pi_count
            .checked_sub(constructor.num_params)
            .ok_or_else(|| refused("constructor type has fewer Pi binders than parameters"))?;
        if fields != constructor.num_fields {
            return Err(refused(
                "constructor field count disagrees with its checked type",
            ));
        }
        ctor_refs.push((ctor_ref, constructor.num_fields));
    }

    let recursor_ref = unique_owner(owners, &inductive.rec)?;
    let recursor_offset = inductive
        .ctors
        .len()
        .checked_add(1)
        .ok_or_else(|| refused("inductive family index overflow"))?;
    let expected_rec_index = owner_ref
        .decl_index
        .checked_add(recursor_offset)
        .ok_or_else(|| refused("inductive family index overflow"))?;
    if recursor_ref.file_index != owner_ref.file_index
        || recursor_ref.decl_index != expected_rec_index
    {
        return Err(refused(
            "inductive recursor is not ordered after its constructors",
        ));
    }
    let (rec_accepted, rec_decl) = checked_declaration(loaded, recursor_ref)?;
    let DeclKind::Recursor(recursor) = &rec_decl.kind else {
        return Err(refused("inductive recursor metadata is missing"));
    };
    if rec_accepted.kind != Kind::Recursor
        || rec_accepted.name != inductive.rec
        || recursor.induct != *owner_name
        || recursor.num_params != inductive.num_params
        || recursor.num_indices != inductive.num_indices
        || recursor.num_minors != inductive.ctors.len()
        || recursor.rules.len() != ctor_refs.len()
    {
        return Err(refused(
            "recursor metadata disagrees with its inductive family",
        ));
    }
    for (index, ((_, fields), rule)) in ctor_refs.iter().zip(&recursor.rules).enumerate() {
        budget.unit()?;
        if rule.ctor != inductive.ctors[index] || rule.num_fields != *fields {
            return Err(refused(
                "recursor rule disagrees with its ordered constructor",
            ));
        }
    }
    if file.decls.get(expected_rec_index).is_none() {
        return Err(refused(
            "inductive family is truncated in loaded provenance",
        ));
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

/// Resolve graph names to accepted records, verify identity and family metadata in chain order.
pub(crate) fn provenance_refs(
    loaded: &Loaded,
    goal: &CheckedGoal,
    final_index: usize,
    reached_names: &HashSet<Name>,
    budget: &mut ClosureBudget,
) -> Result<Vec<DeclRef>, CheckError> {
    let mut owners = HashMap::new();
    let mut refs_in_chain_order = Vec::new();
    for (file_index, file) in loaded.files.iter().enumerate() {
        for (decl_index, accepted) in file.decls.iter().enumerate() {
            budget.row()?;
            if !reached_names.contains(&accepted.name) {
                continue;
            }
            let reference = DeclRef {
                file_index,
                decl_index,
            };
            refs_in_chain_order.push(reference);
            match owners.entry(accepted.name.clone()) {
                std::collections::hash_map::Entry::Vacant(entry) => {
                    entry.insert(Owner::Unique(reference));
                }
                std::collections::hash_map::Entry::Occupied(mut entry) => {
                    entry.insert(Owner::Ambiguous);
                }
            }
        }
    }

    for name in reached_names {
        budget.unit()?;
        let reference = unique_owner(&owners, name)?;
        let (accepted, actual) = checked_declaration(loaded, reference)?;
        if accepted.name != *name || actual.name != accepted.name {
            return Err(refused(
                "accepted provenance has a different full declaration name",
            ));
        }
    }
    let root_ref = unique_owner(&owners, &goal.theorem)?;
    if root_ref.file_index != final_index {
        return Err(refused(
            "checked theorem is not locally declared in the final Claim file",
        ));
    }
    for reference in &refs_in_chain_order {
        budget.unit()?;
        let (_, actual) = checked_declaration(loaded, *reference)?;
        if let DeclKind::Inductive(_) = &actual.kind {
            validate_family(loaded, &actual.name, &owners, budget)?;
        }
    }
    Ok(refs_in_chain_order)
}

pub(crate) fn checked_goal_closure(
    loaded: &Loaded,
    goal: &CheckedGoal,
    budget: &mut ClosureBudget,
) -> Result<Vec<DeclRef>, CheckError> {
    let (final_index, reached_names) = reachable_names(loaded, goal, budget)?;
    provenance_refs(loaded, goal, final_index, &reached_names, budget)
}

/// Build complete zero-inclusive per-file/per-kind counts from exact closure references.
pub(crate) fn summarize_closure(
    loaded: &Loaded,
    claim_id: &str,
    refs: &[DeclRef],
    budget: &mut ClosureBudget,
) -> Result<ClosureSummary, CheckError> {
    let mut files = Vec::new();
    for (file_index, file) in loaded.files.iter().enumerate() {
        budget.unit()?;
        files.push(FileKindCounts {
            file_index,
            role: file.role.word(),
            digest: file.digest.hex(),
            counts: [0; 7],
        });
    }
    for reference in refs {
        budget.unit()?;
        let accepted = accepted_at(loaded, *reference)?;
        let file = files
            .get_mut(reference.file_index)
            .ok_or_else(|| refused("closure reference has no file count row"))?;
        let index = match accepted.kind {
            Kind::Axiom => 0,
            Kind::Definition => 1,
            Kind::Theorem => 2,
            Kind::Opaque => 3,
            Kind::Inductive => 4,
            Kind::Constructor => 5,
            Kind::Recursor => 6,
        };
        file.counts[index] = file.counts[index]
            .checked_add(1)
            .ok_or_else(|| refused("per-file declaration count overflow"))?;
    }
    let total = files
        .iter()
        .flat_map(|file| file.counts)
        .try_fold(0usize, |sum, count| {
            sum.checked_add(count as usize)
                .ok_or_else(|| refused("closure cardinality overflow"))
        })?;
    if total != refs.len() {
        return Err(refused(
            "per-file declaration counts disagree with closure cardinality",
        ));
    }
    Ok(ClosureSummary {
        claim_id: claim_id.to_string(),
        cardinality: refs.len(),
        files,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        enqueue, enqueue_expression_children, provenance_refs, reachable_names, summarize_closure,
        ClosureBudget, DeclRef, Work, DEFAULT_CLOSURE_WORK_FUEL, MAX_CLOSURE_ROWS,
    };
    use crate::dependency_closure_fixture::{fixture, goal};
    use crate::error::CheckError;
    use lean_kernel::Name;

    fn refs_for(
        loaded: &crate::chain::Loaded,
        checked: &crate::goals::CheckedGoal,
        budget: &mut ClosureBudget,
    ) -> Result<Vec<DeclRef>, CheckError> {
        let (final_index, reached) = reachable_names(loaded, checked, budget)?;
        provenance_refs(loaded, checked, final_index, &reached, budget)
    }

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
        let raised = ClosureBudget::with_limits(
            ClosureBudget::default().work_limit + 1,
            ClosureBudget::default().row_limit + 1,
        );
        assert_eq!(raised.work_limit, ClosureBudget::default().work_limit);
        assert_eq!(raised.row_limit, ClosureBudget::default().row_limit);

        let mut pending = Vec::new();
        let mut zero = ClosureBudget::with_limits(0, MAX_CLOSURE_ROWS);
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
        let mut low = ClosureBudget::with_limits(1, MAX_CLOSURE_ROWS);
        assert_eq!(
            reachable_names(&fixture.loaded, goal(&fixture, "closure.root"), &mut low),
            Err(CheckError::DependencyClosureRefused("work fuel exhausted"))
        );
        assert_eq!(low.work_used, 1);
    }

    #[test]
    fn provenance_returns_reached_refs_in_file_order_and_charges_every_row() {
        let fixture = fixture();
        let checked = goal(&fixture, "closure.root");
        let mut budget = ClosureBudget::default();
        let (final_index, reached) =
            reachable_names(&fixture.loaded, checked, &mut budget).unwrap();
        let refs =
            provenance_refs(&fixture.loaded, checked, final_index, &reached, &mut budget).unwrap();

        let rows = fixture
            .loaded
            .files
            .iter()
            .map(|file| file.decls.len())
            .sum::<usize>();
        assert_eq!(budget.rows_used, rows);
        assert!(refs.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(!refs.iter().any(|reference| {
            fixture.loaded.files[reference.file_index].decls[reference.decl_index].name
                == Name::from_dotted("Lib.unrelated")
        }));
        assert!(rows > refs.len());
    }

    #[test]
    fn row_limits_only_lower_and_are_checked_before_growth() {
        let fixture = fixture();
        let checked = goal(&fixture, "closure.root");
        let mut budget = ClosureBudget::with_limits(DEFAULT_CLOSURE_WORK_FUEL, 0);
        let (final_index, reached) =
            reachable_names(&fixture.loaded, checked, &mut budget).unwrap();
        let graph_work = budget.work_used;
        assert_eq!(
            provenance_refs(&fixture.loaded, checked, final_index, &reached, &mut budget),
            Err(CheckError::DependencyClosureRefused("row limit exceeded"))
        );
        assert_eq!(budget.rows_used, 0);
        assert_eq!(budget.work_used, graph_work + 1);
    }

    #[test]
    fn provenance_refuses_missing_and_ambiguous_owners() {
        let mut missing = fixture();
        let checked = goal(&missing, "closure.root").clone();
        let (final_index, reached) =
            reachable_names(&missing.loaded, &checked, &mut ClosureBudget::default()).unwrap();
        let claim_index = missing.loaded.files.len() - 1;
        missing.loaded.files[claim_index]
            .decls
            .retain(|decl| decl.name != Name::from_dotted("Claim.root"));
        assert!(matches!(
            provenance_refs(
                &missing.loaded,
                &checked,
                final_index,
                &reached,
                &mut ClosureBudget::default()
            ),
            Err(CheckError::DependencyClosureRefused(
                "dependency has no loaded provenance"
            ))
        ));

        let mut ambiguous = fixture();
        let checked = goal(&ambiguous, "closure.root").clone();
        let (final_index, reached) =
            reachable_names(&ambiguous.loaded, &checked, &mut ClosureBudget::default()).unwrap();
        let claim_index = ambiguous.loaded.files.len() - 1;
        let root = ambiguous.loaded.files[claim_index]
            .decls
            .iter()
            .find(|decl| decl.name == Name::from_dotted("Claim.root"))
            .unwrap()
            .clone();
        ambiguous.loaded.files[2].decls.push(root);
        assert!(matches!(
            provenance_refs(
                &ambiguous.loaded,
                &checked,
                final_index,
                &reached,
                &mut ClosureBudget::default()
            ),
            Err(CheckError::DependencyClosureRefused(
                "dependency has ambiguous loaded provenance"
            ))
        ));
    }

    #[test]
    fn provenance_refuses_same_store_and_foreign_store_type_handles() {
        let mut same_store = fixture();
        let checked = goal(&same_store, "closure.root").clone();
        let (final_index, reached) =
            reachable_names(&same_store.loaded, &checked, &mut ClosureBudget::default()).unwrap();
        let claim = same_store.loaded.files.last_mut().unwrap();
        let different_type = claim
            .decls
            .iter()
            .find(|decl| decl.name == Name::from_dotted("Claim.option_root"))
            .unwrap()
            .ty;
        claim
            .decls
            .iter_mut()
            .find(|decl| decl.name == Name::from_dotted("Claim.root"))
            .unwrap()
            .ty = different_type;
        assert!(matches!(
            provenance_refs(
                &same_store.loaded,
                &checked,
                final_index,
                &reached,
                &mut ClosureBudget::default()
            ),
            Err(CheckError::DependencyClosureRefused(
                "accepted provenance differs from environment declaration"
            ))
        ));

        let mut foreign_store = fixture();
        let checked = goal(&foreign_store, "closure.root").clone();
        let (final_index, reached) = reachable_names(
            &foreign_store.loaded,
            &checked,
            &mut ClosureBudget::default(),
        )
        .unwrap();
        let root_type = foreign_store
            .loaded
            .files
            .last()
            .unwrap()
            .decls
            .iter()
            .find(|decl| decl.name == Name::from_dotted("Claim.root"))
            .unwrap()
            .ty;
        let mut other_store = lean_kernel::ExprStore::new();
        let foreign_type = other_store.constant(&Name::from_dotted("Lib.Type"), &[]);
        assert_eq!(
            foreign_store.loaded.env.store.kind(root_type),
            other_store.kind(foreign_type)
        );
        assert_ne!(root_type, foreign_type);
        foreign_store
            .loaded
            .files
            .last_mut()
            .unwrap()
            .decls
            .iter_mut()
            .find(|decl| decl.name == Name::from_dotted("Claim.root"))
            .unwrap()
            .ty = foreign_type;
        assert!(matches!(
            provenance_refs(
                &foreign_store.loaded,
                &checked,
                final_index,
                &reached,
                &mut ClosureBudget::default()
            ),
            Err(CheckError::DependencyClosureRefused(
                "accepted provenance differs from environment declaration"
            ))
        ));
    }

    #[test]
    fn provenance_refuses_reordered_inductive_family_members() {
        let mut fixture = fixture();
        let checked = goal(&fixture, "closure.option").clone();
        let mut budget = ClosureBudget::default();
        let (final_index, reached) =
            reachable_names(&fixture.loaded, &checked, &mut budget).unwrap();
        let prelude = &mut fixture.loaded.files[0].decls;
        let none = prelude
            .iter()
            .position(|decl| decl.name == Name::from_dotted("Option.none"))
            .unwrap();
        let some = prelude
            .iter()
            .position(|decl| decl.name == Name::from_dotted("Option.some"))
            .unwrap();
        prelude.swap(none, some);
        assert!(matches!(
            provenance_refs(
                &fixture.loaded,
                &checked,
                final_index,
                &reached,
                &mut ClosureBudget::default()
            ),
            Err(CheckError::DependencyClosureRefused(
                "inductive family members are not co-located and ordered"
            ))
        ));
    }

    #[test]
    fn checked_goals_have_exact_chain_ordered_refs_and_zero_inclusive_counts() {
        let fixture = fixture();
        let cases = [
            (
                "closure.root",
                vec![
                    (0, 0),
                    (0, 1),
                    (0, 2),
                    (0, 3),
                    (0, 12),
                    (0, 13),
                    (0, 14),
                    (1, 0),
                    (1, 1),
                    (1, 2),
                    (1, 3),
                    (1, 4),
                    (1, 5),
                    (2, 0),
                    (3, 0),
                ],
                vec![
                    [0, 0, 0, 0, 2, 3, 2],
                    [1, 4, 0, 1, 0, 0, 0],
                    [0, 0, 1, 0, 0, 0, 0],
                    [0, 0, 1, 0, 0, 0, 0],
                ],
            ),
            (
                "closure.option",
                vec![
                    (0, 0),
                    (0, 1),
                    (0, 2),
                    (0, 3),
                    (0, 12),
                    (0, 13),
                    (0, 14),
                    (0, 30),
                    (0, 31),
                    (0, 32),
                    (0, 33),
                    (3, 1),
                ],
                vec![
                    [0, 0, 0, 0, 3, 5, 3],
                    [0, 0, 0, 0, 0, 0, 0],
                    [0, 0, 0, 0, 0, 0, 0],
                    [0, 0, 1, 0, 0, 0, 0],
                ],
            ),
            (
                "closure.nat",
                vec![
                    (0, 4),
                    (0, 5),
                    (0, 6),
                    (0, 7),
                    (0, 12),
                    (0, 13),
                    (0, 14),
                    (3, 2),
                ],
                vec![
                    [0, 0, 0, 0, 2, 3, 2],
                    [0, 0, 0, 0, 0, 0, 0],
                    [0, 0, 0, 0, 0, 0, 0],
                    [0, 0, 1, 0, 0, 0, 0],
                ],
            ),
        ];
        let mut observed_kinds = [false; 7];
        for (claim_id, expected_pairs, expected_counts) in cases {
            let checked = goal(&fixture, claim_id);
            let mut budget = ClosureBudget::default();
            let refs = refs_for(&fixture.loaded, checked, &mut budget).unwrap();
            let expected_refs = expected_pairs
                .into_iter()
                .map(|(file_index, decl_index)| DeclRef {
                    file_index,
                    decl_index,
                })
                .collect::<Vec<_>>();
            assert_eq!(refs, expected_refs, "{claim_id}");

            let summary = summarize_closure(&fixture.loaded, claim_id, &refs, &mut budget).unwrap();
            assert_eq!(summary.claim_id, claim_id);
            assert_eq!(summary.cardinality, refs.len(), "{claim_id}");
            assert_eq!(summary.files.len(), fixture.loaded.files.len());
            assert_eq!(
                summary
                    .files
                    .iter()
                    .map(|file| file.counts)
                    .collect::<Vec<_>>(),
                expected_counts,
                "{claim_id}"
            );
            assert_eq!(
                summary
                    .files
                    .iter()
                    .flat_map(|file| file.counts)
                    .sum::<u64>(),
                summary.cardinality as u64,
                "{claim_id}"
            );
            for file in &summary.files {
                let loaded_file = &fixture.loaded.files[file.file_index];
                assert_eq!(file.role, loaded_file.role.word());
                assert_eq!(file.digest, loaded_file.digest.hex());
                for (seen, count) in observed_kinds.iter_mut().zip(file.counts) {
                    *seen |= count != 0;
                }
            }
        }
        assert!(observed_kinds.into_iter().all(|seen| seen));
    }

    #[test]
    fn summary_budgets_accept_the_exact_limit_and_refuse_one_less() {
        let fixture = fixture();
        let checked = goal(&fixture, "closure.root");
        let maximum = ClosureBudget::with_limits(u64::MAX, usize::MAX);
        assert_eq!(maximum.work_limit, DEFAULT_CLOSURE_WORK_FUEL);
        assert_eq!(maximum.row_limit, MAX_CLOSURE_ROWS);

        let mut ample = ClosureBudget::default();
        let refs = refs_for(&fixture.loaded, checked, &mut ample).unwrap();
        let closure_work = ample.work_used;
        summarize_closure(&fixture.loaded, &checked.claim_id, &refs, &mut ample).unwrap();
        let exact_work = ample.work_used;
        let exact_rows = ample.rows_used;

        let mut exact = ClosureBudget::with_limits(exact_work, exact_rows);
        let exact_refs = refs_for(&fixture.loaded, checked, &mut exact).unwrap();
        summarize_closure(&fixture.loaded, &checked.claim_id, &exact_refs, &mut exact).unwrap();
        assert_eq!(exact.work_used, exact_work);
        assert_eq!(exact.rows_used, exact_rows);

        let mut low_summary_work = ClosureBudget::with_limits(exact_work - 1, exact_rows);
        let summary_refs = refs_for(&fixture.loaded, checked, &mut low_summary_work).unwrap();
        assert_eq!(low_summary_work.work_used, closure_work);
        assert!(matches!(
            summarize_closure(
                &fixture.loaded,
                &checked.claim_id,
                &summary_refs,
                &mut low_summary_work
            ),
            Err(CheckError::DependencyClosureRefused("work fuel exhausted"))
        ));

        let mut low_work = ClosureBudget::with_limits(closure_work - 1, exact_rows);
        assert!(matches!(
            refs_for(&fixture.loaded, checked, &mut low_work),
            Err(CheckError::DependencyClosureRefused("work fuel exhausted"))
        ));
        let mut low_rows = ClosureBudget::with_limits(exact_work, exact_rows - 1);
        assert!(matches!(
            refs_for(&fixture.loaded, checked, &mut low_rows),
            Err(CheckError::DependencyClosureRefused("row limit exceeded"))
        ));

        let mut with_unrelated = crate::dependency_closure_fixture::fixture();
        let mut baseline = ClosureBudget::default();
        let baseline_refs = refs_for(&fixture.loaded, checked, &mut baseline).unwrap();
        let unrelated = with_unrelated.loaded.files[1]
            .decls
            .iter()
            .find(|decl| decl.name == Name::from_dotted("Lib.unrelated"))
            .unwrap()
            .clone();
        let mut unrelated = unrelated;
        unrelated.name = Name::from_dotted("Lib.unrelated_scan_probe");
        with_unrelated.loaded.files[1].decls.push(unrelated);
        let mut scanned = ClosureBudget::default();
        let scanned_refs = refs_for(
            &with_unrelated.loaded,
            goal(&with_unrelated, "closure.root"),
            &mut scanned,
        )
        .unwrap();
        assert_eq!(scanned_refs, baseline_refs);
        assert_eq!(scanned.rows_used, baseline.rows_used + 1);
        assert_eq!(scanned.work_used, baseline.work_used + 1);
    }

    #[test]
    fn provenance_refuses_nonlocal_and_wrong_kind_goal_roots() {
        let mut nonlocal = fixture();
        let mut checked = goal(&nonlocal, "closure.root").clone();
        let proof_helper = Name::from_dotted("Proof.helper");
        nonlocal.loaded.files.last_mut().unwrap().goals[0].theorem = proof_helper.clone();
        checked.theorem = proof_helper;
        let mut budget = ClosureBudget::default();
        let (final_index, reached) =
            reachable_names(&nonlocal.loaded, &checked, &mut budget).unwrap();
        assert!(matches!(
            provenance_refs(
                &nonlocal.loaded,
                &checked,
                final_index,
                &reached,
                &mut budget
            ),
            Err(CheckError::DependencyClosureRefused(
                "checked theorem is not locally declared in the final Claim file"
            ))
        ));

        let mut wrong_kind = fixture();
        let mut checked = goal(&wrong_kind, "closure.root").clone();
        let definition = Name::from_dotted("Lib.unrelated");
        wrong_kind.loaded.files.last_mut().unwrap().goals[0].theorem = definition.clone();
        checked.theorem = definition;
        assert!(matches!(
            reachable_names(&wrong_kind.loaded, &checked, &mut ClosureBudget::default()),
            Err(CheckError::DependencyClosureRefused(
                "selected Claim goal root is not a theorem"
            ))
        ));
    }
}
