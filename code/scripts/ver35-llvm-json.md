# Bounded foreign numeric JSON data keeps the strict profile intact

`ver35_llvm_json.decode_llvm_json(payload)` accepts immutable bytes only and
returns parsed data. It admits no coverage schema, source/native mapping,
authenticated receipt, capability grant or release qualification. Its fixed
profile has no parser hook, backend, path, command or caller limit override.

Raw input is at most512KiB; the existing strict policy enforces depth18 and
100000 structural nodes/separators. Every numeric token is at most64ASCII
characters and an explicit exponent has magnitude at most512. Token precision
and exponent limits together bound the resulting exact decimal scale.

A quote/backslash-aware pass preserves strings, structural punctuation and
integer tokens, replacing only grammatically admitted fractional/exponent
tokens with0 in a temporary structural view. It compares exponent magnitudes
lexically before conversions. The unchanged strict decoder validates that view
and its allocation budgets. The view is discarded; it never supplies original
identity or suffices to admit original grammar.

The original UTF8 bytes are then parsed by standard JSON with fixed duplicate,
integer and nonfinite handlers and exact bounded Decimal conversion. Decimal
construction performs no context-dependent arithmetic. Strings/bools/null keep
their types; integer literals are true ints and fractional/exponent literals
are Decimal values. Numeric-looking strings cannot become numbers. Errors hide
input/key/path/number details. No file/process/network/environment service is
acquired and the old strict decoder still refuses every float unchanged.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_llvm_json.py

Controls exercise original grammar and exact numeric types/precision/negative
zero, hostile arithmetic contexts, escapes/Unicode lookalikes, duplicate and
nonfinite data, closed API and real byte/depth/node/token/exponent boundaries.
Structure overflow must refuse before number conversion/tree allocation.
The conversion helper repeats token admission defensively even though the
structural pass has already enforced it; coverage need not invent a path past
that earlier guard merely to hit the redundant refusal.

[VER35ej](../specs/VER35ej-direct-typed-reader-controls.md) keeps these original
real-cap vectors and asserts fixed over-limit refusal categories directly,
without replacing imported Decimal/integer helpers or structural-view functions.
Direct input outcomes do not instrument conversion order or prove ambient-host
isolation; the unchanged algorithm's admission order remains a separate source
property. Existing precision, original grammar and strict-profile controls stay.

Pinned LLVM JSON3.1.0 uses decimal summary percentages and caps uint64 execution
counts at INT64_MAX. This helper is only numeric data parsing. A later closed
coverage receiver must validate schema, source roles, true counter types/ranges,
ambiguous saturation and segment/line relations against original raw identities.
Mapping/source/effect/origin/capability/eligibility remain unresolved; existing
LCOV profiles and their full uint64 bounds remain unchanged.

See [VER35dt](../specs/VER35dt-bounded-llvm-numeric-json-data.md), #21390 and
the separate mapping obligation #21303. No exporter/backend/provider adoption,
candidate execution, registry/key/account/enrollment or F13 operation follows.
