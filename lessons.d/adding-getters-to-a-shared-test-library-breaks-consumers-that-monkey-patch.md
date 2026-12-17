---
category: CI & GitHub Actions
---

# Adding getters to a shared test library breaks consumers that monkey-patch the same names; grep dependents and run their suites before merging

**What went wrong.** The test-bootstrap parity PR (#21796) added `.rejects` and
`.resolves` to `Expectation` as getters. `forme-deploy-runner-fs-adapter` had
been ported earlier with a local shim in `tests/support.ts` that did
`Object.assign(bootstrapExpect(x), { rejects: ..., resolves: ... })`. Assigning
to a getter-only accessor throws `TypeError: Cannot set property rejects of
#<Expectation> which has only a getter`, so all 42 of its tests failed. Nothing
caught it before merge: the shim landed on main (#21775, 12:02Z) after the
parity PR's CI had already run against an older base, and the repo has no merge
queue, so the two changes were never tested together. It surfaced later on an
unrelated wave PR, in the deploy workflows' "Prove filesystem rollback
contract" step.

**Fix.** Delete the shim and re-export test-bootstrap's own `expect`.

**Do differently.** When a shared library adds members, grep its dependents for
code that defines or assigns the same names (`Object.assign`, `defineProperty`,
subclass fields, local shims) and run those suites, including suites that only
workflows run, before merging. Prefer feature-detecting shims
(`'rejects' in base`) in consumers so they retire themselves.
