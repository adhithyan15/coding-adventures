# VER33w — ADL-003a checked Algorithm source view

**Specification only.** This defines an additive `warrant-grammar` API for a
future ADL-003a consumer. The API does not exist until separately implemented
and reviewed. It does not elaborate PIF, publish a model file, complete
ADL-004a, or create proof or trust evidence.

## 1. Purpose and boundary

ADL-003a needs a read-only view of the exact source AST after the existing
Warrant checker has successfully checked it. `CheckedWarrantModule` is a
summary: it sorts model and error maps, drops model bodies, and has no
expression types, resolved references, or source-order metadata. Reconstructing
those facts in a second checker risks disagreement with the checker that
accepted the source.

The view retains the exact borrowed `WarrantFile` and adds sidecar records from
that same checker run. It preserves all original AST nodes, including forms a
later K0 consumer may refuse. It is not an evaluator or lowering pass and does
not change source syntax or the accepted result of `check_warrant`.

The API is opt-in for `Profile::Algorithm` under VER33 §4. It accepts only an
Algorithm file that passes the existing checker. Existing `check_warrant`
behavior, including Pure-profile checks, remains unchanged. The view has no new
model-language, PIF-prefix, gate, policy, signature, authorization, G4, CVE,
or source-equivalence role.

## 2. Public entry points and errors

Add these public functions in `coding_adventures_warrant_grammar::checker`:

```rust
pub fn check_algorithm_source<'file, 'src>(
    file: &'file WarrantFile<'src>,
) -> Result<CheckedAlgorithmSource<'file, 'src>, AlgorithmSourceError>;

pub fn check_algorithm_source_with_limits<'file, 'src>(
    file: &'file WarrantFile<'src>,
    limits: CheckerLimits,
) -> Result<CheckedAlgorithmSource<'file, 'src>, AlgorithmSourceError>;
```

The first uses `CheckerLimits::default()`. Both check the exact `file` argument
using existing checker semantics, then return the checked source view from the
same successful pass. `AlgorithmSourceError` is closed:

```rust
pub enum AlgorithmSourceError {
    AlgorithmProfileRequired { span: (usize, usize) },
    Check(CheckerError),
}
```

The profile error reports the file span. A checker rejection is returned
unchanged as `Check`, including its code, kind, and span. View capture does not
add accepted syntax, checker-charged work, limits, or refusals. Metadata is
recorded alongside the checker operations that establish it. `check_warrant`
and its output are not changed.

## 3. Immutable source-bound view

Expose `CheckedAlgorithmSource<'file, 'src>` with private fields and only
read-only accessors:

