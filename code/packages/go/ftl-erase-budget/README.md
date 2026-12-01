# ftl-erase-budget (Go)

A pure classifier for completed erases, remaining budget, and incomplete erase
state. A block with remaining capacity is `Ready` unless an erase is partial,
in which case it is `ResumeOnly`; zero remaining capacity is always
`Exhausted`. Inputs are read-only and output is detached.

The runtime uses only the Go standard library. The test-only composition uses
the local admitted `ftl-nand-relocation` and `nand-block-erase-cuts` modules.
The fixture adapter rejects duplicate or unknown keys, invalid UTF-8, trailing
values, depth over 32, files over 64 KiB, wrong token kinds, and counters above
9,007,199,254,740,991. It validates declarations with an independent integer
model before runtime replay.

Run from this directory with Go 1.26.1 and `GOTOOLCHAIN=local`:

```sh
sh -e BUILD
go test -run=^$ -fuzz=FuzzParseEraseBudgetFixture -fuzztime=2s -parallel=2
go test -run=^$ -fuzz=FuzzEraseBudgetStateVectors -fuzztime=2s -parallel=2
GO=/path/to/go python3 tools/check_mutations.py
```

Tests enumerate small counter/ceiling/marker combinations, run seeded state
vectors, and drive the relocation controller through before-accept,
after-prefix, after-media, and acknowledged erase cuts. The controller trace
checks that incomplete work resumes once, independent blocks account
independently, and live logical bytes remain readable.

On Go 1.26.1 Linux/amd64, `sh -e BUILD` passed with 100% package statement
coverage, and the separate fixture and state campaigns passed 45,000 and
110,000 executions. The clean mutation control passed and all three named
mutants failed their intended focused assertion. The test binary passed under
Linux/386 QEMU; a Windows/amd64 test binary cross-compiled successfully.

The independent review compared 388,530 block outcomes across 42,808
layouts, including 22,593 typed refusals and all seven block declarations in
the three fixture cases. The admitted relocation runtime matches
`e733d2dbb5fd`. An independent fenced evacuation replay spent a partial
copy destination, replanned to a fresh spare, and checked all four erase cuts
at a ceiling of one. The final completed erase exhausted the budget whether
or not acknowledgement arrived. Both live values remained readable.

The retained state-vector fuzz target uses a bounded 2,304-byte maximum frame:
one block-count byte, an eight-byte little-endian ceiling, then a full-width
little-endian completed count and an independent 0/1 marker byte for each
block. Ordinary named seeds replay the portable maximum, the next invalid
ceiling, the largest uint64 count, zero budget, zero and oversized geometry, maximum
valid geometry, all eligibility classes, and equal high counts with both marker
values. Truncated count records and missing marker bytes have exact-length
refusal witnesses. The seed checks run in the native suite even when guided
fuzzing is disabled.

Independent review repeated both fixed fuzz budgets and cross-architecture
checks. Disposable decoder variants that truncated a completed count or the
ceiling to 32 bits, or discarded the marker byte, each failed the named
high-count seed at the full-width decode assertion.
