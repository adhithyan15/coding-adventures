# Finite LLVM segment-to-line data reconstruction

`ver35_llvm_segment_lines.decode_segment_lines(payload)` accepts original
immutable bytes for a **segment-array data profile**. It does not admit a full
LLVM JSON document/version/header, filename/source role, native tool execution,
coverage-mapping universe or authenticated origin.

Each array member has exactly six fields:
`[line,column,count,hasCount,isRegionEntry,isGapRegion]`. Coordinates are true
integers in1..1000000 and strictly increase as `(line,column)`. Counts are true
integers in0..2**63-2. The next value, INT64_MAX, is ambiguous because LLVM JSON
clamps larger uint64 values there; this profile refuses it. Existing LCOV data
and its full uint64 range remain unchanged. The last three fields are true bools;
integral Decimal, string and bool substitutes for numeric fields refuse.

Fixed bounds are512KiB original bytes,8192 segments and an inclusive4096-line
scan span. The unchanged numeric JSON adapter enforces original grammar,
duplicates and its structural/numeric bounds. Every segment and the complete
span are checked before reconstruction. No caller limit, parser, service or
backend override exists. Errors hide report text, numbers and paths.

The pinned public LLVM iterator carries the last segment across absent lines.
Non-gap counted region starts contribute their maximum with the wrapped count.
A skipped first region can suppress carried mapping; any counted region entry,
including a gap, can map a line. A counted gap entry alone does not contribute
its count. Wrapped initialization retains its count even if hasCount is false.
These rules mirror the finite reference semantics; admitted flag combinations
are not evidence that a native producer emitted them. Scanning stops at the
last segment line rather than inventing a trailing interval.

The frozen result retains raw bytes, immutable segment tuples and ordered
unique mapped `(line,count)` rows. Empty and wholly unmapped arrays remain
distinct. Its description reports raw-byte identity and finite data counts,
with mapping/source/producer/effect/origin/capability/eligibility unresolved.
There is no threshold, coverage percentage or release verdict.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_llvm_segment_lines.py

Controls use manually derived gap/skipped/wrapped/max/terminal cases and a
small exhaustive flag comparison with a literal pinned-source reference model.
Real byte/segment/span boundaries and +1, complete late-tuple admission before
reconstruction, type/order/saturation/grammar/API refusals and immutable data
identity are exercised. No existing strict JSON, LCOV, compiler or native source
changes. See [VER35du](../specs/VER35du-llvm-segment-line-data.md) and #21398.

The standalone main delivery aligns older controls with CI-S16/#21985: direct
independent byte fixtures and exact refusals replace imported-function changes.
The production reader and its JSON dependencies retain their reviewed bytes.
Validation-before-reconstruction ordering is also reviewed directly, without
introducing a parser/backend hook. These unit controls do not establish runtime
denial of ambient host services.

A later isolated exporter and two-source document receiver must independently
bind original source/ELF/profile/tool bytes and compare admitted rows. Both LLVM
formats share CoverageMapping; agreement would check common-producer consistency,
not independently establish raw mapping-universe completeness. Keep #21303 open.
No host/native parser, executor/store/provider adoption, candidate execution,
registry/key/account/enrollment/F13 or package qualification operation follows.
