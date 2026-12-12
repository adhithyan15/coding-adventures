# Structured Rust refusal data

`ver35_rust_diagnostics` is a pure bounded receiver for pinned Rust1.100 JSON
diagnostics. `decode_diagnostics(bytes)` validates NDJSON, exact known shapes,
UTF-8, integer types and shared record/span/depth budgets. Frozen output retains
codes, levels and relevant span metadata; prose, snippets and children cannot
supply refusal evidence.

`check_refusal_codes(payload, case=...)` uses four closed construction cases:
ambient-std/missing-module require E0433, unsafe requires unsafe_code, and
allow-override requires E0453 (also permitting unsafe_code). Unexpected primary
errors refuse. Only a pinned spanless abort summary may be an uncoded error.

`require_probe_refusal(payload, case=..., source=..., regions=...)` additionally
requires a direct primary span for the required error in the exact library
filename and wholly within a trusted injected byte range. It checks original
UTF-8 byte boundaries, including BOM/CRLF source, without normalization.
Source bytes and disjoint ranges must come from the closed caller's actual
probe assembly. Diagnostic-supplied ranges are not trusted inputs.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_rust_diagnostics.py

This data predicate does not authenticate compiler origin or establish correct
status, empty stdout/artifacts, source/tool/image context, coverage, effects or
owner approval. Descriptions contain identities and fixed metadata only. The
separate coordinator integration must request JSON, supply retained source and
fixed injected regions, preserve frame/cleanup rules and version strengthened
evidence. Historical no_std v1 text-marker records remain insufficient. This
slice alone does not change that coordinator. No capability/eligibility verdict
or publication authority is produced; F13 remains unavailable. See
[VER35aw](../specs/VER35aw-structured-probe-diagnostics.md) and #21267.
