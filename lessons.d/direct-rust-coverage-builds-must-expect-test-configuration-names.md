---
category: Testing & coverage
---

# Direct Rust coverage builds must expect test configuration names

The first standalone R0d unit coverage build declared expected feature names but
omitted `test` from `--check-cfg`. The 31 native tests passed and reports were
produced, but rustc emitted 107 unexpected-cfg warnings. The collector correctly
rejected its diagnostics-empty guard. Ordinary Cargo BUILD and Clippy were
clean; their configuration must not be confused with this direct invocation.

Declare the actual expected `test`/`docsrs` names explicitly alongside the
crate's feature names, without suppressing unknown-cfg diagnostics. Retain the
first collector, binary, profiles, exports and warning bytes with their hashes;
run the corrected collector in a fresh directory. Label both attempts truthfully
and keep source/runtime unchanged. A successful test count does not turn a
warning-bearing coverage attempt into a clean qualification record.
