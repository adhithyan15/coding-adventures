# RV32I branch-depth input fixture, version 1

`input.json` is the portable input and expected-result fixture for
[HOS-D08](../../HOS-D08-rv32i-branch-depth.md). `schema.json` defines its
strict JSON shape. It contains one RV32I guest and expected results for the
classic five-stage and six-stage pass-through-IFBUF configurations. It is an
architectural and cycle expectation, not a captured pipeline trace or
instruction replay.

The expected state was derived from the literal RV32I fields: BEQ compares x0
with x0 and targets PC 16; only the target ADDI and ECALL execute after it.
The complete 256-byte RAM image is included both before and after execution.
The final explicit padding word at PC 40 ensures the last six-stage fetch is
a valid NOP rather than zero-filled memory.
Wrong-path SW at PC 4 writes zero to the nonzero marker at address 64 if it is
not squashed, so memory corruption cannot be hidden by register-only checks.
The two topology entries independently list the stage order, number of
front-end slots to invalidate, fetched wrong-path PCs, redirected fetch cycle,
IF sequence, retirement order/cycles, and aggregate stall/flush/cycle counts.

A fixture consumer must validate both the schema and the documented cross-field
invariants. In particular, it must derive the EX index from the stage list,
verify the instruction words against `program_bytes_hex` and the initial RAM
prefix, and compare all 32 registers and all 256 RAM bytes after native
execution. The expected target path is `[0,16,20]`, with x3=7, all other
registers zero, no store receipt, and RAM unchanged. The IFBUF list is the prior
cycle's IF token except when recovery injects a bubble; the `IF` sequence
records exactly one fetch each cycle.

The default Go implementation observation is deliberately separate from the
canonical expected result. The scratch probe source is
`/workspace/scratch/hos-coordinator/branch-ex-depth-probe/main.go` and uses
Go 1.26.1 against the Go modules in source worktree
`dca604cc241ea9f062b38a8049cc2e46041080e0`. Its SHA-256 is recorded below.
The complete output is in `run.log`, also outside the repository. It observed
that the classic default path matches, while the deep default two-slot flush
leaks the PC-4 store and clears RAM[64]. A scratch-only branch callback with a
three-slot flush restored the expected path and state. That callback replaced
Core's hazard callback and was tested only on this hazard-free control program;
it is evidence for the directed case, not a production fix or an independent
implementation oracle.

A separate branch-free scratch control with the same two topologies retired
four instructions at cycles `[5,6,7,8]` (classic) and `[6,7,8,9]` (six-stage),
with identical registers and RAM and no stalls. This confirms the D07-style
one-slot timing baseline, but it is not a replacement for the unchanged D07
fixture, which remains a prerequisite.

Content identity (SHA-256):

- `input.json`: `906996eeaf16415e924e6cc3c19811f7d53d10c2f0ae33455b4a234e8a58b372`
- `schema.json`: `a0f0305fe7459f71ea62a4bb8f1e09f3fd3b9f8315c01fa6267c2e089491596d`
- scratch `main.go`: `a16c6f778cd09a9c48359a9795c78bbf4acfef6ba7eefdd883f79821dc434dad`
- scratch `run.log`: `43051b6d8d64a1af911236c1b90846a23632071e6801f16094b50f9d4a2f0260`

No native package or build route is included in this data-only milestone.