```rust
pub struct CheckedAlgorithmSource<'file, 'src> { /* private */ }
pub struct ModelId { /* private; Clone + Eq within owning view */ }
pub struct TypeId { /* private; Clone + Eq within owning view */ }
pub struct BinderId { /* private; Clone + Eq within owning view */ }
pub struct ExpressionId { /* private; Clone + Eq within owning view */ }
pub struct CheckedModelSource<'file, 'src> { /* private */ }
pub struct CheckedTypeSource<'file, 'src> { /* private */ }
pub struct CheckedConstructorSource<'file, 'src> { /* private */ }
pub struct CheckedFieldSource<'file, 'src> { /* private */ }
pub struct CheckedBinderSource<'file, 'src> { /* private */ }
pub struct CheckedMatch<'file, 'src> { /* private */ }
pub struct CheckedMatchArm<'file, 'src> { /* private */ }
pub struct CheckedPattern<'file, 'src> { /* private */ }
pub struct CheckedPatternField<'file, 'src> { /* private */ }

impl<'file, 'src> CheckedAlgorithmSource<'file, 'src> {
    pub fn file(&self) -> &'file WarrantFile<'src>;
    pub fn summary(&self) -> &CheckedWarrantModule;
    pub fn models(&self) -> &[CheckedModelSource<'file, 'src>];
    pub fn model(&self, id: ModelId) -> Option<&CheckedModelSource<'file, 'src>>;
    pub fn checked_model(&self, id: ModelId) -> Option<&CheckedModel>;
    pub fn type_declarations(&self) -> &[CheckedTypeSource<'file, 'src>];
    pub fn type_declaration(&self, id: TypeId) -> Option<&CheckedTypeSource<'file, 'src>>;
    pub fn expressions(&self) -> &[CheckedExpression<'file, 'src>];
    pub fn expression(&self, source: &'file Expression<'src>) -> Option<&CheckedExpression<'file, 'src>>;
    pub fn expression_by_id(&self, id: ExpressionId) -> Option<&CheckedExpression<'file, 'src>>;
    pub fn matches(&self) -> &[CheckedMatch<'file, 'src>];
    pub fn match_for(&self, id: ExpressionId) -> Option<&CheckedMatch<'file, 'src>>;
    pub fn binders(&self) -> &[CheckedBinderSource<'file, 'src>];
    pub fn binder(&self, id: BinderId) -> Option<&CheckedBinderSource<'file, 'src>>;
}

impl<'file, 'src> CheckedModelSource<'file, 'src> {
    pub fn id(&self) -> ModelId;
    pub fn source_index(&self) -> usize;
    pub fn declaration(&self) -> &'file ModelDecl<'src>;
}

impl<'file, 'src> CheckedTypeSource<'file, 'src> {
    pub fn id(&self) -> TypeId;
    pub fn source_index(&self) -> usize;
    pub fn declaration(&self) -> &'file Declaration<'src>;
    pub fn resolved_source_type(&self) -> &ResolvedSourceType<'src>;
    pub fn constructors(&self) -> &[CheckedConstructorSource<'file, 'src>];
}

impl<'file, 'src> CheckedConstructorSource<'file, 'src> {
    pub fn identity(&self) -> ConstructorIdentity;
    pub fn source_index(&self) -> usize;
    pub fn source_name(&self) -> &'src str;
    pub fn parent_declaration(&self) -> &'file Declaration<'src>;
    pub fn result_type(&self) -> &Type;
    pub fn fields(&self) -> &[CheckedFieldSource<'file, 'src>];
}

impl<'file, 'src> CheckedFieldSource<'file, 'src> {
    pub fn source_index(&self) -> usize;
    pub fn source_name(&self) -> &'src str;
    pub fn resolved_type(&self) -> &Type;
}

pub enum ResolvedSourceType<'src> {
    Alias(Type),
    DataType(Type),
    ErrorFamily { source_name: &'src str },
}

impl<'file, 'src> CheckedExpression<'file, 'src> {
    pub fn id(&self) -> ExpressionId;
    pub fn model_id(&self) -> ModelId;
    pub fn role(&self) -> ExpressionRole;
    pub fn source(&self) -> &'file Expression<'src>;
    pub fn source_path(&self) -> &ExpressionPath;
    pub fn span(&self) -> (usize, usize);
    pub fn inferred_type(&self) -> &Type;
    pub fn resolution(&self) -> Option<&ResolvedReference<'src>>;
    pub fn type_use(&self) -> Option<&TypeUse>;
}

impl<'file, 'src> CheckedMatch<'file, 'src> {
    pub fn expression_id(&self) -> ExpressionId;
    pub fn target_expression_id(&self) -> ExpressionId;
    pub fn target_type(&self) -> &Type;
    pub fn arms(&self) -> &[CheckedMatchArm<'file, 'src>];
}

impl<'file, 'src> CheckedMatchArm<'file, 'src> {
    pub fn source(&self) -> &'file MatchArm<'src>;
    pub fn span(&self) -> (usize, usize);
    pub fn pattern(&self) -> &CheckedPattern<'file, 'src>;
    pub fn body_expression_id(&self) -> ExpressionId;
}

impl<'file, 'src> CheckedPattern<'file, 'src> {
    pub fn source(&self) -> &'file Pattern<'src>;
    pub fn arm_span(&self) -> (usize, usize);
    pub fn resolution(&self) -> &PatternResolution<'file, 'src>;
}

impl<'file, 'src> PatternResolution<'file, 'src> {
    pub fn kind(&self) -> PatternKind;
    pub fn constructor(&self) -> Option<ConstructorIdentity>;
    pub fn binder(&self) -> Option<BinderId>;
    pub fn fields(&self) -> &[CheckedPatternField<'file, 'src>];
}

impl<'file, 'src> CheckedPatternField<'file, 'src> {
    pub fn source_index(&self) -> usize;
    pub fn resolved_type(&self) -> &Type;
    pub fn pattern(&self) -> &CheckedPattern<'file, 'src>;
    pub fn binder(&self) -> Option<BinderId>;
}

impl ResolvedProjection {
    pub fn base(&self) -> &ProjectionBase;
    pub fn steps(&self) -> &[ProjectionStep];
}

impl<'file, 'src> CheckedBinderSource<'file, 'src> {
    pub fn id(&self) -> BinderId;
    pub fn model_id(&self) -> ModelId;
    pub fn source_name(&self) -> &'src str;
    pub fn resolved_type(&self) -> &Type;
    pub fn origin(&self) -> &BinderOrigin;
}

impl ExpressionPath {
    pub fn model_declaration_index(&self) -> usize;
    pub fn role(&self) -> ExpressionRole;
    pub fn child_ordinals(&self) -> &[usize];
}
```

