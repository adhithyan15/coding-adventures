# VER33d — ADL-020.3b Checked-Goal Dependency-Closure Diagnostic

**Status:** Acceptance proposal only; pending VER33 owner, Astra, and security review.
This is an optional diagnostic extension to ADL-020.3a at the reviewed 3a head. It does not
alter the ADL-020.2 contract, certify a claim, authenticate a signer, or evaluate rule pins.

## Scope and selection

The only new option is `--dependency-closure <claim-id>`. It is legal only together with the
exact `--control-binding-diagnostic` mode and its existing required inputs. Without this
option, 3a behavior and output are byte-for-byte unchanged. The existing control and goal
checks must all finish successfully first. The id must select exactly one `CheckedGoal` from
the final Claim file; an unknown id or a goal not rooted in that file is refused. The closure
root is that checked theorem, never a producer-supplied name or report row.

## Closure over accepted declarations

Compute the closure from the actual `Loaded` environment and accepted declarations, not from
PIF text, claim hints, or the axiom-only `Footprinter`. An internal functional API is
`checked_goal_closure(&Loaded, &CheckedGoal, &mut ClosureBudget) -> Result<Vec<DeclRef>>`,
where each `DeclRef` identifies the exact chain `file_index` and in-file `decl_index`. Include
the root declaration. Use iterative worklists and visited sets for both names and expression
nodes; legal family cycles terminate and every reached owner appears once.

The root must be the exact local `Theorem` accepted in the final `Claim` file. For every
reached entry, verify that `Loaded.files[file_index].decls[decl_index]` matches the actual
environment declaration on full `Name`, seven-way kernel declaration kind, and same-store
type expression. Missing, duplicate, or mismatched provenance refuses the request.

For each reached declaration, traverse its type and, for Definition, Theorem, and Opaque,
its value; an Axiom contributes its type. An Inductive contributes its ordered constructors
and recursor. A Constructor contributes its owning inductive. A Recursor contributes its
owner, every rule's constructor, and each rule RHS. Resolve names against every actual
`Loaded.files` declaration, preserving full `Name` components (including numeric components),
and refuse missing or ambiguous owners. After collecting reachable names, scan actual
declaration provenance across the complete loaded chain once, including unrelated entries,
then return each reached `(file_index, decl_index)` once.

Validate each reached family once: its inductive, ordered constructors, and recursor must be
accepted in the same `LoadedFile`; their names and order must match kernel family metadata.
Each constructor's owner, ordinal, and parameter count must agree with that family; its
`num_fields` must equal the non-parameter Pi binders in its checked type. The recursor's owner
and parameter, index, and minor counts must agree; each ordered rule must match its constructor
and field count. `num_fields` is a count, not a declaration; a rule RHS is traversed as an
expression and never as a pseudo-declaration.

Expression traversal follows constants and child expressions in applications, lambdas, pi
types, lets, and projections; a projection also contributes its structure name and operand.
`BVar` is a leaf; unexpected `FVar` or literal expressions refuse this diagnostic profile.
Binder names, binder annotations, universe levels, and variable indices are not global-name
edges. A reachable expression/declaration form that the closure walker cannot classify
fails the whole request without partial output. Current kernel reader paths do not admit
projection or mutual-group syntax; this diagnostic adds no such reader feature.

## Bounded diagnostic output

Use a gate-owned, locally lowerable work fuel (default 1,000,000 units) and a 1,000,000-row
maximum. Charge before admitting names, expressions, edges, family members, or provenance
entries, including unrelated entries scanned to build exact ownership. Accounting is checked
before queue/set growth; exhaustion, missing/ambiguous ownership, or unsupported input
refuses without any closure projection. This is a diagnostic work bound, not a process CPU,
heap, or whole-chain validation limit.

On complete success, add only a clearly scoped `dependency-closure-diagnostic` object to the
existing diagnostic report: selected claim id, closure cardinality, and per-chain-file counts
for the seven kernel declaration kinds (axiom, definition, theorem, opaque, inductive,
constructor, recursor). Include zero counts for every file/kind pair; all counts must sum to
the closure cardinality. Counts derive from exact `DeclRef`s and are emitted in chain order.
Do not add declaration rows, dependency wire encodings, type digests, registry decisions,
authentication fields, certificate identifiers, or authorization claims.

## Acceptance tests and limits

Use real prelude/library/proof/claim chains to cover a root, an unrelated declaration, hidden
opaque and definition bodies, and an axiom reached through its type. Exercise Nat and Option
family cycles, constructor ownership, recursor rules/RHS dependencies, string `"3"` versus
numeric `3`, and binder/universe-name non-edges. Verify exact per-file/per-kind counts and
unique references. Test missing claim ids, missing/ambiguous owners, unsupported input,
unrelated-owner-scan exhaustion, exact budget success, one-unit-over refusal, and no partial
output. Include tests for root ownership/kind, same-store accepted-type agreement, family
metadata consistency, all-file zero counts, and count/cardinality equality. The no-option 3a
report remains unchanged. Later verifier work owns encoded dependency rows, type digests, registry policy, authentication, and accepted-certificate decisions.
