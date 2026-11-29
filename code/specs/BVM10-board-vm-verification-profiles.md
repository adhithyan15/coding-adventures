# BVM10 — Review-Only Board VM Verification Profiles

## Purpose and boundary

BVM10 defines a review aid for recording the security boundaries, invariants,
validation evidence, assumptions, and remaining gaps of a Board VM package in a
specific language lane. It starts with the Rust protocol package and gives the
other seventeen language lanes an adoption template.

A profile is not a generated assurance report, verifier, proof, release tier,
security certification, or claim that a CWE is excluded. It contains no
pass/fail outcome, coverage result, or commit hash. A run's actual command
outcomes belong in its commit-bound PR/CI receipt; the profile names the
commands and evidence locations that a reviewer should inspect. Fuzzing is
deferred. No row may claim a formal exclusion or imply that enumerated tests
cover every possible input.

The profiles live under
[`data/board-vm-verification/`](data/board-vm-verification/). This work does
not change runtime behavior, create a universal verification engine, or
duplicate the LGE validator.

## Profile row format

Each profile is a Markdown document. Every weakness row has these fields:

| Field | Required content |
|---|---|
| Weakness / CWE ID | The stable ID from the registry or lane matrix, plus its CWE number where it has one. Do not rename IDs. |
| Boundary and bad outcome | The caller-controlled value or package boundary and the specific failure or impact if the invariant is broken. |
| Production symbol(s) | Exact entry points, helpers, state, or an explicit statement that the package has no corresponding production surface. |
| Invariant | The property required before data is consumed, output is returned, state is changed, or a resource is reached. |
| Exact validation command and named test / analyzer rule | A reproducible command and exact test name, corpus ID, or named analyzer rule. A generic “tests pass” is not an evidence locator. |
| Finite domain and assumptions | Exact enumerated values, bounds, prefixes, or corpus cases and the assumptions under which the evidence applies. State when the domain is sampled or incomplete. |
| Open gap / follow-up | What the evidence does not establish, a missing analyzer, runtime, dependency, platform, input family, or the concrete next work item. Do not turn an unmeasured assumption into an exclusion. |

Rows are per weakness ID. Related rows may point to the same test, but each
must state its own boundary, invariant, assumptions, and gap. Use
`not present in this package` only for a concrete symbol-level review; it is a
scope note, not a discharged CWE or language-wide exclusion. When an ID has no
relevant production surface, keep its lane/package applicability reason and
state what would invalidate that reasoning.

The registry currently has 29 global classes. Every lane profile accounts for
all 29 IDs, then adds each relevant `origin: lane` threat from that language's
lane file. The lane JSON remains the source of weakness IDs and policy; this
Markdown is a package-focused review map, not a replacement or second
machine-readable registry.

## Lane adoption acceptance

Each lane adopts BVM10 in its own package-sized PR:

1. Add one profile per package under `code/specs/data/board-vm-verification/`,
   using the template. Name the lane-local threats from
   `code/specs/data/weakness-registry-v2/lanes/<lane>.json` exactly.
2. Include all 29 registry IDs. For each, identify the package boundary or
   concrete absence of a production surface, the property to check, current
   evidence locators, finite domain and assumptions, and open gap. Do not use a
   blanket “not applicable,” “safe language,” or “not in scope” section in
   place of rows.
3. Name actual production symbols and existing tests/analyzer rules. Newly
   written test evidence must name its exact command and test; a checked-in
   corpus is evidence only for the consumer that actually reads it.
4. List every applicable lane-local threat, including supply chain, runtime,
   build, and language escape-hatch items where the lane inventory requires
   them. A lane profile may state a concrete non-applicability reason but may
   not omit the row silently.
5. Record actual outcomes, tool versions, and coverage only in the PR/CI
   receipt bound to that run. Do not write outcomes into the profile or pin a
   profile claim to its own changing Git SHA.
6. Distinguish source inspection, unit tests, bounded enumeration, analyzers,
   and formal proofs. If a tool does not cover dependencies, tests, a target,
   or a source class, name that limitation as a gap.

The BVM10 profile itself does not mint `tested`, `bounded`, `exhaustive`,
`checked`, or `proved` labels. It does not close VER15 registry rows or grant a
VER31 tier. It is a review-only map of evidence and gaps.

## Global weakness ID inventory

