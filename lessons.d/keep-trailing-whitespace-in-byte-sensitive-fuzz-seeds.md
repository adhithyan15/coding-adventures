---
category: Testing & coverage
---

# Keep trailing whitespace in byte-sensitive fuzz seeds

A full staged whitespace check on the standalone safex-std extraction rejected
`tests/fuzz_seeds/mime_type/01` and `02`. Their trailing spaces are intentional
invalid inputs, including `text/html` followed by a space. Stripping those
bytes would change the corpus rather than fix source formatting.

Check source, documentation and BUILD whitespace while excluding the explicit
seed-data directory. Verify every preserved seed against its source Git blob;
keep the exception narrow and run Rust formatting separately. Await each
scan/push command before another commit can move its HEAD, or pin the exact
scanned commit in the push, so asynchronous work cannot publish an unscanned
successor.
