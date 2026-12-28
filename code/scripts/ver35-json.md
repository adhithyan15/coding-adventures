# Bounded JSON data receiver

`ver35_json.decode_json(payload, max_bytes=..., max_depth=..., max_nodes=...)`
is a reusable pure computation boundary. It accepts exact immutable bytes and
explicit positive integer limits, capped at16MiB,32 container levels and100000
structural punctuation units. A string-aware preflight scanner bounds depth
and containers/separators before the standard parser allocates a JSON tree.
The scanner counts punctuation, not semantic nodes, and does not replace JSON
grammar validation.

Duplicate object keys, floats/exponents/nonfinite numbers, malformed JSON,
invalid input UTF-8, oversized integer tokens and exceeded limits raise fixed
`JSONError` without echoing input values or keys. Integer conversion has an
explicit4300-character token ceiling. No process-global setting is changed.
The function acquires no host services, provider or default backend.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_json.py

Consumers must separately validate exact schemas, integer ranges, decoded
strings (including escaped surrogates), context and canonical encodings when
required. Negative zero and arbitrary in-budget integers remain data. This
parser does not authenticate input or grant capability/release authority.
No evidence store or compiler consumer is migrated in this extraction.
F13 remains unavailable; no package is qualified or published. See
[VER35ay](../specs/VER35ay-bounded-json-infrastructure.md) and #21269.

[VER35el](../specs/VER35el-direct-json-use-module-controls.md): Direct controls preserve the generic receiver's legitimate explicit bounded
max_bytes/max_depth/max_nodes API and all old grammar/type/cap assertions.
They reject non-byte callback objects and unsupported provider/parser/host
hooks without imported host replacement. These input outcomes do not prove
cold-import, ambient-host or kernel isolation. Production behavior is unchanged.
