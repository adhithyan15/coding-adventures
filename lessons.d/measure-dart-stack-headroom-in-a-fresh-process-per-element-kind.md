---
category: Compiler / VM / language pipeline
---

# Measure Dart stack headroom in a fresh process, per element kind

The first headroom numbers for the Dart `GrammarParser` (#22210) came from
bisecting the overflow inside one process. Every probe there ran code that
earlier probes had already warmed up, and the VM had optimized it. In a fresh
process, where the descent runs unoptimized code, the plain paren grammar
overflowed at 1,214 open rules rather than 1,558. An AOT binary went about
twice as deep as either. An attacker gets the fresh-process case by sending
the deep input first.

Unoptimized frame sizes also differ by element kind. With one unit set to a
group frame, sequences, alternations, repetitions and lookaheads cost about 2
units, a separated repetition 2.4, and an open rule about 2. Charging every
element one frame would have overstated the headroom 2.4 times for separated
repetitions.

What to do: measure stack depth in a fresh process, with one process per
probe. Measure one shape per element kind (200 nested elements per rule
level), plus rule chains and left recursion. Weight each kind by what it
costs, and put the limit at a quarter of the lowest weighted overflow. Keep a
test that re-runs those probes in fresh processes and fails below four times.
For the Dart version, see
`code/packages/dart/parser/test/grammar_parser_headroom_test.dart`.
