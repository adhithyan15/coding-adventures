# Deterministic accounting/receipt evidence bundle

This bundle preserves the finite local main-M2 control/cache/receipt experiment.
REPORT.md contains exact selected medians/ranges, reference/regex controls,
same-control cross-pair drift, safety checks and the non-release recommendation.
Each pair's complete raw rows, summary and per-run medians/ranges remain here.

No native executable, rlib/rmeta, compiler, registry archive, source tar/archive,
raw source checkout or profiling executable is included. Manifests intentionally
retain their hashes and original local paths as provenance. Those paths are not
promises that excluded files are present in this bundle. Full source is identified
by immutable repository commit/tree/blob values and candidate patches; no claim
of a standalone reproducible native build is made.

Contents include:

- REPORT.md, source/equivalence constraints and build/assembly observations;
- source-identities.json, preparation/build manifests and quiet-window context;
- isolated patches, source preparation/build/timing scripts and both Rust harnesses;
- both B-A-A-B pairs' full JSONL rows, status logs, process context, summaries,
  CSV cell/run medians/ranges and run manifests;
- exact selected symbols/disassembly and focused public/unit check logs;
- one gzip-compressed full functional snapshot, identical in all three variants,
  with its original SHA256 and each variant's check logs.

MANIFEST.json enumerates the included files with byte lengths/SHA256, excluding
itself. The outer bundle checksum binds the whole manifest as well. Archive
ordering, UID/GID/names, modes and mtimes are normalized; gzip has an empty filename
and mtime0. assemble-bundle.py reproduces its byte layout from these retained
local inputs. No build, test or timing operation is performed by that assembler.

The scripts are external research application code with explicit filesystem,
process and clock operations; they are not linked into the reusable VM. Timing
requires a separately coordinated quiet interval. Running a script is not a
capability certificate, safety proof, engine ranking, fixed speed target or
permission to change runtime defaults. Both candidates remain experimental.
