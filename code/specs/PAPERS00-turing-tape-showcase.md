# Turing tape constraint showcase

Turing's 1936 paper first describes the operations of an automatic tape
machine. Section 5 turns machine tables into standard descriptions and
description numbers. In Section 6 a universal machine processes a standard
description supplied on its tape. This showcase runs a bounded model with a
host interpreter. Its input is a machine description encoded in JSON.

## Machine contract

A description specifies an initial state and a finite ordered list of rows.
Each row gives a state, a scanned symbol, a replacement symbol, a head
movement of one cell left or right or no movement, and a next state. A pair
of state and scanned symbol identifies at most one row. State names are
nonempty strings. A symbol is one character, with `_` representing blank.
The interpreter rejects malformed rows and repeated transition keys before
running.

The head starts at position zero. The supplied input occupies successive
cells starting at zero. The tape is blank elsewhere and addresses can be
negative. Each transition changes only the scanned cell, moves the head by
the row's displacement, and changes state. Erasing restores the blank
symbol. The runner stops when the current pair has no transition or the
supplied step budget is exhausted. It records both cases distinctly.

Record each transition's source and destination state, read and written
symbols, and old and new head positions. Record the final nonblank tape in
address order. The number of head moves and distinct visited cells describe
the modeled tape. Measuring movement separately lets the reader see the
same tape constraint under either host implementation.

## Dispatch comparison

The baseline searches rows in their description order. The candidate
constructs a map keyed by state and scanned symbol and looks up one key per
transition attempt. This is the indexing pattern used in the repository's
[deterministic finite automaton](../packages/python/state-machine/README.md)
applied to tape transitions. The two variants share the same tape
interpreter and must agree step for step, on the final tape, and on the stop
reason.

Run the same unary extension input with 4, 32, and 128 transition rows.
Only two rows are reachable on that input. Place those rows first and last
to show the effect of row order on linear search. Report row comparisons,
map lookup calls, the number of rows visited to construct the map, and
the map and key storage as reported by the host Python runtime. The
interpreter also runs an erase-and-revisit example, and a bounded prefix
that reaches the step limit. Operation counts characterize these
fixtures and the selected dispatch designs.

## Historical handoff

The reading note identifies the description supplied to Turing's universal
machine and documents the Manchester Baby and EDSAC as separate hardware
milestones. Extend the Section 1 claim's citation to cover writing and
erasing as well as head motion. Regenerate the Adj rulebook and verify all
26 claims with 39 source spans.

The Wayback card links to the note, this spec, and the runnable command as
a prototype. Run it from the repository with
`python3 code/learning/papers/turing_tape_showcase.py`.
