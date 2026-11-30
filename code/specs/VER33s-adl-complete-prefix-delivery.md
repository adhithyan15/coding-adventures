# VER33s — complete-prefix delivery for the initial ADL arithmetic layers

**Status:** repository source and candidate-fixture delivery procedure. This document changes only
when reviewed arithmetic source and its unsigned candidate fixtures may land. It does not change
VER32 PIF bytes or semantics, VER33 equations, producer APIs, proof obligations, or authority.

**Parents:** [VER33](VER33-warrant-algorithm-definition-language.md) §5.2, §5.4, §5.5 and §5.10;
[VER32](VER32-proof-interchange-format.md) §3.7 and E2; [VER33p](VER33p-adl-int-beq-publication.md),
[VER33q](VER33q-adl-int-additive-publication.md), and
[VER33r](VER33r-adl-int-multiplicative-publication.md). The standalone contracts retain their
original parent-on-main publication conditions. This is an additional, bounded route for delivering
the initial arithmetic prefix without waiting for later unrelated layers.

## 1. Eligibility and scope

The route becomes usable only after this VER33s specification is adopted on `main`, Core #20406 is
verified on `main`, and normative arithmetic mapping `.5a` is on `main`. All other lane dependencies
and release conditions still apply,
including ADL-001a, complete ADL-004a before ADL-003a, VER31 §13 owner adoption, PIF-020, and the
applicable PIF role/rules pins. This route does not supply or waive those conditions.

The target is the complete physical prefix through either B5 or B6:

- **B3 input prefix:** `prelude.pif`, `adl-core.pif`, `adl-nat.pif`.
- **B4:** B3 plus the single complete `adl-int.pif`.
- **B5:** B4 plus the single complete `adl-int-additive.pif`.
- **B6:** B5 plus the single complete `adl-int-multiplicative.pif`.

A candidate's earlier prefix files must either already be verified byte-for-byte on `main`, or be
introduced as earlier, separately attributable source/test commits in the same fresh-main PR. For
the latter case, the PR includes only the reviewed owned content needed for this arithmetic prefix;
it does not merge an old warehouse branch or its ancestry, mass-delete or copy unrelated files, or
replace whole registries. Each source/test commit remains individually reviewable and records its
candidate digest, candidate-owned test result, and the exact prefix it consumed. No partial stable
PIF file or CLI mode may precede the same commit that adds that file with its exact consumer route.

This is a repository-source and unsigned-fixture path only. It does not create role pins, rules
pins, signatures, certificates, sign-off, model authorization, G4, faithfulness, or release
admission. The fixture bytes, ordered full imports, immutable base and all prior canonical PIF
bytes remain exactly as specified by VER32 and the parent contracts.

## 2. Review commits and landing PR are different boundaries

Use the separately attributable review stages already specified by the parent contracts:

1. **Nat A/B:** reviewed Nat producer/equations and tests, then its complete fixture with the
   corresponding CLI/consumer route.
2. **Int A/B:** `.4a.1` producer/equation checks, then `.4a.2` complete fixture with its CLI and
   consumer route.
3. **Add A1/A2/B:** `.5b` test-only helpers/checks, `.5c` complete in-memory producer, then the
   complete additive fixture with its CLI and route.
4. **Mul A/B:** complete in-memory multiplicative producer/checks, then the complete multiplicative
   fixture with its CLI and route.

These commits are review boundaries, not separate landing PRs. Each commit must build on the exact
preceding candidate bytes and run its own candidate-owned suite at that commit. The later CLI stage
reserves only the mode token it introduces; an unshipped future mode remains an ordinary legacy
filename until its own fixture-and-route commit. The existing `./--mode` legacy path behavior,
invalid-arity-before-open behavior, and all prior CLI behavior remain required.

A single fresh-main PR may contain the complete reviewed B3..B6 suffix. Its ordered content
commits must preserve each stage's source and test provenance; the artifact commit for each layer
must include its exact PIF and matching CLI/consumer route atomically. At final PR head, rerun the
whole available prefix: reader/printer and kernel checks for every declaration, independent
expected types, ground and forgery controls, footprints, import order, byte KATs, CLI behavior,
Go consumer routing, registry/sync and corpus checks. Reconcile any intervening main changes with a
normal merge and rerun affected checks and reviews. The root owns one delivery PR and records the
mapping from stage commit/tree/hash/test ledger to actual merged HEAD/tree/bytes, including any
squash mapping.

## 3. Select the largest complete reviewed prefix

Deliver B6 if its producer and atomic fixture/CLI/consumer stage are complete, reviewed, and pass
all required checks. Otherwise deliver the maximal complete B5 prefix. Do not delay a ready B5
release waiting for later multiplicative work. Never publish an incomplete physical file or split
a layer's fixture from its consumer route to claim an earlier prefix.

The actual landing PR must be based on freshly fetched current `main`. If main advances during
preparation, merge it normally, preserve both reviewed intents, then rerun the affected checks and
exact-head review. Before publication, independent technical and security review plus all
protected CI checks apply to the exact final PR head. After merge, verify the actual main commit and
tree against the reviewed stage records and fixture hashes; a successful local candidate test is
not a merge, pin, admission, or release receipt.

## 4. Boundaries remain unchanged

This route does not alter VER32 wire format, byte ordering, import roles, aggregate or fold rules;
VER33 definitions or equations; any public API, error precedence, or proof construction; or any
existing authorization/signature requirement. It is limited to the initial ADL arithmetic layers
listed in §1. It grants no generic exception for B7/B8, ADL-020, later helpers, or any other
candidate prefix. Any broader delivery rule requires a separately reviewed specification change.