The stored file reference is the exact original AST. View records borrow its
nodes; they do not own a second AST or store references into their own
allocations. `models()` contains function models only (`ModelDecl.body` is
`Some`); type aliases are exposed in `type_declarations()` as
`Declaration::Model` with `body == None`. This follows the checker's model/type
classification. Type declarations also include `Record`, `Variant`, and
`Error` declarations. Their constructor/field slices use source `Vec` order,
including `ErrorDecl.variants`; they are not reconstructed from sorted
`CheckedError.variants` or checker maps. A record has its one record
constructor; an error case has no fields.

All IDs are opaque view-local handles, not public integer tuples. Internally
each contains a private identity for its owning view and a `usize` ordinal;
the public API exposes neither component as a constructor. Lookup validates
the view identity and ordinal, returning `None` for foreign or invalid IDs and
never panicking. No `u16` or other new source-count limit is introduced.
Identity tokens are not serialized or compared across runs. Deterministic
source ordinals are the ordering data. Handle equality compares both the
private owning-view token and ordinal; handles can be cloned and compared
within a view, but are not stable identifiers across runs.

The view may own summary and sidecar vectors while borrowing the AST. It must
not use `unsafe`, a self-referential owned AST, or mutable public fields.

## 4. Expression occurrences and checker visitation

`CheckedExpression<'file, 'src>` records each expression occurrence actually
visited by the existing checker in Algorithm function bodies and parameter
refinements of function models (`ModelDecl.body == Some`). Expressions in
type aliases, examples, operations, claims, or other declarations remain in
`file()` and are still checked by the ordinary pass, but are outside this
sidecar's domain because they do not have a function `ModelId`. Each record
has a view-local `ExpressionId`, owning `ModelId`,
role, source path, immutable reference to the exact AST node, its AST span,
and checker-produced facts. Expression and match slices are ordered by their
source paths; binders use their lexical source-declaration order. The role is:

```rust
pub enum ExpressionRole {
    ModelBody,
    ParameterRefinement { parameter_index: usize },
}
```

Not every syntactic expression is visited. In particular, the current checker
can accept contextual `None` or `E.CASE` references without visiting optional
argument subtrees; a manually constructed AST can contain such a subtree too.
Do not walk or charge an ignored subtree merely to assign IDs. Preserve the
exact whole tree through `file()`. `expressions()` contains only visited
occurrences, and `expression(source)` returns `None` when that exact source
node was not visited or does not belong to this file. Lookup is by source-node
identity, not AST structural equality, so repeated equal subtrees remain
distinct occurrences:

```rust
pub struct ExpressionPath { /* private; model declaration, role, child ordinals */ }
pub struct CheckedExpression<'file, 'src> { /* private */ }
```

Paths are recorded as the checker visits nodes. Returned records are ordered
by source declaration, parameter-refinement/body location, then child path;
IDs are assigned in that order. No second recursive AST walk discovers
ignored children.
Absence from the sidecar asserts no type or resolution for that node; a later
emitter that requires unavailable facts must report its own source-located
unsupported diagnostic. The source-view API itself preserves checker
acceptance.

