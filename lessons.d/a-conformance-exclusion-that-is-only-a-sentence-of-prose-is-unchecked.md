---
category: Testing & coverage
---

# A conformance exclusion that is only a sentence of prose is unchecked: run the excluded machine on the vector and require the stated cause, and never count a halted-start vector as opcode coverage

The first ingot4-isa-conformance round (issue #22230) excluded machines from vectors with a free-text
`why`, and a test that only searched `why` for keywords.  54 of 61 netlist exclusions turned out to
be limits of the adapter (no TEST pin, no way to load a stack, no halted start), not of the netlist,
and some 4004-oracle votes passed only because the PC was masked to W bits.  The opcode-coverage test
also counted `HALTED.*` vectors (whose first byte is in the opcode's row but which execute nothing),
so deleting every executing vector of an opcode still passed.

Fix: drive the real machine (`TopCpu`) instead of an adapter, run every excluded machine on the
vector in the test and require it to refuse or disagree for the stated cause, count a 4004 oracle's
vote at W = 8 only if it agrees without the mask, count only executing vectors as opcode coverage,
and add a test that the coverage rule fails on a filtered vector list.  A check that cannot fail is
not a check: always write the test that makes it fail.
