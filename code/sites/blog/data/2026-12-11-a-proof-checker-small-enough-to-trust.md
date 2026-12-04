---
title: A proof checker small enough to trust
date: 2026-12-11
excerpt: We wrote our own checker for Lean 4's type theory and our own proof file format, and kept the kernel under a line budget. Here is what it checks, how big it is, what it assumes, and which proofs we do not have yet.
---

# A proof checker small enough to trust

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

A proof is only as good as the program that checks it. If that program is
large, you have moved the question from "is the theorem true?" to "is the
checker right?", and you have not made it much easier. The classic answer is
the de Bruijn criterion: let anything produce proofs, but make the checker so
small that a person can read all of it. This post is about our attempt at that,
and it starts with what we do not have.

## What is and is not done

Stated up front, as of `94390dfc82` on `main`:

- **No logic-gate proof is kernel-checked on `main`.** The first proof target
  in the spec (VER32) is the repository's logic gates. The backlog (`warrant-adl.md`,
  the G-M1 rows) says the full gate proof pipeline is "not confirmed on inspected `main`",
  and treats an earlier report of 89 checked goals as "a historical branch snapshot,
  not verified on `main`".
- **The kernel is tested, not proved.** The independent agreement checks
  (a differential against Lean's official kernel, and a second checker written
  in another language) are backlog items KRN-004 and KRN-019 in
  `VER-BACKLOG.md`, both still listed as `P1` rather than `done`.
- **It cannot check everything Lean can.** Mutual and nested inductives,
  structure projections, quotients and literals are rejected, not accepted
  (`lean-kernel/README.md`).
- **No signed sign-off exists.** The gate's report never says `"signed"`;
  the sign-off check in `pif-check` verifies digests and goals but not a
  signature (`pif-check/README.md`).

By the repository's own status words, the checker is a *Prototype* with the
*Tested* badge. It is not
*Kernel-checked* itself, and no claim in the repository is labelled through it
yet.

## The design: untrusted producers, one small reader

