# `<lane>` / `<package>` — review-only profile

## Scope

- Lane and package: `<exact lane>/<package>`
- Production source boundaries: `<exact files/modules>`
- Registry: [`weakness-registry-v2.json`](../weakness-registry-v2.json)
- Lane threats: [lane threat files](../weakness-registry-v2/lanes/)
- Protocol/spec contract: `<exact spec paths>`

This document maps boundaries, validation locators, finite domains, assumptions,
and open gaps for review. It is not a test result, generated assurance report,
formal proof, release tier, or CWE exclusion. Record actual command outcomes,
tool versions, and coverage in the commit-bound PR/CI receipt; do not write
outcomes or a changing Git SHA here.

## Evidence conventions

- Include one row for every one of the 29 global registry classes, identified
  by its exact lane threat ID and CWE number.
- Include each applicable `origin: lane` item by its exact lane threat ID. Do
  not silently omit lane-local items.
- `not present` is a package-specific scope observation, not a language-wide
  exclusion. Name the production surface checked and state what assumption
  would invalidate the observation.
- A test is evidence only for the test and exact finite input domain it runs.
  List enumerated values, widths, prefixes, or fixture IDs. Label untested
  behavior as an open gap.
- Name a precise command and one or more exact test names, corpus IDs, or
  analyzer rules. If no evidence exists, say `none` and leave the gap open.
- State analyzer scope and dependency/test/generated-source limitations. Do
  not treat a capability manifest, static type system, or line coverage alone
  as proof.

## Package rows

| Weakness / CWE ID | Boundary and bad outcome | Production symbol(s) | Invariant | Exact validation command + named test / analyzer rule | Finite domain + assumptions | Open gap / follow-up |
|---|---|---|---|---|---|---|
| `<lane.cwe-N>` / CWE-N | `<caller-controlled boundary; specific bad outcome>` | `<module::symbol or explicit no-surface statement>` | `<property that must hold>` | `<exact command>; <exact test/rule or none>` | `<exact values/bounds + assumptions>` | `<unmeasured behavior or concrete follow-up>` |

## Lane-local rows

Repeat the same seven-column table for every relevant lane-local threat ID. If a
lane file has no additional threats, say so with the source file inspected.

## Receipt checklist (fill outside this profile)

- Exact package and PR revision tested: `<receipt metadata>`
- Commands run with exit status and tool versions: `<receipt links/logs>`
- Named tests/analyzer rules observed: `<receipt links/logs>`
- Coverage numerator/denominator and source scope, if measured: `<receipt>`
- Remaining failures, skipped work, host/target assumptions: `<receipt>`

Do not copy the receipt outcomes into this profile. A future PR must execute and
record its own checks against the code it proposes to merge.
