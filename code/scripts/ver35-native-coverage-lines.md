# Reported native mapped lines

`ver35_native_coverage_lines.decode_native_lines(payload, source=...)` is a
host-free byte receiver for the pinned line-only LCOV shape emitted with
`--skip-functions`. It accepts one fixed producer source record, function
summary, a bounded ordered DA block, zero-branch/line summaries and final
record marker/LF. It removes only DA rows to normalize the summary and checks
that independently through the existing source/summary receiver.

Mapped line IDs must be canonical, unique, strictly increasing and within the
exact source's physical line count. Execution counts are canonical uint64
values, including zero. The mapped row count and positive-count total must
equal LF/LH. Input bytes, rows and numeric token lengths have separate bounds;
function names, checksums, branch details, extra sources and unknown records
are refused. Nothing infers meaning for unmapped source lines.

The result freezes original report bytes, typed normalized summary and ordered
line/count tuples. Descriptions report identities, admitted summary counts and
bounded uncovered **mapped** line IDs. They preserve reported-data-only,
unauthenticated/unbound and unevaluated states. An internally consistent
fabricated100%report can decode without executing native code.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_native_coverage_lines.py

The receiver acquires no host backend, parses no native profiles/ELF and chooses
no command or gate. A later application must own isolated detailed export and
source/ELF/profile/tool context, and compare normalized summary bytes with the
measured summary. Native branch/region/compiler-library coverage, production
artifact coverage, semantic/capability honesty and eligibility remain separate.
No actual detailed export or package/registry/key operation occurs here;
F13 remains unavailable.

See [VER35bs](../specs/VER35bs-reported-native-line-data.md),
[summary receiver](ver35-native-coverage-summary.md) and #21300.
