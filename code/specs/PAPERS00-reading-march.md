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

Simulators do double duty: they show the constraints the authors
worked under, then the same idea with those constraints removed. The
Turing showcase is a correct but impossibly slow universal machine
beside the idea freed from the tape.

## Execution order

1. This spec PR (spec plus learning-track scaffolding).
2. One execution PR per piece: note, wayback card, smallest block.
3. Publish track runs alongside once a candidate has its evaluation.
