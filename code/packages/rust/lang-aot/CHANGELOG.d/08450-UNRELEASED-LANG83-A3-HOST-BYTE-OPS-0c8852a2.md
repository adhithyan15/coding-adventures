## Unreleased — LANG83 A3 — host byte ops: every column

Every code-generation entry point validates the host ops and rewrites statically non-integer writes (`LangAotError::InvalidHostOps`). Conformance cases run them on every executable column, including real `dotnet` and `erl`.

