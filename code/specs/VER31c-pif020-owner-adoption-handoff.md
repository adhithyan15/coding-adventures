# VER31c — PIF-020 Owner Adoption Handoff (Proposal)

**Status: proposal only; no PIF-020 amendment is adopted by this document.** This is a
handoff for the owner to decide whether, and on what exact terms, to adopt the amendments
already drafted in [VER31 §13](VER31-tiered-release-standard.md#13-amendments-proposed-2026-11-25-pif-020-adl-006b-pending-owner-signature).
Until an explicit owner adoption is completed, VER31 §13 remains proposed and pending
signature, sections 1–12 remain in force, and the production PIF-020 gate remains
**UNSTARTED**. This proposal changes no gate, bucket, key, signature, or admission behavior.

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

Before implementation, reconcile the VER31 §13.1 example with the complete role language in
VER32 §3.9/E8. The signed base must use the full ordered, role-qualified sequence: `prelude`,
zero or more `adl`, zero or more eligible `library`, then at most one `model`, then optional
`axioms`; it cannot contain `proof` or `claim`. No file role may be dropped because the short
VER31 example omitted it. The `pif-signoff 1` file also contains exactly one `rules` digest and
one `profile` (`adl` or `plain`) whenever it has goals, and one unique, valid goal row for every
claimed goal plus the complete `goals-sha256` aggregate. A signer/date field is not added to
version 1; if the owner chooses that change, it requires a separately specified sign-off
version.

This handoff concerns authentication and complete rechecking, not whether a model or source
is faithful. The sign-off does not sign proof-side or claim-file bytes; it signs the immutable
base and the whole control record. A valid sign-off can close only the applicable bucket-(b)
ids listed by VER31 §13.1. It never closes bucket-(c) ids or substitutes for a proof.

## 2. Owner decisions required before implementation

The owner must make and record these decisions against the exact proposed text and its digest.
None is inferred from this proposal, a passing test, an unsigned file, or a prior branch result.

1. **Adoption text and version.** Adopt VER31 §13.1 as drafted with the role-list
   reconciliation above, adopt a governed amendment to it, or defer. Confirm that version 1
   has no signer/date fields and retains `coding-adventures-statement`; choosing different
   bytes, a namespace, or a signer field requires the corresponding reviewed spec change first.
2. **Authoritative signer chain.** Confirm that the current-main `.github/release-signers`
   first-parent history and its signed transitions are the authority for this namespace, and
   that the active key is an owner-authorized FIDO2 security key. Establish the literal
   principal to use through a real verification run. Do not place a private key, PIN, or
   hardware token material in the repository, CI, or this record.
3. **Concrete policy artifact.** Select the actual immutable base, eligible role-qualified
   allow-list entries, `pif-rules 2` file, profile, claim goals, and corresponding review
   artifacts. Review the exact bytes before signing them. The owner performs any real hardware
   signing; implementation agents do not create or simulate owner signatures.
4. **Bucket decision.** Decide separately whether PIF-020's named assumption ids require a
   bucket-file change. This proposal moves no ids. Any new or moved id stays at the existing
   conservative/default bucket until the owner reviews and signs the exact bucket-file bytes
   under VER31 §§3 and 9.6. PIF-016a registration is a separate acceptance item.
5. **Subsection scope.** State which of VER31 §13.1–13.7 is adopted. Any unadopted subsection
   remains proposed. Adoption of the sign-off contract does not silently adopt unrelated
   certificate, model-theorem, rung, `solver-attested`, or bucket changes.

If the owner defers or requests different policy, stop before implementation and amend the
specification through its governed review path. Do not invent an additional PIF ACL when the
owner adopts the existing signer chain, and do not make PIF-020 depend on ADL-003a or G4 in a
way that makes either prerequisite circular.

## 3. Finite post-adoption implementation and acceptance

These are bounded slices under the existing PIF-020 item, not new authority. They start only
after the owner adoption in §2 is explicit. The production gate remains unstarted until all
applicable slices pass their acceptance and the owner-approved artifacts are present.

| Slice | Outcome | Required acceptance |
|---|---|---|
| A. Canonical sign-off input | Strict `pif-signoff 1` parser and immutable-byte resolver, using VER32 §3.9 exactly | Accept only the complete field set, byte spelling, ordered full base roles (including eligible libraries), rules/profile pair, unique complete goal set, and aggregate. Refuse truncation, duplicate/reordered fields, unknown roles, omitted controls, stale digests, malformed imports, and non-regular input. |
| B. Authenticated owner identity | Verify the exact detached signature over the exact resolved sign-off bytes | Load `.github/release-signers` and its verified transition history from trusted `main`, never from the candidate tree. Run `ssh-keygen -Y find-principals` with the adopted namespace and require exactly one literal principal; verify with that principal and namespace. Require the authorized security-key type and both UP (`0x01`) and UV (`0x04`) flags. Refuse absent, ambiguous, inactive/revoked, wrong-namespace, stale, or invalid signatures. Print only the principal and verification result required by the adopted report contract. |
| C. Independent gate recheck | Re-run the real acceptance path on one retained immutable commit and its resolved bytes | Recompute the base environment fold, imports, allow-list roles, profile, rules digest and complete rule obligations, every goal type/digest, and the aggregate. Require exact agreement with the signed sign-off and the claim's entire goal set. Keep all reads bound to the same immutable commit/object bytes used for signature verification. Do not authorize from JSON self-report, a diagnostic-only mode, or a partial result. |
| D. PIF-020 evidence/report | Implement only the adopted VER31 §13 certificate and model-theorem reporting behavior | Preserve the separation between claim rung and model-theorem category/link status; record the kernel and reader identity required by the adopted certificate. Validate the report by an independent consumer. Keep bucket-file adoption and any bucket moves separately signed and reviewed. |

Acceptance includes a positive end-to-end case using a real authorized owner hardware-key
operation over the final reviewed bytes; synthetic fixtures alone do not establish owner
adoption or production authorization. Automated tests may use generated test-only keys, but
must not include a private key or pretend such a key is the owner's. A release-gate check must
also repeat over the retained/resolved object bytes, rather than trusting a mutable checkout or
a prior successful diagnostic.

## 4. Required refusal vectors

The tests must show that each of these conditions refuses the candidate and leaves PIF-020
unstarted or the applicable sign-off invalid:

- no sign-off, missing signature, changed signed byte, stale base/rules/goal digest, or an
  incomplete `pif-signoff 1` record;
- missing `rules` or `profile` for nonempty goals; missing, duplicate, invalid, extra, or
  omitted goal rows; a wrong aggregate; or any goal proved by the claim but not signed;
- omitted/reordered/unknown base role, an `library` row omitted from the full base, mismatched
  role-qualified allow-list, bad full-prefix import, wrong environment fold, or a base that
  is not the one whose bytes were independently checked;
- `find-principals` returns zero or more than one principal, the principal is not a literal
  active entry in the trusted-main signer chain, the key is revoked/inactive, the namespace is
  wrong, verification fails, or either hardware UP/UV flag is absent;
- the only purported success is a diagnostic report, an incomplete or unapproved B8
  rules-base, a self-consistent report without independent gate rechecking, or an unsigned
  bucket/catalogue change.

No diagnostic, partial parse, earlier successful sub-check, or locally generated report may
turn one of these refusals into admission.

## 5. Status rule

Until the owner adopts the exact amendment through the governed trust-root process, VER31 §13
stays **proposed / pending owner signature**, VER31 sections 1–12 remain the rule, and the
production PIF-020 gate stays **UNSTARTED**. This proposal is not owner approval, a signing
request, a signature, a bucket decision, a PIF-020 implementation authorization, or a release
claim.
