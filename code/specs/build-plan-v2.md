# Build Plan Specification — v2 (reserved)

**Status:** Draft for fresh review. Schema 2 is **reserved, not active**. No
writer emits it and no reader accepts it; every live implementation keeps
`schema_version` 1 as its current and maximum version.

> **Pending generalization.** On activation of
> [`build-tool-package-inputs.md`](build-tool-package-inputs.md) (its
> phase 4), the reserved `site_input_policy` member generalizes to
> `package_input_policy`: the profile identity plus a per-graph-key digest of
> each package's compacted declaration frame (that document's §9).

> **Reconstruction notice.** This amendment is a *reconstruction* of a lost,
> previously accepted local draft (see the notice at the top of
> [`build-tool-site-inputs.md`](build-tool-site-inputs.md); lost contract
> SHA-256
> `e47d34d2b6441d7e003018a47a3ff3d50c811c40a64155273cea4a7b3f4dafd1`). It was
> re-derived from issues #20842, #20851 and #20921 and from the plan readers
> on `main`, and needs fresh review.

**Amends:** [`build-plan-v1.md`](build-plan-v1.md), which remains the
normative description of every member that schema 2 does not mention.
**Depends on:** [`build-tool-site-inputs.md`](build-tool-site-inputs.md) for
the declaration, its digest and the `SITE_INPUT_*` codes.

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.

## Overview

A build plan is a saved decision: "these packages exist, these are affected,
build these". Saved decisions go stale. Schema 1 copes because everything a
plan depends on is either in the plan or re-read on replay.

Package-owned site declarations
([`build-tool-site-inputs.md`](build-tool-site-inputs.md)) add something a
schema-1 plan cannot express: *which declaration the plan was computed
under*. Without that, a plan saved before a declaration changed could be
replayed afterwards and steer the build with a stale idea of a site's inputs.

Schema 2 exists to make that failure impossible to miss. It is schema 1 plus
exactly one new required member, `site_input_policy`, which is either
explicit **evidence** of the site policy the producer used, or an explicit
statement that the producer makes **no claim**, which obliges the consumer to
refuse or recompute.

## Why this is a version bump and not an optional field

`build-plan-v1.md` says new optional fields are additive and need no bump,
because a v1 reader "simply ignores unknown fields". That reasoning is
exactly why site policy must **not** be an optional v1 field: a reader that
ignored it would replay the plan as if no policy existed. By v1's own rule 5
— a change is breaking if a v1 reader "would misinterpret the plan or fail
silently" — this is a breaking change.

The bump turns a silent misreading into a loud refusal. At the
reconstruction base the Go, Python, Ruby and Swift readers all reject a plan
whose `schema_version` is greater than 1, and the C# reader rejects any
version other than 1; the neutral corpus case `plan-future-version` pins that
a schema-2 plan is rejected without execution
(`PLAN_UNSUPPORTED_SCHEMA_VERSION`). So an old reader handed a schema-2 plan
already refuses it.

What a version number cannot do is reach back into an old binary and teach it
to read package metadata it never looked at. This document does not promise
that. Protection against incapable binaries is the schema number they already
check, plus gated activation.

## Schema 2

A schema-2 plan is a schema-1 plan with these differences only:

1. `schema_version` is the integer `2`.
2. The top-level member `site_input_policy` is **required**. It MUST appear
   exactly once (duplicates are detected after escape decoding, as in
   `build-tool-site-inputs.md` §4.4). Its value is either the closed policy
   object below (evidence) or JSON `null` (no claim).

