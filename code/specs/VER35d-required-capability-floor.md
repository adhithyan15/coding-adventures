# VER35d — Required capability qualification floor

**Parent:** [VER35](VER35-capability-safe-release-pilot.md),
[VER31](VER31-tiered-release-standard.md) §5.
**Work item:** [#21181](https://github.com/adhithyan15/coding-adventures/issues/21181).

## 1. Adoption and scope

The owner's required capability baseline is a publication floor, independent
of the computed behavior claim tier. Add F13 to the trusted-main release gate
for every supported publication lane. There is no package-name, language,
version, first-publication or tier exemption. Unsupported lanes already fail;
this increment does not add registry support or modify registry accounts.

Initially no independently qualified VER35 candidate/verifier handoff is
wired. F13 therefore reports `not-run`, which makes an otherwise complete
candidate's decision `incomplete`. It cannot be `publishable` or
`dry-run-pass`. This deliberately blocks publication eligibility through the
gate while qualification remains unfinished. Do not present the unavailable
backend as a working certifier.

Keep behavior and capability assurance separate. Claim/release tiers remain
computed from their existing evidence; a tier name alone is not readiness.
The existing authorization checks remain required too: a capability result
does not waive owner signatures, and a signature does not waive F13.

## 2. Authority boundary

F13 is unconditional code-owned policy. The initial trusted implementation
returns the explicit unavailable check; it reads no candidate-authored success
record and exposes no CLI opt-out or pass flag. Existing `--jail-live`, test,
lint and evidence-reproduced flags cannot satisfy it. Neither a declaration
with no capabilities, a source certificate's `proved` label nor a runtime
top-level pass is independently qualified candidate evidence.

The gate's normal decisions are unchanged: a failing floor gives `refused`,
an unrun required floor gives `incomplete`, and all required floors must pass
before authorization can produce a ready decision. `--dry-run` skips actual
publication authorization only; it still requires every floor. `--report-only`
may return process status zero for diagnostics while its stored decision
remains blocked. Consumers must inspect the decision, never infer approval
from diagnostic exit status or a claim tier.

`publish.yml` obtains the gate from current `main`, builds only its fixed
builder-fact flags, and invokes it in the judge job without publication
credentials. Attest
requires both `decision == "publishable"` and the matching artifact digest;
publish jobs depend on that successful boundary. Test that actual refusal
script locally with harmless fixture data. No publication workflow or registry
command runs as part of these tests.

Report/notes/ASSURANCE generation remains available for truthful diagnostic
documentation. Such a file does not discharge F13. Existing F1–F12 and A1–A3
checks, claim calculations, schemas and hardware trust rules remain intact.
The gate's floor list gains the stable F13 id/name/detail; no authored
capability-approval boolean is added.

## 3. Qualified follow-up

#21161 may replace the unavailable check only by a trusted independently
verified handoff bound to expected source/export, exact artifact bytes,
declaration, shipped closure, generated interfaces, admitted static analysis,
observed attempts/enforcement/controls, Warrant evidence and current policy/
checker/producer identities. All required checks must be live and resolved;
unknown does not mean no effects. Recomputing lexical analysis or checking a
report against itself does not establish this argument.

That integration needs its own specification, security review and regression
controls. Do not add a permissive flag, candidate JSON field or signed waiver
as a shortcut to a passing F13. #21163 later adds artifact hardware approval;
it does not replace qualification. No registry publication is authorized here.

## 4. Acceptance

Show that an otherwise valid fixture is blocked by F13 with all old floors
passing; all public CLI modes preserve a blocked decision when qualification
is absent; builder/runtime/source-certificate success claims cannot override
it; name changes cannot opt out; and passing owner authorization cannot make
an unqualified candidate ready. Isolate a trusted-verifier stub only inside
tests of the preexisting floor/authorization behavior. Never write such a
record to the product interface. Preserve full gate/archive tests and lint.