For deterministic paths, the model declaration index is the position in
`WarrantFile.declarations`; parameter-refinement roots precede that model's
body root, in parameter order. Child ordinals follow expression AST children
in source order: quantifier refinements then body, conditional
condition/then/else, match target then arm bodies, binary left/right, unary
operand, reference arguments, grouped inner expression, tuple/list elements,
and project base. Patterns are represented by checked-match metadata, not
expression child paths.

`inferred_type()` is the type computed by the checker for that occurrence.
Contextual expectation is only a hint; parent expressions may choose a
different effective join type after checking children. When the checker
establishes an effective type at a consuming edge, `TypeUse` records the
checker-produced source type, effective type, and optional relation:

```rust
pub struct TypeUse { /* private */ }

impl TypeUse {
    pub fn source_type(&self) -> &Type;
    pub fn effective_type(&self) -> &Type;
    pub fn relation(&self) -> Option<CheckedTypeRelation>;
}

pub enum CheckedTypeRelation {
    Assignable,
    NatToInt,
    FixedBytesToBytes,
    OptionCovariance,
    ResultOkCovariance,
}
```

These variants describe only a relation actually chosen by the checker at
that occurrence's parent edge. They are not inferred from an expected-type
hint, and do not assert any PIF coercion or term. If no distinct effective
type was selected, `type_use()` is `None`. This covers branch/list common
types as well as assignment relations without pretending every change is
`NatToInt`.

Each visited reference occurrence has at most one resolution:

```rust
pub enum ResolvedReference<'src> {
    Local { binder: BinderId },
    Model { model: ModelId },
    Constructor { constructor: ConstructorIdentity },
    ErrorVariant { constructor: ConstructorIdentity },
    Builtin { builtin: BuiltinReference<'src> },
    Projection { projection: ResolvedProjection },
}

pub enum BuiltinReference<'src> {
    Function { source_name: &'src str },
    Constructor(BuiltinConstructor),
}

pub enum BuiltinConstructor {
    BoolFalse,
    BoolTrue,
    OptionNone,
    OptionSome,
    ResultOk,
    ResultErr,
}

pub enum ConstructorIdentity {
    Source { type_id: TypeId, index: usize },
    Builtin(BuiltinConstructor),
    Tuple { arity: usize },
}

pub enum BinderOrigin {
    ModelParameter { parameter_index: usize },
    QuantifiedParameter { expression: ExpressionId, parameter_index: usize },
    MatchPattern { match_expression: ExpressionId, arm_index: usize, field_path: Vec<usize> },
}

pub enum PatternKind {
    Wildcard,
    Binder,
    Tuple,
    Constructor,
}

pub enum PatternResolution<'file, 'src> {
    Wildcard,
    Binder { binder: BinderId },
    Tuple { fields: Vec<CheckedPatternField<'file, 'src>> },
    Constructor {
        identity: ConstructorIdentity,
        fields: Vec<CheckedPatternField<'file, 'src>>,
    },
}
```

`BuiltinReference::Function` covers only names the current checker actually
recognizes as builtins. `List` is a type, not a source-level `Nil`/`Cons`
constructor ABI; the view must not invent such constructor resolution. A
same-spelled user name is classified by the checker, not by spelling alone.
An error constructor identity maps back to its source `ErrorDecl` and source
case index, not the lexical index used internally by coverage analysis.
Use one canonical encoding: a source ADT/record constructor reference is
`ResolvedReference::Constructor` with `ConstructorIdentity::Source`; `E.CASE`
is `ErrorVariant` with that source constructor identity and checker leaf type
`Type::ErrorVariant("E.CASE")`; and `Some`, `None`, `Ok`, and `Err` expression
constructors are `Builtin(BuiltinReference::Constructor(...))`. Their family
identity is the corresponding `ResolvedSourceType::ErrorFamily` or builtin
constructor tag. `Literal::Bool` is an expression literal, not a reference;
`Pattern::Bool` is a pattern constructor with `ConstructorIdentity::Builtin`.
`BuiltinReference::Function` is used only when the existing checker resolved
an actual accepted builtin function.

For both qualified binder references such as `r.field` and postfix
`Expression::Project`, report projection separately from a local/model
reference:

```rust
pub struct ResolvedProjection { /* private */ }
pub enum ProjectionBase {
    Binder(BinderId),
    Expression(ExpressionId),
}
pub enum ProjectionStep {
    TupleIndex(usize),
    RecordField { type_id: TypeId, constructor_index: usize, field_index: usize },
}
```

