# Admit selected Cargo manifests once

The resolver now admits selected Cargo manifests through the guarded reader
before building language-name tables or the normal dependency graph. It reuses
that per-resolution snapshot for Cargo package names, graph links, test-trigger
tables, and deferred dependency-closure checks, retaining only cloned compact
facts rather than source-backed strings. Strict and lenient Cargo scanners use
lazy line iteration while preserving the existing size, line, byte, and
one-second refusal limits.

Regression coverage checks caller-order refusals, Mosaic collision precedence,
single-read snapshot consistency, filtered known-only behavior, and the
different root and transitive-closure parsing roles. Local Linux checks pass;
the native Windows timing gate remains required, and the exact failing Windows
phase is still unmeasured.
