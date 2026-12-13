# Opaque coverage capture for bundled statement fixtures

`ver35_statement_coverage.probe_statement_coverage` owns the fixed source
snapshot, production statement suite and separate source-identical instrumented
build. Its only inputs are trusted compiler/metadata/support pins, the external
source-set digest and optional Docker. Earlier owners and source bytes stay
unchanged. It accepts no native, source, report, fixture or command override.

Eleven production frames, one instrumented build and ten instrumented roots
produce22frames. Each root stages the same original fixture and the verified
instrumented native, retains its actual tool catalog and independently checks
that its ordinary case data, argv and tools equal that production peer. A new
closed statement-coverage selector permits only those ten existing fixture
cases. It excludes installed and every compiler/other case. The fixed direct-
intrinsic fixture alone retains its original command-local bootstrap flag;
normal and installed consumers receive no such authority.

The original bounded coverage-frame transport preserves a nonempty opaque
profile separately from ordinary outputs. The owner reconstructs its diagnostic
from actual decoded status/streams/profile bytes, rechecks every byte identity
and ordinary case classification, and refuses unexpected fields or unconfirmed
resource teardown. Nothing parses native profiles on the host.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_statement_coverage.py

Profile format remains **not-validated** and native coverage **not-measured**.
The earlier single-file measurements do not cover this source layout. Finite
output agreement and source-identical builds neither authenticate origin nor
transfer instrumented coverage to the production artifact. Multi-source LLVM
measurement, independent mapping reconciliation, SDK/source/effect closure and
release eligibility remain separate work. No package code executes and no
publishing or signing operation is available. See
[VER35cz](../specs/VER35cz-instrumented-bundled-statements.md) and #21355.