`ResolvedProjection` exposes its base and ordered steps through read-only
getters. For a qualified binder path, the base is that binder; for a general
postfix projection it is the base expression occurrence. The checker-resolved
field identity comes from the record declaration and field order. These
records do not claim that projection is in K0.

## 5. Binder and checked-match handoff

The view preserves checker scope identities without claiming kernel
de Bruijn indices. Source parameters, quantified binders, and match binders
receive opaque `BinderId`s. A binder record identifies its origin and owner
model; its source order is given by the parameter index or nested match
field path. Local references point to that ID.
Kernel indices are computed later by the lowering consumer from its actual
emission stack, including anonymous constructor field slots.
For `BinderOrigin::MatchPattern`, `field_path` records the ordered tuple or
constructor slots from the arm root to that binder; an empty path denotes a
binder for the whole scrutinee.

For each visited `Expression::Match`, `match_for(expression_id)` returns a
`CheckedMatch` containing the target occurrence ID and the checker-resolved
target type. Its arms are in source order. Each arm retains the original
`MatchArm`, arm span, and a recursive checked-pattern tree. Pattern nodes do
not all carry individual spans in the parser AST, so the tree exposes the
source `&Pattern` occurrence and enclosing arm span rather than inventing a
pattern span. The tree's resolution distinguishes wildcard, binder, tuple,
and constructor cases using the same checker decision that typed the arm.

The constructor-pattern form exposes its resolved `ConstructorIdentity` and
ordered field slots. Each slot contains its field index, resolved field type,
and the pattern information actually checked for that slot. Binder slots
contain their `BinderId`; tuple slots retain tuple indices. Pattern metadata
must preserve version-specific checker behavior rather than reclassifying an
AST node by shape.

For Version::V1, a wildcard slot such as `Some(_)` remains a slot with a
`Wildcard` resolution and no binder; it is not removed. V1 constructor payloads
are recursively checked, so nested patterns retain their checked tree. The
consumer can distinguish a nested pattern from a flat wildcard and hand nested
patterns to 003b as specified below.

Version::V0 has a legacy Option/Result payload path: for a checked `Some(p)`,
`Ok(p)`, or `Err(p)` arm, the existing checker does not recursively check `p`.
It binds that payload slot using the actual name selected by
`p.as_binder().unwrap_or("_")`. The view therefore records that slot as
`PatternResolution::Binder`, with `BinderOrigin::MatchPattern`, field path
`[0]`, the effective checker binder name (including the fallback `_`), and a
`BinderId` shared by the corresponding local reference. The pattern's
`source()` remains the exact original AST node, whether it was a wildcard, a
nested constructor, or another accepted form. No checked descendants or
semantic facts are fabricated for an uninspected nested subtree. This preserves
legacy checker semantics; it does not claim that the V0 subtree was validated
as a nested pattern.

In particular, V0 `Some(Wild)` and `Some(Some(z))` both retain their original
source trees but have the legacy effective payload binder `_`; a body reference
to `z` remains rejected by the checker. If `_` is already occupied in the
scope, the checker's existing duplicate-binder diagnostic remains authoritative.
The V1 `Some(_)` case is different: it is a wildcard slot with no binder.

For a tuple pattern, `constructor()` returns
`Some(ConstructorIdentity::Tuple { arity })`; non-binder patterns return
`None` from `binder()`. Bool, Option, Result, user ADT, record, and
error-case identities are only supplied when recognized by this checker.
For a bare `Pattern::Ctor`, classification as a constructor or fresh binder
comes from checker context; it must never be recomputed using `as_binder`
alone. `Pattern::Bool` resolves as a Bool constructor, and numeric patterns
are absent from this AST. Preserve nested patterns even where ADL-003a later
refuses them. ADL-003a must not silently lower a nested pattern as a flat
constructor arm; its consumer reports the source-located 003b handoff. 003b
owns later pattern compilation and its diagnostic behavior, not this
source-view API.

This handoff provides enough checked identity and slot order for a consumer to
avoid re-resolving names and to preserve `_` slots. It does not expose
PIF/kernel binder indices or turn every accepted pattern into K0 syntax.

