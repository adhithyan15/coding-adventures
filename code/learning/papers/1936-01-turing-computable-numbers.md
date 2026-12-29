# Turing (1936): On Computable Numbers

A. M. Turing's paper was received on 28 May 1936 and read on 12 November
1936, the year shown on the Wayback card. The journal volume appeared in
1937. [Paper and publication record](https://doi.org/10.1112/plms/s2-42.1.230)

The [Adj corpus and provenance ledger](../../specs/data/papers/PROVENANCE-LEDGER.md)
make the paper's 26 extracted claims queryable with their source spans.

## What the paper does

Turing asks what it means for a number to be calculable "by finite
means", and answers with a machine: finitely many m-configurations
(states), a tape of squares, one scanned square. In an automatic machine,
the current state and scanned symbol determine the action. The machine
can print or erase on the scanned square, move at most one square in
either direction, and change state (Sections 1-2). A number is computable
when a circle-free machine, one that keeps printing digits forever,
writes its decimal.

Three results carry the paper. First, machines can be written down as
data. Turing defines a standard description for a machine table and then
encodes that description as a number (Section 5). Second, the universal
machine can follow another machine when supplied with that machine's
standard description on tape (Sections 6-7). Third, no machine can decide
in general whether a machine is circle-free, so the Entscheidungsproblem has no
solution: definable does not mean computable (Sections 8, 11).

## Intuitions to carry forward

1. Start from the human computer. Section 9 justifies the machine by
   watching a person calculate: bounded attention, finite symbols,
   finite states of mind. The machine falls out of that analysis.
2. A machine description can be input to another machine. Turing's
   result was a mathematical construction. The Manchester Baby ran a
   stored program on 21 June 1948 while testing CRT memory. Cambridge
   logs the first EDSAC program on 6 May 1949 and describes its later
   use for routine user calculations. [Manchester Baby](https://www.computerhistory.org/timeline/1948/) ·
   [Cambridge Computer Laboratory chronology](https://www.cl.cam.ac.uk/events/EDSAC99/history.html)
3. Limits come free with the model. Once machines are enumerable, the
   diagonal argument turns from a paradox about reals into a proof
   about what no machine can decide.

## Gaps, and who closed them

1. No notion of efficiency. "Computable" covers machines no one could
   ever run to completion. Closed by complexity theory: Hartmanis and
   Stearns (1965) made time and space a subject, Cook (1971) and Karp
   (1972) drew the feasibility map.
2. Informal justification. Section 9 appeals to intuition about human
   computers. Substantially addressed by Gandy (1980), who axiomatized
   what a discrete deterministic mechanism can do, and later work by
   Sieg on the same program.
3. Restricted decision problems. Turing notes his unprovability formula
   needs only few quantifiers, leaving open where decidability breaks.
   Closed by the prefix-class classification program, summed up in
   Borger, Gradel, and Gurevich, The Classical Decision Problem (1997).
4. Lambda-calculus equivalence sketched. The appendix outlines it only.
   Closed by fuller proofs soon after, including Turing's own 1937
   correction note.
5. Physical scope of the thesis. Whether every physically realizable
   process is Turing-computable. Partly open: Deutsch (1985) extended
   the story to quantum computation; hypercomputation proposals remain
   contested and unphysical. No publishable gap claimed here yet.

## Tape constraint showcase

Run `python3 code/learning/papers/turing_tape_showcase.py` to supply machine
descriptions as JSON and follow a bounded tape execution. On an input of
128 ones, both host dispatchers move the head 129 times and leave 129 ones
on the tape. The indexed dispatcher does 130 lookups, including the final
miss. The model retains the one-square movement constraint throughout.
[Showcase specification](../../specs/PAPERS00-turing-tape-showcase.md)

| Rows in the description | Comparisons, active rows first | Comparisons, active rows last | Rows visited to build the index |
| ---: | ---: | ---: | ---: |
| 4 | 134 | 392 | 4 |
| 32 | 162 | 4,032 | 32 |
| 128 | 258 | 16,512 | 128 |

These are operation counts for one input. The linear search benefits from
reachable rows appearing first, and the map costs memory and a pass over
the description before the first step. The Python output reports that
additional storage. The erase-and-revisit example shows a write to a new
cell, then a reread of the erased cell. A shorter budget stops on the same
trace prefix. The host interpreter illustrates constraints of the model in
a way that can be replayed and measured.

## Inspect an Adj answer

Run these commands from the repository with the Adj CLI binaries installed.

```sh
adj-lang-cli --explain code/specs/data/papers/turing-1936.query.adj
adj-verify code/specs/data/papers/turing-1936.query.adj \
  --snapshots code/specs/data/papers/cas/objects/sha256
```

The explanation lists each rule, the supporting facts, and their quotations.
The verifier records ordered replay results and locates a failed source pin
by proof step and byte offset. During source review, inspect that same path
to check how the quoted text supports the historical claim. [Provenance ledger](../../specs/data/papers/PROVENANCE-LEDGER.md)
