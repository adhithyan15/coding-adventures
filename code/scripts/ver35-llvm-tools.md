# Explicit pinned LLVM tool resources

`ver35_llvm_tools.admit_llvm_tools(pins, read_asset=...)` is a host-free byte
consumer. Its policy describes exactly three opaque resource IDs: `cov`,
`profdata`, `llvm-library`. The caller must supply a reader accepting that ID
and the declared length limit. There is no default reader or host backend.
All policy fields, complete role sets and per-role/aggregate budgets are
validated before any resource is read. Each role is read once and must match
its exact immutable byte length and SHA256. Provider errors refuse with fixed
text; opaque binary bytes never enter error messages or invoke a native loader.

The result freezes retained bytes and a deterministic catalog. Descriptions
contain the closed expected Rust/LLVM context and identities, with explicit
unvalidated binary version/format, unauthenticated origin, unestablished
compiler-library binding, unperformed processing and unmeasured coverage.
Pinning a fabricated/inert resource can succeed as data admission; it cannot
authorize execution or claim that version text actually describes the binary.

`ver35_llvm_tools_snapshot.snapshot_llvm_tools(pins, artifact_root=...)` is the
separate explicit host application adapter. It reads one bounded pin file and
only the three fixed relative tool paths under a canonical absolute root,
using the existing descriptor-safe reader. The injected reader rejects extra
IDs and widened limits even if called directly. Symlinks, hardlinks, special
files and changed-path aliases refuse. The catalog does not retain host roots
and remains stable when identical resources move. The core imports no adapter.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_llvm_tools.py

Keep the auxiliary tool root separate from the admitted compiler SDK. Later
isolated processing must own these bytes, compare the LLVM library with the
compiler context and observe actual tool versions before interpreting profiles.
No native tool or profile is executed/parsed here; no package qualification,
hardware approval or registry operation is performed. F13 remains unavailable.

See [VER35bp](../specs/VER35bp-pinned-llvm-tool-inputs.md) and #21292.
