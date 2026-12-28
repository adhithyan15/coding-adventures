# PAPERS00: Actor scheduling experiment and evidence contract

This spec defines a reproducible, bounded comparison inspired by Hewitt,
Bishop, and Steiger's 1973 Actor paper. It is an experiment about two
schedulers, not a claim that the paper measured scheduling fairness and not a
change to the actor runtime.

## Source and rights boundary

The publication is *A Universal Modular ACTOR Formalism for Artificial
Intelligence*, in the Third International Joint Conference on Artificial
Intelligence (Stanford, 1973), pp. 235–244. The printed byline is Carl Hewitt,
Peter Bishop, and Richard Steiger. Publisher metadata expands the second
author to Peter Boehler Bishop. The eleven PDF leaves are numbered 235–245;
leaf 245 continues acknowledgments and bibliography. The publisher metadata
asserts IJCAI copyright and no affirmative redistribution permission has been
established. Store citation metadata only: no PDF, OCR, extracted text,
quotation, historical claim byte pin, or publication export. Because the PDF
is compressed, printed-page and PDF-leaf locators are navigational locators,
not byte anchors.

The cataloged publisher PDF was checked as 6,897,844 bytes with SHA-256
`5be6f82a767a047beb1a390394734137c8bd8fe7cfa007d4ebe4a0ef54584fd8`. The
publisher entry is `https://ijcai.org/proceedings/1973/31`, metadata is
`https://ijcai.org/proceedings/1973/31.json`, and PDF is
`https://ijcai.org/proceedings/1973/0031.pdf`. Verify the metadata and PDF
identity before any later reading update; never treat OCR offsets as PDF byte
positions.

The paper's p. 235 motivates actors and representation independence; p. 238
describes scheduling as a decision after an actor is sent a message and
discusses intention-aware ordering; p. 239 proposes hardware specialization;
p. 240 describes events, causal partial order, and shared continuations; p.
241 says a send does not presume that a target ever replies. These are paper
descriptions or proposals, not performance measurements. The paper does not
establish a universal mailbox policy or round-robin fairness theorem.

## Scope and model

Compare two deterministic schedulers on identical actor/mailbox inputs.

* **Restart-first baseline:** insertion-ordered actors; copy the current actor
  entries for each scan; deliver one message to the first eligible IDLE actor;
  restart the scan after each delivery; stop on a complete empty scan. This
  pins the behavior in `actor/actor_system.py` at main commit
  `c8d8a773fb3a1a32adb26424cd08a1e156069461`, `run_until_idle` lines 331–372.
* **Snapshot-round candidate:** copy actor order once at the start of each
  round; each eligible actor may deliver one message at its turn; stop after a
  full round with no delivery. New actors wait for the next snapshot. Actors
  stopped before their turn are skipped. Messages sent to an actor whose turn
  has not passed may be received in that round.

Both models use FIFO mailboxes, append self-sends at the tail, preserve stable
actor identity, and enforce an explicit maximum-delivery budget. Events record
each send and receive so causality, mailbox order, conservation, and exact
replay can be checked. The candidate is not asserted to match the historical
paper or any general fairness guarantee.

## Workloads and measurements

Use deterministic actor counts N in {2, 16, 128}. A and B begin ready and all
other actors begin idle. A self-sends until it has taken H turns, with H in
{1, 2, 8, 64}; B has one message. Test actor orders A/B and B/A, plus idle
prefix and tail-only placements. Run a separate all-ready active-count sweep.
No random values or wall-clock timings are used.

Record actor entries copied, eligibility probes, deliveries, scans/rounds
(including the final empty scan), one-based first dispatch rank for B, and
maximum intervening deliveries while B remains ready. Report each cost
separately; do not combine unlike counters into a speedup. For N=2, A before B,
H=8, expected baseline order is `AAAAAAAAB`, B rank 9, total deliveries 9,
20 copied entries, and 12 eligibility probes. The candidate gives B rank 2
with the same nine deliveries, 18 copied entries, and 18 eligibility probes.
The extra probes are a real trade-off. Include the likely loss where a lone
busy early actor forces repeated scans while later actors are idle.

The candidate's required negative control deliberately restarts after each
message; it must fail the B-rank bound while retaining the same final delivery
count. Additional negative controls reject inverted FIFO order and an
unbounded self-send. Correctness checks cover exact per-actor FIFO, send-before-
receive causality, conservation/no duplicates, self-send budget, empty input,
creation deferred to next round, stop handling, and reproducible report bytes.
Compare final states only for workloads whose result is independent of
scheduling.

## ADJ evidence and replay

The paper is bibliographic context only. A separate experiment dictionary,
rulebook, and query may explain only original generated experiment observations.
Use distinct IDs for input workload, scheduler policy, and observed result.
Generate a tiny UTF-8 JSON report and derive its SHA-256 pin directly from the
report bytes in the runner; the report is the only byte-anchored source. Keep
Turing dictionary, rulebook, verified claims, and snapshots unchanged.

For H=8, the independent expectation is B-rank 9 for restart-first and 2 for
snapshot-round, with difference 7. Trace the ordered inputs, formula operands,
computed result, cited rule comparison, exact evidence bytes, and replay
verdict. A shifted evidence pin must fail with first-failure localization. A
deliberately incorrect interpretation may replay successfully with an
accurate pin but must fail an independent semantic expectation check; replay
validity is not conclusion correctness. Any confirmed ADJ provenance or answer
defect requires a minimal reproducer and issue before workaround or historical
claim changes.

## Comparisons and exclusions

The note may compare the experiment's explicit policy with Erlang signal
delivery guarantees, Akka dispatcher throughput, and D19's sequential runtime
contract at the pinned main revision. Similarity does not establish descent or
novelty. Explain that commodity runtimes allow scheduler policy variation
without the paper's proposed special-purpose hardware. Keep any D19 runtime
correction in its own issue and change.

No production scheduler modification, hardware claim, general fairness proof,
wall-clock benchmark, protected source redistribution, CAS publication, or
claim that the experiment reconstructs a historical implementation is in
scope.

## Verification contract

Use repository Python test-bootstrap only. Provide one command to regenerate
the report and compare two independent runs byte-for-byte. Run the actor
experiment tests, the existing Turing claim verifier and renderer check, and
affected `adj-lang-cli` integration tests. Document the exact source boundary,
observed counters, negative controls, replay command, and review receipt in
the eventual paper note. Update the paper queue and index only after the
experiment evidence is reproducible.
