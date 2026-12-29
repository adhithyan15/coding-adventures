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

### A reading without redistribution clearance

The 1965 Multics overview separates two questions. Can a reader identify
the edition and check a passage? Can we redistribute those bytes as a
CAS object? Until the second question is settled, keep a citation-only
record under `data/papers/citations/`. Record the publication, the
particular rendering consulted, its URL, byte count, SHA-256 and rights
status. Give each proposed claim a stable ID, a paraphrase, a section
locator and a half-open range in those exact response bytes. Check the
whole digest before using any range. A different rendering requires
fresh review of the locators.

Keep these records outside the CAS, the verified claims directory and
generated Adj answers. Admission to the verified corpus requires a
rights-reviewed snapshot, evidence review and replay of the pins.
Distinguish design claims from evidence of operation and later adoption.

For Multics, compare reading a whole immutable object with positional
reads and a read-only mapping of the same spans. Validate identical
outputs before timing. Report the object size, access pattern, setup
costs, cache conditions and a workload where the choice loses.

## Row 5: Mach (1986) message-page copy experiment

The Mach reading is citation-only because the proceedings copyright notice
does not grant permission to redistribute the article. The experiment is
synthetic: it models one 16,384-byte send-time message view and compares an
eager snapshot with two-owner copy-on-write while A writes in flight and B
writes after receive. It does not call a kernel or measure throughput. The
expected 18 rows, independent byte oracle, split formula, density counterexample,
and Adj proof-versus-semantics controls are specified in
[`PAPERS00-mach-1986-experiment.md`](PAPERS00-mach-1986-experiment.md).
The citation-only reading note is
[`1986-mach.md`](../learning/papers/1986-mach.md). Its reproducible report,
byte-addressed snapshot, and generated Adj inputs live together under
[`experiments/mach-1986/`](data/papers/experiments/mach-1986/).

Keep the paper's VM design and reported measurements separate from this IPC
cost model. Compare only the bounded send-time snapshot question with the
paper's temporary-mapping discussion and later pinned VM/message-copy practice.
Store no source scan, OCR, quotation, figure, or paper-derived byte pin.

## Execution order

1. This spec PR (spec plus learning-track scaffolding).
2. One execution PR per piece: note, wayback card, smallest block.
3. Publish track runs alongside once a candidate has its evaluation.
