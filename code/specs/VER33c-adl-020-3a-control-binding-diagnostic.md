# VER33c — ADL-020.3a Strict Control-Binding Diagnostic

**Status:** Acceptance proposal only; pending VER33 owner, Astra, and security review.
This slice defines a non-authoritative diagnostic over existing PIF checks. It does not
define or emit an accepted certificate, authenticate a signer, execute `pif-rules 2`, or
establish ADL eligibility. The normative ADL-020.2 contract remains VER33b §§10–15.

## Scope and invocation

The proposed opt-in invocation is:

```text
pif-check --control-binding-diagnostic --profile PROFILE --store DIR --chain FILE
          --signoff FILE --rules FILE --goals FILE
```

`PROFILE` is exactly `adl` or `plain`. Every named input, including the caller-selected
profile, is required exactly once; it is independent of and must equal the sign-off profile.
Missing values, duplicates, and either mismatch direction fail. The mode rejects `--allow`,
`--unsafe-no-allow`, and `--allow-no-claim`. It requires `--chain` to list the complete
base, proof suffix, and final claim; a suffix-only chain is refused rather than allowing
`effective_chain` to source the base from the sign-off. Legacy invocation keeps its
existing behavior and reports `signoff-checked`; strict failures never fall back to it.
Strict mode rejects `--registry` and `--withdrawn-logic` until those policy inputs have a
separately reviewed binding. No option accepts a principal, authentication result, or
authorization decision.

The diagnostic reads bounded regular files under the existing 16 MiB control-file cap,
65-file chain cap, 100,000-goal-line cap, and 1 MiB CTE cap. It hashes the exact raw chain,
sign-off, rules, and independent-goals buffers; parsing never normalizes reported bytes.
The sign-off digest is informational: without a separately authenticated signature or
external expected digest, byte changes that preserve parsed facts are not detectable as
tampering. It requires a `pif-signoff 1` header with exactly one
`rules sha256:<digest>` and one `profile adl|plain`, plus the complete base,
base-environment, goal, and goals-sha256 records required by VER32 §§3.7, 3.9, E1, E6,
E8 and PIF-020.
Unknown, duplicate, missing, or malformed records fail closed.

The first line of the rules input must be exactly `pif-rules 2\n`, with no prefix,
suffix, or extra token, and its raw-byte digest must equal the sign-off's sole rules
digest. A `pif-rules 1` header is refused in this mode.
This diagnostic does not parse v2 pin or lemma rows, pass them to a v1 parser, or claim
that their semantics ran; it records only that the supplied raw rules bytes match the
recorded digest. V2 pins, lemma eligibility, withdrawal policy, and rules execution belong
to a later verifier slice.

## Required comparisons

Before resolution, the diagnostic checks the complete caller chain's shape and requires
its ordered base `(role, digest)` prefix to equal the sign-off vector exactly. It then uses
the existing `load_chain` and `check_goals` path with the required independent goals list.
After loading, the full caller vector must equal the actual `Loaded.files` role/digest
vector; base-environment digests must match; and every actual Claim goal id and
recomputed theorem-type digest must equal both the sign-off goal vector and independent
goals list. It recomputes the goals-sha256 aggregate from those checked goals and the loaded base
environment. This prevents same-digest/different-role substitutions. No match is inferred
from declaration names, producer-supplied report data, or a partial goal list.

The result is a `control-binding-diagnostic` projection explicitly classified
`diagnostic-only`. It may show raw control-buffer digests, the selected profile, the full
caller role/digest vector, base and goals aggregate match outcomes, and the actual PIF
check result.
It has no certificate, principal, authenticated/authorized, accepted, or release-rung
field. `profile plain` cannot satisfy ADL eligibility; `profile adl` is not evidence that
ADL rules ran. Neither profile upgrades the result beyond a diagnostic.

## Acceptance and refusal

Accept the diagnostic only when every comparison above succeeds and the actual loader and
goal checker succeed; emit no partial projection on failure. Refuse legacy sign-offs in
strict mode; missing/repeated/unknown rules or profile rows; changed rules bytes that do
not match their recorded digest; malformed sign-offs or semantically changed bindings;
suffix-only chains; role reordering or a same-digest/different-role base; a base-fold,
goal-type, goal-vector, independent goals-list, or aggregate mismatch; a v1 rules header;
a profile substitution; and any
attempt to use the diagnostic as an accepted certificate or to skip ADL checks under
`plain`. Legacy mode remains visibly `signoff-checked`, never `signed`. A future accepted
certificate still requires live unique-principal authentication against current
`allowed_signers`, eligible profile/rules execution, complete ADL binding and dependency
closure, and canonical atomic report emission under a separately reviewed slice.
