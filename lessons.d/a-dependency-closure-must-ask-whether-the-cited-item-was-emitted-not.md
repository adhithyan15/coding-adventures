---
category: Testing & coverage
---

# A dependency closure must ask whether the cited item was emitted, not whether it passed

In `hw-proof` slice 2 the citation closure (VER18 8.8: a claim stated under an invariant is emitted
only if the invariant and reset claims it cites are emitted in the same run) failed review twice on
the same check. The resolver asked "did the cited job's `prove` return Ok?", and each fix patched one
more reason a job that passed could still emit nothing. The second failure: a `bmc` claim named
`gate/c/inv/base` made the invariant claim `gate/c/inv` lose its rows to a duplicate row id, and the
step claim that cited it was still emitted, citing a row of the bmc claim and a row nobody emitted.

"Passed" and "emitted" are different predicates, and only the second is the contract. The durable
fix made the contract structural instead of enumerated:

- Compute the emitted set as a **least fixed point**: an item enters only after everything it cites
  has entered, and rows are only ever taken from that set. Any refusal reason, present or future,
  then propagates to every citer with no code naming the reason, and a cycle (no first member)
  never enters. A greatest fixed point ("start with everything, strike what fails") keeps cycles.
- Resolve a citation to the **item's identity** (its position in the job list), never to an id
  string that some other item's output can also carry.
- Make ambiguity of the list itself (two jobs that could emit the same row id, known from their
  shapes before anything runs) an error of the **whole list**, not a refusal of whichever came
  second: otherwise the result depends on the order.
- Give every entry point (`gen`, `check`, `closure`) the same resolver, and audit the result on
  the output alone before printing.

When a review finds a second instance of "X was refused but its dependent was emitted", stop adding
cases: the predicate being asked is the wrong one. Test the invariant itself with a property test
over random lists whose oracle reads only the output.
