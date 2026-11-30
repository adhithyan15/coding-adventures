# Admit selected Cargo manifests once

The resolver now admits selected Cargo manifests through the guarded reader
before building language-name tables or the normal dependency graph. It reuses
that per-resolution snapshot for Cargo package names, graph links, test-trigger
tables, and deferred dependency-closure checks, retaining only cloned compact
facts rather than source-backed strings. Separate selected language roles over
the same file keep their own projections and refusal order while sharing one
capture. Captured facts stay bound to the physical directory resolved before
the read; observed alias retargeting before later use is refused, and closure
snapshots cannot overwrite selected role facts. Deferred diagnostics are
bounded. Strict and lenient Cargo
scanners use lazy line iteration while preserving the existing size, line,
byte, and one-second refusal limits.

Regression coverage checks caller-order refusals, Mosaic collision precedence,
single-read snapshot consistency, filtered known-only behavior, same-file
multi-role projections, interleaved caller-order refusals, alias retargeting,
strict-before-projection ordering, bounded deferred errors, and the different
root and transitive-closure roles.
Local Linux checks pass; the native Windows timing gate remains required, and
the exact failing Windows phase is still unmeasured.
