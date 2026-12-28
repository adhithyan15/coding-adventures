# PAPERS00: Historical papers reading march

Spec-first plan for the reading project: march through computer science
history oldest-first, turn old designs into understanding and code, and
publish what is new. This spec PR lands before any execution PR.

## Goal

Many modern designs rehash old ones that were never built. For each
paper: understand what was proposed, what kept it theoretical rather
than practical, and whether practicality has arrived now. In the other
direction, take real problems met in this repo and turn the general
ones into papers. Scope is all of computational research (security,
operating systems, networks, languages, ML, and the rest), marched
chronologically within each thread.

## The loop (per piece)

1. Read the full paper text; link it from the note.
2. Write the insight note: what the paper does, intuitions to carry,
   gaps with open-or-closed-by status, the lost future.
3. Add or graduate the wayback card (Research first, code later).
4. Implement the smallest reusable block the paper seeds.
5. Start the next piece only when the current one is done.

Complexity grows one piece at a time. Testing uses our own
test-bootstrap libraries only, never third-party runners.

## Feeds

Papers-in (chronological queue, working):

| # | Year | Paper |
|---|------|-------|
| 1 | 1936 | Turing, On Computable Numbers |
| 2 | 1965 | Corbato and Vyssotsky, Multics overview |
| 3 | 1973 | Hewitt et al., Actor formalism |
| 4 | 1984 | Birrell and Nelson, Implementing RPCs |
| 5 | 1986 | Accetta et al., Mach |
| 6 | 1987 | Ungar and Smith, Self |
| 7 | 1987-88 | Sun: XDR, ONC RPC, NFS |
| 8 | 1988 | Fidge and Mattern, vector clocks |
| 9 | 1989/98 | Lamport, The Part-Time Parliament |
| 10 | 1995 | Engler et al., Exokernel |
| 11 | 1995 | Pike et al., Plan 9 from Bell Labs |

Repo-out (paper candidates from real repo problems):

| Candidate | Problem | Status |
|-----------|---------|--------|
| SafeX checked regex | CodeQL ReDoS alerts on backtracking engines | spec exists, conformance in review |

## Publish track

A repo idea becomes a paper only with a novel checkable claim, a
prior-art comparison, and evaluation (proof, corpus study, or measured
numbers). Aim at a workshop first, then a full venue. The SafeX claim
in shape: grammar-level resource bounds plus API enforcement that
makes unbounded fallback inexpressible.

## Constraint showcases

Simulators show the constraints the authors worked under and give readers
a way to measure the effects of an implementation choice. The Turing
showcase uses a bounded tape interpreter to compare transition dispatch
at the same tape execution.

## A queryable record of each paper

The Turing pass starts from the existing claim records and CAS snapshot.
The Adj dictionary gives each paper and claim a stable identifier and
records the wording of each claim as a surface form. Its rulebook lets a
reader enumerate `paper_claim(paper_section(Paper, Section), Claim)`
and retrieve the evidence for every answer. The JSON claim records remain
the editorial source for the wording, section number and evidence.

A single-span claim is a fact with a pinned quote. When a claim uses
several spans, the rule carries the first pin and requires a separate
pinned fact for each remaining span. The pins use exact UTF-8 byte offsets
in the existing snapshot. Quote text must identify a unique span in that
snapshot. `adj-verify` must replay a query over the whole first corpus and
confirm 26 answers and all 39 pins. Verification covers the exact text
and proof steps. The editorial review establishes what those excerpts
support and which conclusions are historical interpretation.

Retain the explanation and verification trace when reviewing an answer.
Present the inputs, ordered rule and fact steps, cited evidence, and any
computations that led to the result. Record which steps replayed, failed,
or were left unchecked. Reviewers use the trace to locate assumptions
or evidence that can produce a wrong answer. Exercise at least one
localized failure when evaluating a new trace or verification change.
[Trace follow-up](https://github.com/adhithyan15/coding-adventures/issues/23861)

## Execution order

1. This spec PR (spec plus learning-track scaffolding).
2. One execution PR per piece: note, wayback card, smallest block.
3. Publish track runs alongside once a candidate has its evaluation.
