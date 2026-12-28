# Corrected singleton-view native diagnostic: prepared, not executed

This follows SAFEX33 and preserves the original 17334 preparation separately.
The corrected pair binds control d68851d1bb74c9f9f7caa51a53f5d623c2ee5bf3
and candidate 613d82c02f833e6e75121d775e9d24a70f80cc81. Sources were extracted
from exact Git snapshots and the existing frozen harness copied unchanged.
Preparation ran only Git reads, file operations and rustc -Vv. No native library
compile, benchmark executable, preflight or timing has run for this pair.

The missing qualification-build-gate-v3.json intentionally prevents compilation.
Only actual affected qualification receipts can populate it. Historical 17334
source preparation remains unbuilt and superseded; no measurement is transferred.

The runner separates preflight from explicitly requested timed execution. Its
B=control, A=candidate order is control/candidate/candidate/control. Timing needs
both successful preflights and a fresh coordinated quiet-window receipt; process
snapshots and lease checks are diagnostics, not proof of shared-host isolation.
Every attempt uses a fresh output directory. Failed/partial attempts remain.
Raw batches, commands, stdout/stderr and wall/child CPU counters are retained.
The runner links no new dependency and never restores or reads credentials.

Pure model/encoding/audit/summary and child-process tests: 24 passed. The initial audit test import failed
before implementation (red log retained). Mutation controls reject truncation,
duplication, wrong fixtures, invalid iterations/durations/APIs/backends and wrong
UTF-8 byte spans. Those synthetic protocol rows are not native observations.
Ruff check passed on all seven new Python sources. The formatted audit and summary tests have
an identical Python AST to the tests-first snapshot.

Instruction listings include only public PC/opcode/logical charges. They do not
contain complete program operands, targets, tables or machine instructions.
Different compiled programs may have different Usage. Rust regex is compared
only on ordinary Boolean/span operations, with no claimed receipt semantics.
These finite diagnostic cases establish no corpus coverage or universal speed.

Initial independent review exposed numeric, child-process and provenance gaps before native execution. Failing controls and repaired sources are retained. Child-process tests run small Python helpers; no benchmark executable ran. Final re-review is pending. These scripts are inert .txt evidence;
this directory is not a package or an automatically executed benchmark suite.
