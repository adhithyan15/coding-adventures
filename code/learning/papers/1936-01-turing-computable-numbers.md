# Turing (1936): On Computable Numbers

Paper: A. M. Turing, "On Computable Numbers, with an application to the
Entscheidungsproblem". Received 28 May 1936, read 12 November 1936.
(Year for the wayback card: 1936.)

The [Adj corpus and provenance ledger](../../specs/data/papers/PROVENANCE-LEDGER.md)
make the paper's 26 extracted claims queryable with their source spans.

## What the paper does

Turing asks what it means for a number to be calculable "by finite
means", and answers with a machine: finitely many m-configurations
(states), a tape of squares, one scanned square. Each step is fixed by
the pair of current state and scanned symbol, and does at most one
small thing: print, erase, move one square left or right, change state
(Sections 1-2). A number is computable when a circle-free machine (one
that keeps printing digits forever) writes its decimal.

Three results carry the paper. First, machines can be written down as
data: every machine table becomes a standard description and then a
description number, so programs are just integers (Section 5). Second,
one universal machine can read any description number and do what that
machine does (Sections 6-7). Third, no machine can decide in general
whether a machine is circle-free, so the Entscheidungsproblem has no
solution: definable does not mean computable (Sections 8, 11).

## Intuitions to carry forward

1. Start from the human computer. Section 9 justifies the machine by
   watching a person calculate: bounded attention, finite symbols,
   finite states of mind. The machine falls out of that analysis.
2. Programs are data before computers exist. The description number is
   the first serialization of a program, and the universal machine is
   the stored program, thirteen years before EDSAC ran one in 1949.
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

## The lost future

The universal machine sat as mathematics for over a decade. Its
reusable seeds for us: the Section 2 machine table plus stepper (piece
2), standard descriptions as a first bytecode (piece 3), and the
Section 4 skeleton tables, which are macros and subroutines before
assemblers existed.
