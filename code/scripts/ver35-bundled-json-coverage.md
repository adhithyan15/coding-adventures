# Own a bounded JSON export beside the original statement measurement

`ver35_bundled_json_coverage.probe_bundled_json_coverage` accepts the existing
toolchain, metadata/support/source/LLVM pins and optional Docker adapter path.
There is no report, source path, profile, native, command or capture override.
It directly owns fresh roots through the existing isolated compiler/LLVM and
statement-capture helpers; no new executor, store or host native parser.

One added standard-only role, `llvm-bundled-coverage-json`, executes fixed
`llvm-cov export --format=text --skip-functions` against the same original
instrumented driver, merged profile and two source roles as its own original
summary and LCOV exports. It does not suppress expansions/branches/MCDC to
manufacture a data pass. Ordinary transport requires integer status0, nonempty
stdout at most512KiB and empty stderr/artifact. All older argv/scripts/Docker
arguments/frame limits and instrumented capture rosters remain unchanged.

The controller admits retained source and LLVM snapshots before tools, reuses
complete original production/instrumented build/fixture/profile/peer admission,
and requires the compiler's own LLVM-library bytes. It owns version, merge and
three export roots, keeping one retained input map across every export. It does
not infer earlier inputs from an opaque returned profile. Selected catalogs,
exact invocations, integer statuses and stream bytes/lengths/hashes are checked
through existing helpers. Original ten ordered positive profile paths and old
malformed/missing/mixed controls retain their exact roles and budgets.

Original summary/LCOV normalization stays byte-exact. The original JSON and
LCOV reports pass the separate closed two-source data receiver; reconstructed
complete ordered rows must agree. Raw versus derived identities stay separate.
Unsupported records, saturation, schema/type/metric/row mismatch and overflow
are refusals, never permission to discard data or raise a limit.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_bundled_json_coverage.py

Controls inspect every staged input across all three exports, independent valid
changed ordinary peers, original source/native/profile/tool context, selected
catalog drift at each processing stage, normalized summary and JSON drift,
transport bounds/closure and lifecycle failures. A retained-source replacement
control occurs after completed capture; a replacement before fresh capture
would refuse. The explicit compiler-library guard is also defended by the
earlier selected-library/profile admission; tests need not bypass that stronger
guard just to hit a redundant defensive refusal.

See [VER35dw](../specs/VER35dw-owned-bundled-json-export.md) and #21400. After
local checks and independent exact-head review, the actual-run hold requires a
fresh31-frame composition with10 instrumented peers, original-result comparisons,
unchanged controller/native sources and independently absent27 owned images.
Keep detailed runtime/tool/profile evidence private. Expected counts are design
obligations, not claims that an actual run passed.

Historical comparisons must distinguish structured metadata's JSON wire shape
from evidence bytes: a native projection's in-memory tuple becomes a JSON list.
Re-admit saved frames and compare typed wire metadata while keeping every raw
stream, status, length, hash and artifact byte exact. Preserve a failed observer
and its unvalidated result; a separate read-only validator needs mutation
controls and complete source/data/cleanup checks before the hold can clear.
That representation correction never permits normalizing native/report bytes.

Scope is the original ten statement fixtures only. Other scopes stay separate.
JSON and LCOV share CoverageMapping: agreement is common-producer data consistency,
not independent mapping-universe completeness #21303 or authenticated origin.
Source/effect/capability honesty, physical reads, SDK/compiler/production/branch/
region coverage, hardware approval and eligibility remain unresolved. No provider
adoption, candidate execution, registry/key/account/enrollment/F13 or package
qualification operation follows.