Every other member keeps its schema-1 name, type and meaning. The
machine-readable `schemas/build-plan-v2.schema.json` is delivered with the
decoder (#20921), not with this document.

### `site_input_policy` as evidence

```json
{
  "schema_version": 2,
  "packages": [],
  "dependency_edges": [],
  "languages_needed": {},
  "site_input_policy": {
    "version": 1,
    "sites": [
      {
        "graph_key": "unknown/blog",
        "package_root": "code/sites/blog",
        "source_profile": "typescript",
        "authored_trees": ["data"],
        "authored_files": [],
        "declaration_version": 1,
        "declaration_sha256": "1ba37d624895b94161d8280cc80982d5ceec9c8c0267404ab7915d8ef799b0b9"
      },
      {
        "graph_key": "unknown/landing-page",
        "package_root": "code/sites/landing-page",
        "source_profile": "typescript",
        "authored_trees": ["data"],
        "authored_files": ["landing.css"],
        "declaration_version": 1,
        "declaration_sha256": "927162b76b3837761e4a653697b4b72b1a9582b48d49582825add25206749b4b"
      }
    ]
  }
}
```

The value is governed by a **fixed four-container grammar**. Exactly four
kinds of container may appear, each only in its one position, and nothing
else may nest:

| # | Container | Contents |
|---|---|---|
| 1 | the policy object | exactly `version` and `sites` |
| 2 | the `sites` array | exactly two site objects |
| 3 | a site object | exactly the seven members below |
| 4 | a string array (`authored_trees`, `authored_files`) | strings only |

Rules:

- **Bound.** The extracted value, from its opening `{` to its matching `}`,
  MUST be at most **4,096 bytes inclusive**. Internal whitespace and escape
  sequences count; bytes outside the braces do not. The decoder is given
  exactly that span, with no surrounding bytes.
- **Strict JSON.** The span obeys the same admission rules as a declaration
  (`build-tool-site-inputs.md` §4): well-formed UTF-8, depth, decoded
  duplicate keys, Unicode-scalar escapes, and the integer-token rule for
  `version` and `declaration_version`.
- **`version`** MUST be the integer token `1`.
- **`sites`** MUST hold exactly two site objects, in ascending order of
  `graph_key` bytes: `unknown/blog`, then `unknown/landing-page`. A missing,
  repeated, extra or reordered entry is rejected.
- **A site object** has exactly: `graph_key`, `package_root`,
  `source_profile` (strings); `authored_trees`, `authored_files` (arrays of
  strings); `declaration_version` (integer token); `declaration_sha256` (a
  string of exactly 64 lowercase hexadecimal characters). Member order is
  free; names may be escaped; duplicates in any spelling are rejected.
- **Closed.** An unknown member, an extra array element or a value of the
  wrong type is rejected **before its value is traversed**: the decoder does
  not descend into something it has already decided to refuse.
- **Empty arrays are preserved.** `"authored_files": []` means "no authored
  files" and is not the same as a missing member.

**Digest claims are checked, not trusted.** For each site the decoder
projects the received fields onto the declaration model —
`graph_key` → `graphKey`, `package_root` → `packageRoot`,
`source_profile` → `sourceProfile`, `authored_trees` → `authoredTrees`,
`authored_files` → `authoredFiles`, `declaration_version` → `version` — and
passes them through the **same** declaration validator and frame encoder
defined in `build-tool-site-inputs.md` §3 and §5. There is no second semantic
parser and no second digest framing. The digest computed that way MUST equal
`declaration_sha256`; otherwise the claim is rejected. A plan therefore
cannot carry a digest that disagrees with its own fields, and the only two
digests a valid version-1 claim can contain are the two literal vectors of
that specification.

Every decoder failure returns the **zero claim**: no partial result, no
retained view of the input.

**Decoding grants no authority.** A decoded claim is data about what a
producer said. It is not live policy, not freshness, and not permission to
execute anything.

### `site_input_policy` as `null`: no claim

`"site_input_policy": null` is the explicit **refusal value**. The producer
is saying: *I make no site-policy claim; do not treat this plan as evidence
about site inputs.* It is valid schema-2 syntax and is never silently
upgraded to evidence.

A producer writes `null` only when it did not establish the policy — for
example a language-filtered plan that never examined the site roots. A
consumer handles `null` exactly like absent evidence (see "Replay" below):
for active sites it recomputes or refuses.

Why require the member instead of letting it be omitted: with a required
member, "I checked and here is the proof", "I did not check" and "the field
got lost" are three different, distinguishable documents. With an optional
one, the last two look identical.

## Rules for schema-1 plans

Readers and writers that implement this amendment obey two extra rules about
schema 1:

- A **writer** MUST NOT put a `site_input_policy` member in a plan it stamps
  as schema 1.
- A **reader** MUST refuse any plan whose `schema_version` is 1 (or absent)
  and which nevertheless contains a top-level `site_input_policy` member,
  whatever its value: `PLAN_SITE_POLICY_UNEXPECTED`. Site policy in a
  schema-1 plan is either a producer bug or an attempt to smuggle policy past
  the version check; in neither case may the reader ignore it and continue.

This is the precise meaning of "schema-1 readers refuse plans carrying
site-input policy": a schema-1-only reader refuses a schema-2 plan by its
version rule, and a reader that knows this amendment refuses the hybrid.

## Replay

"Replay" is a consumer using a saved plan instead of running discovery
itself. For a reader that supports schema 2, on a checkout whose site roots
are active (`build-tool-site-inputs.md` §3.5):

1. **Version.** `schema_version` greater than 2 is
   `PLAN_UNSUPPORTED_SCHEMA_VERSION`. A schema-1 plan with a policy member is
   `PLAN_SITE_POLICY_UNEXPECTED`.
2. **Presence.** A schema-2 plan without the member is
   `PLAN_SITE_POLICY_MISSING`. A schema-1 plan (no member) and a schema-2
   plan with `null` both carry no evidence: `PLAN_SITE_POLICY_ABSENT`.
3. **Decode.** A non-null value is decoded as above. Any decoder rejection is
   `PLAN_SITE_POLICY_INVALID`; a digest that does not match its own fields is
   `PLAN_SITE_POLICY_DIGEST_MISMATCH`.
4. **Live validation.** Independently of the plan, the reader reads and
   validates the **live** declaration at **both** active canonical roots,
   through the bounded no-link reads of `build-tool-site-inputs.md` §9. This
   happens before shard filtering and regardless of whether either site
   appears in the plan's `packages`, `affected_packages` or selected shard. A
   plan or shard that contains neither site is still valid; the check is
   global, not per-membership. A live declaration failure surfaces its own
   `SITE_INPUT_*` code.
5. **Compare.** Each live declaration digest MUST equal the corresponding
   claim. A difference is `PLAN_SITE_POLICY_STALE`.
6. **Only then** may the plan be used, and still only as far as step 7
   allows. All of steps 1–5 happen **before any cache lookup and before any
   command executes**.
7. **Freshness is separate.** Matching digests prove one thing: producer and
   consumer agree on what the declarations *mean*. They do **not** prove the
   plan's affected set is current, nor that the bytes under `data/` are the
   ones the producer saw — two checkouts with different posts have identical
   declaration digests. The plan's affected set may be reused only with
   evidence, from outside the plan, that producer and consumer hold the same
   revision and the same change range (the controlled case: the Go producer
   and consumers built and run from one checkout in one CI run). Otherwise
   the consumer recomputes under `build-tool-site-inputs.md` §11.3 —
   independent caller/CI change-range authority, with working-tree inputs
   (any staged, unstaged, untracked or ignored path the site's local or
   external input set would admit) included or a clean live snapshot
   verified, and through a change source that delivers raw NUL-delimited
   paths (`build-tool-site-inputs.md` §11.1) — or refuses.

A site's cache identity is its site hash
(`build-tool-site-inputs.md` §10), which contains the site-policy epoch and
the normalized declaration. A cache entry written under an older declaration,
an older epoch or the pre-activation hash stream can therefore never be hit,
whatever a plan says.

### Three outcomes that must not be confused

| Layer | What happened | What it means |
|---|---|---|
| **Decoder rejection** | The policy bytes did not decode to a valid claim. | A data result: the zero claim and a code. It decides nothing by itself. |
| **Ordinary CLI** | A run with `-plan-file` hit any refusal above. | Warn, discard the **whole** plan (never keep its non-site parts), and fall back to full fresh discovery, which validates live declarations and recomputes the affected set under the independent-authority rules. |
| **Strict worker** | A run where the plan is the only source of its work partition (today `-pr-shard-worker`) hit any refusal above. | **Fail** with a nonzero exit. There is no fallback: rediscovery would build a different partition from the one the matrix assigned. |

A decoder returning an error is not, on its own, evidence that falling back
is safe; the fallback is safe only because fresh discovery re-validates live
policy.

## Error codes

| Code | Raised when |
|---|---|
| `PLAN_UNSUPPORTED_SCHEMA_VERSION` | (Existing.) `schema_version` is higher than the reader supports. |
| `PLAN_SITE_POLICY_UNEXPECTED` | A plan with `schema_version` 1 or absent contains a `site_input_policy` member. |
| `PLAN_SITE_POLICY_MISSING` | A schema-2 plan has no `site_input_policy` member. |
| `PLAN_SITE_POLICY_ABSENT` | The plan carries no site-policy evidence (schema 1, or schema 2 with `null`) but the checkout's site roots are active. |
| `PLAN_SITE_POLICY_INVALID` | The policy value exceeds 4,096 bytes, violates strict JSON admission or the four-container grammar, has an unknown member or extra element, a malformed integer, an unsupported `version`, or a wrong, missing, repeated or reordered site entry. |
| `PLAN_SITE_POLICY_DIGEST_MISMATCH` | A site's `declaration_sha256` is not the digest of the declaration projected from that site's own fields. |
| `PLAN_SITE_POLICY_STALE` | A claim's digest differs from the digest of the live declaration at that canonical root. |

## Rollout

- This document only **reserves** the number 2 and the member name. Every
  implementation's current schema version stays 1; no CLI, cache, hasher or
  writer changes.
- The decoder (#20921) is data-only and lands inactive. The replay gate
  (#20851) follows. Neither switches a writer to schema 2.
- Writers begin stamping schema 2 only in the atomic activation change
  (`build-tool-site-inputs.md` §13), and only after every plan-consuming
  front door either implements this amendment or is confirmed to refuse
  schema 2. The final schema number and the supported-reader/refusal matrix
  MUST be re-checked against then-current `main` at activation.
- The neutral corpus case `plan-future-version` currently uses
  `schema_version` 2 as its "future" example. When schema 2 becomes readable
  that case moves to a still-unsupported number and new cases cover the
  rows of the error-code table.
