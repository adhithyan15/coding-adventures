# D005b1: compiled mixed-observer fixtures

Add four isolated compiled Warrant fixture binaries for tuple heap/post rows,
Bytes and List heap/output/post combinations, and mixed-operation source-order
and call-count telemetry. Each source-pinned writer artifact is paired with a
fixture-only package tree for the report loader; these artifacts do not claim
production evidence or compiled-proof verification.

The cross-operation fixture checks positive manifest rows directly and tests
exact native call counts in a filtered binary. Generated internal negative
controls execute real calls but intentionally have no accepted-row telemetry,
so comparing whole-run subject atomics with the telemetry sum would count
control executions as missing production observations.
