# VER33v — ADL-004a completion and K0 prerequisites

**Status:** Clarifying crosswalk. It defines how the existing ADL-004a dependency is evaluated;
it does not mark ADL-004a complete, authorize K0 implementation, or claim a receipt or release
result is present.

## 1. Purpose and scope

VER33 §11 and the authoritative backlog make complete ADL-004a a prerequisite for ADL-003a's
K0 elaborator. This note defines what “complete” means for that dependency and separates three
questions that must not be conflated:

1. Did the finite helper candidate and its assigned, nondeferred checks pass together?
2. May private K0 preparation use a reviewed complete candidate, or may public source be
   published against dependencies actually on `main` with fresh checks?
3. Has an owner-governed release adopted the exact prefix under VER32?

This crosswalk adds no helper, ABI, declaration, goal, file format, grammar, model, source
lowering rule, authorization, or release authority. It preserves the existing broad allow-list
obligation. Candidate role/digest conformance is structural test evidence; it is not governed
release admission.

## 2. Candidate-completion evidence

ADL-004a is complete for its dependency edge only when a single reviewed candidate satisfies all
of these existing contracts together:

- The finite B3–B8 prefix is regenerated from its exact ordered input bytes. B8 is the adopted
  `adl-core-support.pif` with exactly six interleaved groups and 21 declarations: six
  Definitions, each immediately followed by its 2/2/2/4/4/1 immediate Theorems. No new group or
  one-file-per-helper policy is implied. The exact names, ABIs, constructor/equation laws,
  universe parameters, binder visibility and order are those already adopted in VER33 §5.2,
  VER33i and the reviewed member specifications.
- The combined B8 acceptance in VER33i §4 passes on that candidate: deterministic output and
  byte identity; exact prefix imports and physical order; independent complete types for all 21
  declarations; raw PIF declaration/binder checks; reader/kernel checking; empty footprints;
  printer round trip; specified grounds, refusal controls and forged-equation controls. A
  subset of member tests, or a private member file tested alone, does not stand in for this
  combined acceptance.
- Every reflection or immediate-law check already assigned to ADL-004a and not explicitly
  deferred to ADL-008a passes against the same candidate. This includes the assigned Nat and Int
  reflection/Claim checks in primary VER33 §5.10; the Bool reflection/Claim contracts in VER33e
  and VER33j; the B8 role/replay acceptance in VER33k; and the common-base contract in VER33l.
  Each retains its distinct chain and obligations. The M `.7h` item checks its two transient
  `AdlProof.ite_false` and `AdlProof.ite_true` laws. It creates no durable theorem file or Claim.
  The `Option`, `Result` and `Prod` universal `beq_spec` laws explicitly deferred to ADL-008a
  are not pulled into ADL-004a completion by this note.

These are acceptance criteria, not a statement that they have passed. In particular, the B8
candidate is not asserted to be on `main` here, and common-source acceptance remains its own
reviewed work.

## 3. Keep candidate conformance, controls, and release admission distinct

The K role/replay check in VER33k is a specific ten-file singleton Bool exercise: first observe
the regenerated eight-file B8 + ProofSide + Claim chain without an allow set, then replay that
same chain with the parsed candidate allow set. Its checks include the singleton goal binding
CTE, empty footprint, goal aggregate
`6e5f51583d6b2871f7fd68f0e47446c8d803bd3dcdfad1882b30ce54a6411727`, and full-chain fold
`114492b6c9db7c32ac4c83498e984b2c620ff43b5cdb2d2823d3195010d1a0d6`. The no-allow observation
and parsed-allow replay are both required for that check. Neither an eight-file N1 control
stage nor the fifteen-file N2 replay in VER33n substitutes for K; N1 and N2 have their own
separate two-stage acceptance.

The candidate role/digest and rules-base byte checks in VER33k/VER33n are opt-in conformance
checks. They neither execute the incomplete rules subsection nor create default trust,
authorization, a governed release allow-list entry, a sign-off, or a signature. A release that
adopts the exact prefix remains governed by VER32, including its role-qualified ordered base and
complete rules/profile and goal requirements. Passing candidate tests cannot discharge that governance.

## 4. Private preparation and public source

Read-only K0 design may inspect these contracts and candidate snapshots before completion; no
separate “ADL-004a complete on main” marker is introduced. Private K0 implementation or
preparation requires a reviewed complete candidate and ADL-001a, as the ADL-003a backlog row
states. This crosswalk defines that dependency interpretation only: it does not mark the criteria
in §2 as passed or authorize implementation.

Public source publication is a separate delivery decision. It requires the exact source
parents on `main`, fresh checks against that tree, and any source-specific acceptance in the
applicable stage contracts. Private candidate review is not a substitute for those checks.

VER33n governs its own two stages: candidate control-file/Rust/Go routing first, then the common
proof/Claim chain and ordinary CLI replay. Both are required for VER33n acceptance. Neither
stage is added here as an ADL-003a prerequisite. The broader ADL-003a dependency remains complete
ADL-004a and ADL-001a, as written in VER33 §11 and the backlog.

## 5. Explicit exclusions

This crosswalk does not add the deferred ADL-008a reflection laws, full-model G4, an independent
elaborator or differential, source lowering or lifters, production key admission, a new helper
law, or a new source-equivalence claim as an ADL-003a/K0 gate. It does not weaken the existing
allow-list requirement or authorize release of an incomplete candidate. Read-only K0 design
work is distinct from implementation; completion evidence still has to be assembled and
reviewed before the dependency can be treated as satisfied.

**References:** VER33 §§5.2, 5.4, 11; VER33e, VER33i, VER33j, VER33k, VER33l, VER33m, VER33n;
VER32 §§3.7, 3.9, 8.3; [authoritative ADL backlog](VER-BACKLOG.d/warrant-adl.md).
