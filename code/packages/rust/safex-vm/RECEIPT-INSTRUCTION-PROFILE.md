# Fixed-work receipt profile — held evidence

The separate [instruction profile](evidence/receipt-instructions-20261228/REPORT.md)
binds frozen `bdf6f657dd3f8be9e4e6f21702edc8ede6525269` and baseline `40bd392…`
rlibs to fresh clock-free host executables. Runtime source, checks, defaults and
the timed benchmark artifacts remain unchanged. The source stays **HELD**.

All 16 owned driver cases validate identical results, Usage and receipts. The
68 Callgrind jobs cover both variants at 100/200 calls plus four exact repeats.
Independent audit reconstructs every summary/total, exclusive function Ir sum,
grid member, stdout identity, slope and repeat. The full raw profiles, host
harness/producer source as historical text, audits and command identities are
retained with a manifest. No native binaries, rlibs or tool binaries are added.

Guest instruction slopes show a specific prefix cost: early reported query
257→262 Ir, with scan self-cost 44→47 and literal self-cost 73→75. Disassembly
confirms the sixth literal argument's load/push/cleanup and helper test/branch.
Long-hit usage drops 36230→30095 Ir, but required reported code also changes,
so not all savings can be assigned to omitted counters. Reference Ir is unchanged
in every selected case. Workspace calculation remains 56 Ir per selected call;
its dynamic comparison is retained.

Four-byte long find and early usage use fewer instructions despite their native
regressions. Guest counts therefore do not explain all latency. Cache/branch
events use explicitly fixed simulated models, not hardware counters; different
profiling caller/layout addresses further limit attribution. The tool engine
and preload inventory was captured after execution, not preflight-attested.
Loader/kernel/glibc trust remains. Batch resource time and RSS describe the
profiler, not the VM's native API latency or memory model.

The next isolated main-based hypothesis moves typed reporting dispatch to the
bulk call site and restores five-argument literal entries while retaining one
scanner. This requires its own spec, tests, emitted-code inspection and measured
qualification. No cache, decoder/length shortcut, budget weakening, default
change or speed acceptance follows from this record.