VER32, a draft spec (PR #20009, merged 2026-11-25), draws the trust boundary as a table. Anything
that produces a proof is untrusted for validity: a Lean exporter, a Rocq
converter, our own case-split procedure. They all emit one format, the Proof
Interchange Format (PIF): line-oriented, one record per line, backward
references only. The trusted side is short: the kernel, the PIF reader with
SHA-256 and the import resolver, the gate-side code that decides which theorem
is accepted for which claim, and the printer a signer reads goals through.

The spec's table of "a wrong producer can..." is the part worth reading. An
ill-typed term is rejected by the kernel. A well-typed proof of a different
statement than the claim is caught by comparing the theorem's type with a signed
goal. A file that declares `axiom propext : False` is rejected because a claim
file may declare no axiom except pinned ones. A producer cannot supply a recursor,
because the format has no place for one: the kernel derives recursors itself.

The spec is also blunt about the limit. A converter that mistranslates a source
statement yields a true theorem about something else. Trust moves into the
converter for *meaning*, even though it never has any for *validity*. That is
why the signed object is the canonical term of the goal.

## What the kernel checks

`lean-kernel` implements Lean 4's type theory, written from its documented
rules (`code/packages/rust/lean-kernel/README.md`). It has hash-consed
expressions in de Bruijn form, universe levels, an append-only environment,
`infer` and `check`, weak-head normal form with beta, zeta, delta and iota
reduction, definitional equality with proof irrelevance and eta for functions,
and single non-nested inductive types with derived recursors. Declarations go
in through `add_declaration` or `add_inductive`, and the environment is left
unchanged on error. Every limit (call depth 200, term depth 1000, 2M steps, 4M
new expressions) fails closed with `ResourceLimit`.

The milestone in PR #20032 (merged 2026-11-25) is the PIF reader. Its test
reads the VER32 section 4.6 worked example
(`lean-kernel/tests/fixtures/worked-example.pif`) under the strictest
claim-file rules and has the kernel check, end to end from the PIF text, that
a Boolean `and` is commutative. The example declares its own `Bool`, `Eq` and
`Pif.and`; it is a worked example of the pipeline, not one of the repository's
gate functions. A second test edits one record of the proof
(`eapp 43 42 17` to `eapp 43 42 18`), which is still well-formed PIF, and
asserts the kernel refuses it. That test is the difference between "checked"
and "assumed".

The same PR records a bug. A security review found that hashing a legal
2 MiB name millions of times cost hours of CPU, a denial of service in the
trusted base. The fix caches a structural hash in `Name` and caps names at
4 KiB. A related lesson (`lessons.d/a-hostile-dag-test-for-a-checker-with-a-call-depth-limit.md`)
records a test we got wrong: a well-typed doubling DAG was rejected at depth
because the kernel's 200-deep recursion limit, not the reader's 1,000, is what
binds. We now assert acceptance at 90 doublings and rejection at 499.

## How big is the trusted base

The budget comes from VER11a section 4.2: a total of at most 8,500
non-blank, non-comment lines of Rust for the kernel, with a row per part.
`lean-kernel/tests/ceiling.rs` enforces five of those rows, plus a 40-line cap on
a test observer, and a second test fails if a source file is not listed in any
row. A line counts if, after trimming, it is non-empty and does not begin with
`//`, so doc comments are free. That is deliberate: the source is written to be
read.

We measured with the same rule. At `94390dfc82`:

```sh
M=origin/main
for f in $(git ls-tree -r --name-only $M code/packages/rust/lean-kernel/src); do
  git show $M:$f | awk -v f="$f" '{s=$0; gsub(/^[ \t]+|[ \t]+$/,"",s)}
    s!="" && substr(s,1,2)!="//"{n++} END{print n+0, f}'
done
```

| Part | Counted lines | Budget |
|---|---|---|
| Names, levels, expressions | 1,182 | 1,200 |
| Errors, local context, environment, checker, `infer` | 754 | 1,500 |
| `whnf` and `is_def_eq` | 328 | 2,200 |
| Inductive types | 549 | 1,800 |
| PIF reader (`pif.rs`) | 593 | 600 |
| Test observer | 25 | 40 |
| `lib.rs`, `name_tests.rs` (unbudgeted) | 108 | none |
| **All of `lean-kernel/src`** | **3,539** | 8,500 total |

Two cautions on reading that table. The kernel is at 3,539 against 8,500
because several budgeted parts do not exist yet (literals, mutual and nested
inductives, quotients, lazy delta); we expect it to grow, and the budget is
revisited once after a feasibility reading and then only by owner decision
(VER11a section 4.2). Second, the reader sits at 593 of 600
only after work: a lesson records that the first complete reader was 756
counted lines, mostly rustfmt splitting one-line checks into four, and that
the fix was reshaping the code rather than dropping a rule
(`lessons.d/a-line-budget-ceiling-on-rustfmt-formatted-code-is-eaten-by-rustfmt.md`).

Kernel lines are not the whole trusted base. VER32 section 1.1 also trusts
SHA-256, the import resolver, the printer and the gate-side binding code. That code is
`pif-check` (`tcb.pif.gate-binding`), and its `src` is 6,417 counted lines by
the same command, almost twice the kernel, because it holds the resolver, the
environment chain, canonical term encoding, goal digests, footprints, the
printer and a dependency-closure diagnostic. `bignum-core` (used for `Nat`
literals) and the SHA-256 crate are further trusted code that we did not
measure here. Both crates use `#![forbid(unsafe_code)]`. `lean-kernel` depends only on
`bignum-core`; `pif-check` depends on `lean-kernel` and the repository's own SHA-256, and
neither has a third-party crate.

The honest summary is that the kernel is small and the gate around it is not.
The gate is where most of the remaining review effort belongs.

## What the gate adds

The kernel decides whether a declaration is well typed. It does not decide
which files it was shown or which theorem counts for which claim. `pif-check`
does. It verifies the SHA-256 of every file against a fixed, ordered chain,
and runs the reader with a class per role (prelude, ADL, library, model,
axioms, unsigned proof-side, claim), and refuses a base that is neither
allow-listed nor covered by a sign-off unless an explicit
`--unsafe-no-allow` flag is given. It then computes the axiom footprint of each theorem:
anything not registered counts as an unclassified assumption, including
`propext`, `Classical.choice` and `Quot.sound` (CHANGELOG, `pif-check` 0.3.0).

PR #20562 (merged 2026-12-01) is a small example of the style. It adds
`--dependency-closure CLAIM-ID` to the strict diagnostic, a per-file count of
the declarations a checked goal uses. Its description says the output is
"diagnostic evidence" and "adds no certificate, signer authentication, or
authorization decision", and that requests fail completely before output.

## What actually is kernel-checked on main

Beyond the worked example, the kernel-checked material on `main` is mostly the
generated ADL layer: `Adl.Nat.beq` and its four constructor equations (PR
#20530, merged 2026-11-30), plus the core, Int, Int additive, Int multiplicative and order layers,
committed as `code/specs/data/pif/adl-*.pif`. Tests regenerate each file
byte for byte and read it back through the kernel. A generator for proof-only
helpers, including soundness and completeness of `beq`, is also on `main`
(`adl-prelude/src/nat_reflection.rs`). The universal `beq_spec` theorem paired with a
claim, which the gate would need, is only described as frozen local work in
the backlog. We found no generator for it on `main`.

Logic gates themselves carry Warrant evidence of other kinds. The gate
crate's proof manifest records every steps-bound obligation as `not-live`
because the Rust front end refuses many gate sources, and its `BUILD` still
passes `--allow-unverified` to the report checker
(`rust/logic-gates/BUILD`, `evidence/proof-manifest.json`).

## What is assumed

The assumption catalogue sorts every assumption into a bucket
(`code/assumptions/buckets-v1.json`, VER31). Bucket (a) is the accepted
platform baseline: 35 ids covering the compiler, machine code, microarchitecture,
gates, physics and the operating system. The one recorded kernel-trust decision is that we trust the
compiler that builds our verifiers, as Lean does (`tcb.rust-toolchain.trusted`);
CPU and gate-level models are baseline by a layer rule, not goals (VER31 section 3.1). Bucket (b) is five
statement ids, closed by an owner's sign-off of the Warrant statement. Bucket (c) is 44
own-gap ids, and these do block a `proved` label.

The proof checker itself is bucket (c), on purpose. The older checker ids
`tcb.drat.checker-correct` and `tcb.report.checker-correct` are (c), with the
rationale "the owner declined kernel trust". The Lean-logic kernel's own id,
`kernel.checker.correct`, is registered only in the unsigned proposal
`buckets-v2.proposed.json`, which no gate reads, with the rule that no claim is `proved` while it is
open and that it is closed by independent agreement, never by argument. So,
as the repository stands, nothing the kernel checks raises a claim's label.

The `ct-compare` assurance report gives one claim, `ct_eq_u64_soundness`, the
generator label `proved` at rung R0. That label comes from the earlier
propositional route, not from this kernel: it rests on a DRAT certificate of
kind `trivial-miter`, which the backlog describes as the fixed x and not-x
refutation (WD-005), and the generated `ASSURANCE.md` computes the claim's rung
as `checked`, not `proved`, because 20 bucket (c) assumptions remain open. Its proof block lists 53 assumptions, including `compiler.preserves_timing` and several `gate.*` ids. We think the
list is useful: it writes down what any `proved` label here would rest on, a
trusted compiler and CPU among them.

## Check it yourself

```sh
cd code/packages/rust
cargo test --locked -p lean-kernel --test ceiling
cargo test --locked -p lean-kernel --test pif_worked_example
cargo test --locked -p pif-check --test control_binding_diagnostic
```

The first enforces the line budgets and fails if a source file is uncounted.
The second reads the worked example, checks the theorem, and checks that a
corrupted proof is refused. The third runs the opt-in control-binding
diagnostic tests. We have
not run them for this post; the line counts above come from the awk command.
If a claim here does not trace to a pull request, a path or one of those
commands, please treat it as unverified.
