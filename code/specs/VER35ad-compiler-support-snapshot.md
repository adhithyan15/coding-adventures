# VER35ad — Explicit trusted compiler-support snapshot

Work item #21234 discovered during VER35ac. The real isolated fixed driver
build refused the dylib metadata stub and missing derive_where/internal
dependencies. A complete metadata-only distribution set is not a complete
driver-build dependency closure. No unavailable build is promoted to success.

Add a separate closed profile to the VER35ab snapshot adapter using the same
descriptor-safe bounded read and strict pin/catalog machinery. Preserve its
original metadata profile, filenames, byte/count limits, schemas and output
meaning. The support entry is explicit, not a fallback after metadata refusal.

The conservative support set contains exactly20 non-rmeta target-library files
from the matching official Rust1.100/x86_64 development component: its shared
proc-macro dependency libraries and three rlibs, excluding the driver dylib
already in the compiler snapshot. Freeze full basenames from the inspected
component; no runtime glob or arbitrary extra assets. This is not a proof of
minimal or complete source/semantic closure. Metadata resolution can require
these assets even when the fixed source invokes no external procedural macro.
Treat every byte as part of the trusted driver-build input/TCB; do not assume
it cannot run. No asset is loaded/executed by this snapshot adapter on the host.

External support pins have exactly the existing context/root/map field shape,
with schema ver35-compiler-support-pins-v1 and metadata mapping the exact20
support basenames to sha256/length. Require the same Rust release/full commit/
target context. Bound pins32KiB, asset32MiB and total192MiB, checking declared
and actual limits before returning frozen bytes. Links/hardlinks/special/changed
reads, unknown fields/sets, floats/nonfinite values and context/identity drift
refuse. Return canonical path-free ver35-compiler-support-v1 catalog and fixed
unqualified states with caller-pinned-prebuilt-compiler-support trust. The
original234-file metadata API/CLI remains unchanged; an explicit support-only
CLI mode may choose this separate profile and must report its own schema.

VER35ac admission requires both independently pinned snapshots before tools.
Reserve all actual support/metadata/source bytes/counts before selecting
compiler/linker resources; reject staging collisions, count/byte overflow and
unknown profile. Fit the existing proposed driver-only384file/1GiB bound or
refuse; no global limit increase. Pair the exact full driver rmeta with the
already snapshotted driver dylib under fixed /opt/rust/lib paths. Explicit
extern/search policy explicitly selects both paths through repeated exact-path
extern options (an rmeta-only binding excludes dynamic linkage); it must not duplicate the dylib or use
host paths. Stage other selected metadata/support under the fixed input root.

Only trusted driver build receives these support assets and command-local
unstable feature access. Future candidate analysis needs a distinct explicitly
reviewed runtime closure and no candidate proc-macro/plugin loading; it must
not inherit this build root. Source/compiler authenticity, source-to-binary
correspondence and semantic completeness remain not-established; eligibility/
capability verdict not-evaluated, F13 unavailable. Stored IDs are not approvals.

Controls: independently verify closed official filename set, preserve metadata
regressions, strict alternate schema/context/set/identity/budgets, safe opaque
immutable reads and relocation-stable catalog, support CLI schema/refusal;
driver cross-profile pairing/reservations/collisions/drift and actual isolated
build without produced-code execution. Lint/docs/lessons/coverage and mandatory
independent security review before push. No registry/account/key operation.
