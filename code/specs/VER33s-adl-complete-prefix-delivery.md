# VER33s — complete-prefix delivery for the initial ADL arithmetic layers

**Status:** procedure for delivering reviewed arithmetic source and unsigned candidate fixtures.
It changes no VER32 PIF bytes or semantics, VER33 equations, producer API, proof obligations, or
authority requirement.

**Parents:** [VER33](VER33-warrant-algorithm-definition-language.md) §5.2, §5.4, §5.5 and §5.10;
[VER32](VER32-proof-interchange-format.md) §3.7 and E2; [VER33p](VER33p-adl-int-beq-publication.md),
[VER33q](VER33q-adl-int-additive-publication.md), and
[VER33r](VER33r-adl-int-multiplicative-publication.md). Those standalone contracts keep their
original main-parent timing. This specification adds a bounded delivery route for the initial
arithmetic prefix.

## 1. Eligibility and scope

This route is usable only after VER33s itself is adopted on `main`, Core #20406 is verified on
`main`, and normative arithmetic mapping `.5a` is on `main`. These are the only eligibility
conditions introduced by this delivery amendment for this source/fixture path. Each stage must also
pass the candidate-owned checks at its content commit, and the final PR head must pass the full
checks in §2. These conditions do not waive or defer independent gates:
ADL-003a still requires ADL-001a and full ADL-004a; PIF-020 remains subject to its own VER31 §13
owner-adoption gate; later admission still requires its applicable role/rules pins, real keys,
signatures and G4 evidence. These independent gates are not new repository-source eligibility
conditions.

The layer sequence is B3 input prefix `[prelude.pif, adl-core.pif, adl-nat.pif]`, then B4 after
`adl-int.pif`, B5 after `adl-int-additive.pif`, and B6 after `adl-int-multiplicative.pif`. A delivery
is one **contiguous missing suffix** extending the byte-verified prefix already on `main`; it ends
at B5 or B6. Define that selected missing suffix once; there are no gaps or skipped layers. The
earlier files needed for it must already be verified byte-for-byte on `main` or be introduced by
earlier, separately attributable owned-content commits in the same fresh-main PR. The selected
endpoint is the maximal complete reviewed prefix available: B6 when complete and reviewed,
otherwise B5. Do not wait for future B6 work when B5 is ready.

A same-PR candidate must contain only the reviewed owned content needed for this suffix. Do not
merge old warehouse ancestry, use blanket checkout/reset operations, mass-delete or shadow-copy
unrelated files, or replace whole registries. No partial stable PIF or CLI mode may precede the content commit that adds that
physical file together with its exact CLI/consumer route. Preserve all canonical predecessor bytes,
full ordered imports and the immutable base.

This is repository source and unsigned-fixture delivery only. It adds no role pin, rules pin,
signature, certificate, sign-off, model authorization, G4, faithfulness result, or admission.

## 2. Review commits and landing PR are different boundaries

Keep the existing, separately attributable stage boundaries:

1. **Nat `.2`:** the existing atomic producer/equation plus fixture/CLI/consumer-route item. Keep
   it as that single reviewed item; do not split it into new Nat A and B milestones.
2. **Int `.4a.1/.4a.2`:** producer/equation checks, then the complete fixture with CLI and consumer
   route.
3. **Add `.5b/.5c`:** A1 test-only helpers/checks, A2 complete in-memory producer, then the complete
   additive fixture with its CLI and route.
4. **Mul `.5d`:** complete in-memory producer/checks, then the complete multiplicative fixture with
   its CLI and route.

These are reviewable source/test content commits, not separate landing PRs. Each check runs at the
content commit that introduces it and consumes the exact earlier prefix available there: for
example, A1 helper tests run when A1 is introduced, the complete additive generator checks run when
A2 is introduced over the exact B4 bytes, and fixture/CLI/route tests run with their atomic Stage B
content. Do not require a check for a later helper or file at an earlier commit where it does not
yet exist. Later commits rerun checks applicable to their expanded prefix; the final PR head reruns
all applicable complete-prefix checks.

At every stage, record the original accepted review commit and tree (which may be an accepted
merge head) and the new non-merge owned-content commit and tree. Record the owned delta and exact
byte identity, or separately review and record any integration difference. Also record exact ordered
input-file digests, candidate output digest where applicable (including the ephemeral A1 output),
and candidate-owned commands/results. For fixture commits, record the stable output hash and
consumer-route tests. Map each reviewed and delivered tree, its test tuple, and its fixture bytes to
the landing PR commit/tree and, after merge, actual main HEAD/tree, including any squash mapping.
Only main refreshes use normal merges; do not carry warehouse branch ancestry. A later source commit
must not replace the provenance record for its earlier prefix.

A single fresh-main PR may contain the selected contiguous missing suffix defined in §1. Each
fixture commit remains atomic with its associated route. Test the mode token introduced at its
own stage: an unshipped future bare token is a legacy filename then; when a later stage introduces
that mode, its own tests replace the earlier “unknown filename” expectation. The final CLI suite
checks all shipped modes and does not require a shipped token to remain a legacy path. Preserve the
explicit `./--mode` path and invalid-arity-before-open behavior.

At the final PR head, rerun the whole available prefix: reader/printer and kernel checks for every
declaration, independent expected types, ground and forgery controls, footprints, import order,
byte KATs, CLI behavior, Go consumer routing, registry/sync and corpus checks. If main advances,
refresh it with a normal merge, preserve both reviewed intents, and rerun affected checks and
reviews. One root delivery owner coordinates the PR. Independent technical and security review of
the exact final head must pass before push; after push, all protected CI must pass on that same head
before landing. Any changed head requires affected checks and exact-head reviews again.
After merge, verify actual main HEAD/tree and fixture bytes against the provenance ledger, including
any squash mapping.

## 3. Complete-prefix choice

Deliver B6 only if its producer, atomic fixture/CLI/consumer commit, and required checks are complete
and reviewed. Otherwise deliver the maximal complete B5 prefix. Never publish an incomplete
physical file or separate a layer's fixture from its route to claim an earlier prefix.

## 4. Boundaries remain unchanged

This route does not alter VER32 wire format, byte ordering, import roles, aggregate or fold rules;
VER33 definitions or equations; any public API, error precedence, or proof construction; or any
existing authorization/signature requirement. It is limited to the initial ADL arithmetic sequence
in §1. It grants no generic exception for B7/B8, ADL-020, later helpers, or any other candidate
prefix. Any broader delivery rule requires separate review.