## 6. Required invariants

1. Only the two functions in §2 construct this view. There is no API pairing a
   standalone `CheckedWarrantModule` with another AST, and no second typechecker.
2. Existing checker acceptance, diagnostics, limits, and Pure-profile behavior
   remain authoritative. Sidecars are collected as part of the same check;
   unvisited AST occurrences remain in `file()` and have no sidecar record or
   fabricated facts.
3. The view retains the exact input AST, source spans, source order, and
   checker classifications. It must not derive constructor order from
   `BTreeMap`/`BTreeSet` data or re-resolve names from spelling.
4. IDs are opaque and view-scoped. Foreign or invalid IDs return `None` from
   lookups; no new finite integer cap is imposed.
5. The view is read-only, borrows the exact AST for its lifetime, and uses no
   self-reference or `unsafe`.
6. A failed checker pass returns `Err` and no view. A Pure-profile file returns
   `AlgorithmProfileRequired` from the new API while ordinary `check_warrant`
   behavior for the same file remains unchanged.

## 7. K0 handoff, not elaboration

The eventual ADL-003a consumer uses this view for its separately specified K0
lowering. Acyclic forward source calls are valid and are emitted
dependency-first with source-order ties; “earlier model” means earlier in that
emitted dependency order, not earlier in the source file (VER04 §1, VER04d
§2.3, VER33 §§4.1/5.7). The opt-in Algorithm profile does not alter Pure or
ordinary checker/generator behavior.

The 003a/003b boundary is unchanged: 003a handles already-exhaustive explicit
constructor arms with one arm per constructor, fresh-variable or `_` fields,
and the existing nondependent constructor recursor mapping. Nested match
expressions in arm bodies are distinct from nested patterns. Final `_`
expansion, nested-pattern compilation, and generalized projections remain
003b work. Recursive models remain outside 003a (ADL-050/051). Unsupported
input remains present in the view for a later consumer diagnostic; this API
adds no refusal.

The view does not decide whether a node is in K0. `List<T>` is a supported K0
type while List helpers belong to L4; `fixed<N>` remains K1; and the current
B8 prefix has no division helper ABI. Those are consumer/layer questions, not
changes to checker acceptance.

## 8. Tests for the API implementation

Keep existing `check_warrant` tests and Pure-profile behavior unchanged. Add
focused tests proving:

* the same AST yields the same `CheckedWarrantModule` as ordinary
  `check_warrant`; every checker-visited expression in a function model body
  or its parameter refinements is represented, while other declarations
  remain in `file()`; an ignored contextual argument subtree remains there
  too, and lookup for its node returns `None` without deep-walking or charging
  it;
* inferred types are checker-produced, while effective type-use relations
  reflect parent joins/conversions (including Nat-to-Int and fixed-bytes to
  bytes) without mutating the AST or treating contextual hints as results;
* model/type/expression and constructor order follows source order, including
  acyclic forward model calls, aliases, reversed constructor references, and
  error variants whose lexical order differs from source order;
* Bool/Option/Result and user constructors receive the correct resolved
  identities, while `List` does not acquire invented `Nil`/`Cons` identities;
* qualified binder and postfix projections are represented distinctly from
  local/model references, with record field and tuple slot order preserved;
* checked-match metadata agrees with checker decisions for constructor versus
  binder names, nested patterns, Bool/Option/Result/error/ADT patterns, and
  `Some(_)`; anonymous fields keep their slots and binder references remain
  linked by identity without claiming kernel indices;
* Version::V0 `Some(Wild)` and `Some(Some(z))` preserve their exact nested
  source while exposing the legacy effective `_` payload binder and its linked
  local reference; a nested-body reference to `z` and an already-occupied `_`
  still produce the existing checker errors. Version::V1 `Some(_)` instead
  exposes a wildcard slot with no binder;
* profile errors, checker diagnostics, and custom `CheckerLimits` are
  preserved; view-local lookups reject handles created by another view;
* the view borrows the exact AST, exposes no mutable references, and retains
  unsupported K0 forms without changing ordinary checker acceptance.

These tests establish only the checker-to-consumer source-view contract. They
do not exercise a PIF writer, kernel reader, printer, model-file KAT, goal
emitter, differential elaborator, or any release decision.
