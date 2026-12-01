# VER31c — PIF-020 Owner Adoption Handoff (Proposal)

**Status: proposal only; no PIF-020 amendment is adopted by this document.** This is a
handoff for the owner to decide whether, and on what exact terms, to adopt the amendments
already drafted in [VER31 §13](VER31-tiered-release-standard.md#13-amendments-proposed-2026-11-25-pif-020-adl-006b-pending-owner-signature).
Until an explicit owner adoption is completed through the governed process in VER31 §13.8,
VER31 §13 remains proposed and pending signature, sections 1–12 remain in force, and the
production PIF-020 gate remains **UNSTARTED**. This proposal changes no gate, bucket, key,
signature, or admission behavior. Once adopted, verifier implementation may begin; missing
policy or failed runtime checks block admission but do not undo the adoption or reset completed
implementation work to UNSTARTED.

## 1. Existing contract and boundary

The draft in VER31 §13.1 adopts the `pif-signoff 1` bytes fixed by
[VER32 §3.9](VER32-proof-interchange-format.md#39-the-gates-control-files-and-the-pinned-byte-layouts),
with its aggregate from VER32 §8.3. It has no signer or date field. The detached signature
covers the exact bytes of the complete sign-off, including roles, base fold, all goal lines,
rules digest, profile, and aggregate. VER31 §13.1 proposes the existing namespace
`coding-adventures-statement` and identifies the signer with `ssh-keygen -Y find-principals`.
VER31 §9.1 supplies the main-branch signer history, allowed namespace, hardware-key type,
and user-presence/user-verification checks. VER31 §9.6 treats the signer chain and bucket
file as trust roots.

Before release admission, reconcile the VER31 §13.1 example with VER32 §3.9/E8. The signed base
must use the full ordered, role-qualified sequence: `prelude`, zero or more `adl`, zero or more
eligible `library`, then at most one `model`, then optional `axioms`; it cannot contain `proof`
or `claim`. No role may be dropped because the short VER31 example omitted it. For nonempty
goal sets, `pif-signoff 1` contains exactly one `rules` digest and one `profile` (`adl` or
`plain`), one unique valid row for each goal, and the complete `goals-sha256` aggregate. The
existing v1 parser/resolver defines its syntax and byte bounds: do not invent a goal-row order,
reject a valid control-field order, or tighten digest spelling beyond VER32 §3.9. The physical
base-role order and each PIF import order remain enforced by their existing contracts. A
signer/date field is not added to v1; that requires a separately specified version.

This handoff concerns authentication and complete rechecking, not whether a model or source
is faithful. The detached signature covers the exact complete sign-off bytes; its
`base_environment_sha256` binds the ordered base fold. Neither the base files nor proof-side or
Claim-file bytes are signed by that detached signature. A valid sign-off can close only the
applicable bucket-(b) ids listed by VER31 §13.1. It never closes bucket-(c) ids or substitutes
for a proof.

## 2. Owner decisions and timing

Before implementation, the owner must adopt the amendment and signer-authority mechanism in
items 1–2 through the governed process. Items 3–4 apply to a concrete release attempt and do
not block verifier coding. None is inferred from this proposal, a passing test, an unsigned file,
or a prior branch result.

1. **Governed adoption.** Adopt/revise/defer the precise VER31 §13 amendments by approving the
   governed amendment PR as described in §13.8. If only §13.1 is adopted, record that exact
   scope in a governed amendment;
   do not infer adoption of §13.2–13.7. Any changed sign-off bytes, namespace, or signer field
   needs its own reviewed spec change before implementation. Keep v1's no-signer/no-date rule.
2. **Trust authority.** Adopt the existing current-main `.github/release-signers` history and
   signed-transition mechanism as authority for the existing namespace. Do not create another
   PIF ACL when adopting this chain. The current snapshot may have no usable signer during
   implementation; the verifier must fail closed in that state. A current owner-authorized
   FIDO2 key in the trusted policy is an admission prerequisite, not a coding prerequisite.
3. **Admission artifacts.** For a release attempt, the owner selects and reviews the immutable
   signed base, eligible role-qualified allow-list, `pif-rules 2`, profile, and required goals.
   The independent judge retains and rechecks the chosen Claim/proof bytes; owner review of
   those unsigned bytes is voluntary, not an additional gate. A particular package, B8 rules
   base, signature, or bucket revision is not required before verifier implementation begins.
   Do not put private keys, PINs, or hardware-token material in the repository, CI, or this
   record.
4. **Separate bucket decision.** Decide separately whether named assumption ids require a
   bucket-file change. This proposal moves no ids. A changed bucket file is applied only after
   the catalogue prerequisites and its own revision-2 signature over the applied bytes, as
   §13.8 and VER31 §§3/9.6 require; PIF-016a registration is separate. That signature is
   distinct from approving the VER31 amendment PR and adopting the sign-off verifier.

If the owner defers, stop before implementation. Do not add ADL-003a or G4 as reciprocal
authoring prerequisites for PIF-020; PIF-020 governs eventual G-M1 signing, while those
independent workstreams retain their own criteria.

## 3. Finite post-adoption implementation and acceptance

These bounded slices are implementation work under the existing PIF-020 item, not new
authority. Implementation starts only after the governed adoption in §2. Admission starts only
when a real current policy, authorized signature, and complete independent rerun all pass; a
runtime refusal does not undo adoption or completed implementation.

| Slice | Outcome | Required acceptance |
|---|---|---|
| A. Canonical sign-off input | Reuse `parse_signoff_control_binding` and the existing immutable-byte resolver; add only missing PIF-020 integration | Enforce the existing v1 syntax, completeness, and byte bounds. Do not create a second parser, invent goal-row order, reject arbitrary valid control order, or duplicate semantic digest validation. Syntax/completeness errors stop here; semantic staleness is judged later. |
| B. Authenticated owner identity | Verify the detached signature over the exact resolved sign-off bytes | Read the trusted-main signer history/policy snapshot independently of the candidate snapshot. Run exactly `ssh-keygen -Y find-principals -s <same-signature> -f <same-trusted-snapshot>` and require exactly one original, nonempty literal principal (no trimming, normalization, alias, cache, or first-success selection). Then verify with `ssh-keygen -Y verify -f <same-trusted-snapshot> -I <principal> -n <adopted-namespace> -s <same-signature>`, passing the raw sign-off bytes on stdin. Require the currently authorized key type, UP (`0x01`) and UV (`0x04`), and a current non-revoked principal. Missing/empty policy, anchor, or tool fails closed. |
| C. Independent gate recheck | Rerun the full accepted gate on retained, resolved bytes and one immutable commit | Require a separately implemented/reviewed `pif-rules 2`/profile executor, pinned lemma provenance, and independently derived required-goal set. Refuse if any is absent; a `.3a` header/hash or incomplete B8 rules base is not an executor. Use the same `Loaded` value/prefix. Check imports/folds, each goal's binding CTE and digest by ID, required-list ↔ Claim ↔ signed-goal equality in both directions, and the sorted aggregate. Record the three distinct values: signed `base_environment_sha256` (ordered base only), computed `environment_sha256` (base plus unsigned suffix), and final Claim `file_sha256`. Retain the exact control, proof, and Claim bytes used. A diagnostic report is never an executor. |
| D. PIF-020 evidence/report | Implement only the adopted certificate and model-theorem reporting behavior | Preserve claim rung vs model-theorem category/link status. Implement checker identity and withdrawal behavior only in the adopted certificate path and only to its stated requirements. Keep bucket-file adoption separate. The detached signature covers the exact complete `pif-signoff 1` bytes; trusted-main policy authorizes its principal but is not the signed PIF payload. Admission requires a valid signature and independent rerun against current policy; runtime failure means refusal, not admission. |

Implementation acceptance may use generated test-only keys and fixtures, clearly labeled as
such. Release admission additionally requires a real authorized owner hardware-key signature
over the exact complete sign-off bytes and a successful independent rerun under current policy.
Retain and resolve the same immutable base, control, proof, and Claim bytes used in that check;
do not rely on a mutable checkout or an earlier diagnostic. The trusted-main key-policy
snapshot is separate from the candidate snapshot. The unsigned suffix need not come from the
policy commit and is not itself signed. A different valid unsigned proof may pass a fresh rerun
under the same signature when the signed base and goals are unchanged; recompute the three
values above and issue a fresh report rather than reusing a stale one.

## 4. Required refusal vectors

These refusal vectors reject the affected candidate or release attempt. A refusal does not
undo governed adoption or implementation, and a runtime mismatch does not invalidate an
otherwise genuine unchanged sign-off signature:

- no sign-off, missing signature, changed signed byte, stale semantic base/rules/goal digest, or
  an incomplete `pif-signoff 1` record;
- missing `rules` or `profile` for nonempty goals; missing, duplicate, invalid, extra, or
  omitted goal rows; a wrong aggregate; or any goal proved by the claim but not signed;
- omitted/reordered/unknown base role, a `library` row omitted from the full base, mismatched
  role-qualified allow-list, bad full-prefix import, wrong environment fold, or a base that
  is not the one whose bytes were independently checked;
- `find-principals` returns zero or multiple principals, the sole result is empty or not an
  exact literal active entry in the independently loaded trusted-main chain, the key is
  revoked/inactive, the namespace is wrong, verification fails, or either hardware UP/UV flag
  is absent;
- the required rules/profile executor or independent goal derivation is absent; a weaker goal is
  rehashed and signed, or a valid profile inconsistent with the selected policy is signed;
- a prior report/certificate is reused after an alternate unsigned proof with the same base/goals
  changes `environment_sha256` or Claim `file_sha256`; the verifier must detect the stale
  binding and refuse that report rather than treating the sign-off as a signature over proof or
  Claim bytes (a fresh successful rerun/report remains possible);
- the only purported success is a diagnostic report, an incomplete or unapproved B8
  rules-base, a self-consistent report without independent gate rechecking, or an unsigned
  bucket/catalogue change.

No diagnostic, partial parse, earlier successful sub-check, or locally generated report may
turn one of these refusals into admission.

## 5. Status rule

Until the owner adopts the exact amendment through the governed trust-root process, VER31 §13
stays **proposed / pending owner signature**, VER31 sections 1–12 remain the rule, and the
production PIF-020 gate stays **UNSTARTED**. After adoption, implementation can proceed, but
release admission still requires an authorized current signer, a valid signature over the exact
complete sign-off bytes, the real verifier, and every independent recheck. This proposal is not
owner approval, a signing request, a signature, a bucket decision, implementation authorization
before adoption, or a release claim.