These are the 29 registry IDs every lane profile must account for. The CWE
number is the ID suffix in each lane's `*.cwe-N` threat ID.

| CWE | Class |
|---:|---|
| 416 | Use After Free |
| 787 | Out-of-bounds Write |
| 125 | Out-of-bounds Read |
| 415 | Double Free |
| 476 | NULL Pointer Dereference |
| 190 | Integer Overflow to Buffer Boundary |
| 78 | OS Command Injection |
| 89 | SQL Injection |
| 22 | Path Traversal |
| 79 | Cross-Site Scripting (XSS) |
| 94 | Code Injection / Eval |
| 116 | Improper Output Encoding |
| 117 | Log Injection |
| 400 | Uncontrolled Resource Consumption |
| 409 | Decompression Bomb |
| 674 | Uncontrolled Recursion |
| 1333 | Inefficient Regular Expression (ReDoS) |
| 407 | Inefficient Algorithmic Complexity |
| 208 | Observable Timing Discrepancy |
| 330 | Use of Insufficiently Random Values |
| 327 | Use of Broken or Risky Cryptographic Algorithm |
| 326 | Inadequate Encryption Strength |
| 362 | Concurrent Execution Race Condition |
| 367 | Time-of-check Time-of-use (TOCTOU) Race Condition |
| 502 | Deserialization of Untrusted Data |
| 1321 | Prototype Pollution |
| 20 | Improper Input Validation |
| 843 | Access of Resource Using Incompatible Type (Type Confusion) |
| 704 | Incorrect Type Conversion or Cast |

## Eighteen-lane adoption inventory

“Pending” means there is no BVM10 profile in this initial slice; it does not
mean the language or its Board VM client is absent. Each pending lane adds a
profile with its own package surfaces and lane-local threats.

| Lane | Profile status | Adoption acceptance |
|---|---|---|
| Rust | Initial `board-vm-protocol` profile in this slice | Apply the template to other Rust Board VM packages in separate PRs. |
| Python | Pending | Add profile in a Python lane PR. |
| TypeScript | Pending | Add profile with the TypeScript client PR; account for all TypeScript lane-local threats. |
| Go | Pending | Add profile in the Go client PR; account for all Go lane-local threats. |
| Ruby | Pending | Add profile in a Ruby lane PR. |
| C | Pending | Add profile in a C lane PR. |
| C++ | Pending | Add profile in a C++ lane PR. |
| Java | Pending | Add profile in a Java lane PR. |
| Kotlin | Pending | Add profile in a Kotlin lane PR. |
| C# | Pending | Add profile in a C# lane PR. |
| F# | Pending | Add profile in an F# lane PR. |
| Elixir | Pending | Add profile in an Elixir lane PR. |
| Lua | Pending | Add profile in a Lua lane PR. |
| Perl | Pending | Add profile in a Perl lane PR. |
| Haskell | Pending | Add profile in a Haskell lane PR. |
| Swift | Pending | Add profile in a Swift lane PR. |
| Dart | Pending | Add profile in a Dart lane PR. |
| OCaml | Pending | Add profile in an OCaml lane PR. |

## Rust protocol profile and limits

The first package profile is
[`rust-board-vm-protocol.md`](data/board-vm-verification/rust-board-vm-protocol.md).
It maps the production frame, COBS, CRC, ULEB, payload encoder/decoder, and
cursor APIs to actual named Rust tests and the shared protocol fixture.
`python3 code/fixtures/board-vm/protocol/v1/reference.py --check` checks the
independent standard-library reference and committed fixture; the Rust corpus
integration consumer is a separate command and evidence location.

The profile explicitly records unproven surfaces, including 16-bit pointer
width conversions, non-empty capability/run-report arrays, and behaviors not
covered by the first corpus slice. Its listed commands and tests are evidence
locators only: their outcomes must be reported by the run that executes them.

## Analyzer and proof limitations

The Rust capability analyzer is lexical/source-scoped. A successful run is not
a proof of package dependency closure, a statement about unscanned generated or
test code, or validation of runtime behavior. Profiles name exact rules and
commands and keep analyzer blind spots open. An empty capability, safe-Rust
guarantee, type-system property, sampled input corpus, or line coverage result
is not by itself a formal exclusion. Fuzzing remains deferred, and no formal
proof or release tier is claimed by BVM10.
