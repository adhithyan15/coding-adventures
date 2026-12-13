# Closed SourceMap and extern error data

`ver35_fixture_refusal.require_fixture_type_error(payload, case=...)` accepts
only `source-map-json-type-error` and `extern-json-type-error`. Each context
owns its fixed original root bytes, file role and string-literal byte region.
The SourceMap context additionally identifies its fixed UTF-8/CRLF module.
The core receives immutable bounded diagnostic bytes; it has no host backend.

The receiver requires one structured top-level E0308 error and exactly one
direct unexpanded primary span within the selected root literal. Only one
permitted abort summary may accompany it; warnings/secondary spans are data.
Rendered prose, children, source echoes, wrong files/regions, expanded spans,
duplicate roots/primaries, unrelated errors and malformed JSON cannot supply
the witness. Errors contain fixed messages, never raw diagnostic input.

Results retain frozen case/span/source/stderr identities. Descriptions state
that producer origin is unauthenticated, source binding unestablished, and
capability/eligibility unevaluated. Fabricated internally consistent JSON can
pass this predicate. The future application must independently stage these
exact sources and own source/ELF/tool/runtime/exit/stream context and cleanup.

This slice changes no native mode, command, execution or earlier raw-text
profile and does not broaden MIR's separate fixed-v1 receiver. Wider native
coverage, compiled-source/effects closure, mapping reconciliation and release
qualification remain open. F13 remains unavailable.
