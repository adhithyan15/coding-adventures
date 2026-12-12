# Pinned typed definition extractor fixture probe

ver35_definition_probe.py builds one fixed trusted Rust1.100 private-API tool,
then executes those exact native bytes only inside three separate offline
runtime roots, plus a separate invalid-mode refusal root added by VER35ai.
The fixture is analyzed, never executed. This application has
no installed-source entry, arbitrary source path, flags or process arguments.

    python3 -I /trusted/main/code/scripts/ver35_definition_probe.py \
      --toolchain /trusted/rust-1.100.0-x86_64-unknown-linux-gnu \
      --metadata-pins /trusted/policy/compiler-metadata-pins.json \
      --support-pins /trusted/policy/compiler-support-pins.json \
      --source-sha256 EXPECTED_REVIEWED_DEFINITION_SOURCE_SHA256
    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_definition_probe.py

The source pin refers to ver35_definition_driver.rs; build_definition_driver
shares the closed VER35ac/ad builder and immutable metadata/support snapshots.
Its separate build case has the existing384-file/1GiB driver budget, bootstrap
only on the trusted build command and the compiler's unwind ABI. It exports a
passively checked ELF without running it. The original fixed count probe and
build_fixed_driver interface remain available with their original source.

Runtime uses ordinary256-file/768MiB budgets, exact source/native reservations,
full selected tool identity coverage matching the build, no development asset
forwarding, no bootstrap and fixed command-local staged library lookup. The
nonroot containers have no network/host mounts, read-only inputs, bounded noexec
output and independently scoped verified teardown. Caller-trusted immutable
tools and adapters remain premises; snapshots alone do not authenticate them.

The positive tuple-struct fixture has Debug/PartialEq derives, an inherent
method, a constant and a free function. The independent pure VER35ag receiver
checks canonical bounded inventory structure. Separate finite obligations
require the expected non-callable/implicit-import kinds, struct function
constructor, both inherent/trait impls and at least three associated functions.
The real pinned run observed21 definitions, including3 associated functions
and4 impls, in1698 bytes. These counts do not establish arbitrary source or
effect coverage. A static fixture must exit3 with the exact fixed unsupported
message and no inventory. A type-error fixture must exit1/E0308 with no
inventory. Neither arbitrary failures nor crashes can satisfy the controls.
The invalid-mode control must exit4 with the exact producer-refused message
and no artifact. The public fixture entry still supplies no candidate context;
the same binary's one closed installed-codec argument is composed separately
by ver35_installed_definitions.py after source/export admission.
VER35ak also adds the closed mir-fixture native mode, composed only by the
separate ver35_mir_driver_probe.py application. Original inventory modes,
source pins and fixed fixture controls remain unchanged.

The producer exhaustively maps the compiler's DefKind enum without a fallback,
and refuses Static/Macro/TestBinderConstraints rather than omitting rows. It
queries only kinds and basic definition-key parents, avoiding incomplete
anonymous-constant span/body queries. It emits closed ASCII constants and
bounded integer/boolean fields, with4096-node/512KiB ceilings and no pretty
names/paths. The full record is built before any output write.

Detailed output retains exact source/native/fixture/tool/image/invocation/
script/stream context locally. These are unauthenticated diagnostics; compiler
and exporter share an identity. Definition indices are invocation-local only.
The complete source/tool/assembler/evidence/policy/artifact closure remains
open. Eligibility and capability verdict are not-evaluated, semantic
completeness not-established and build receipt not-authenticated. No call
edges, monomorphized instances, dependency/dispatch/implicit effects, generated
interface enforcement or package honesty is established. Installed-source
composition follows separately under #21236. F13 unavailable; no registry,
account/key/enrollment or hardware operation. VER35ah, #21240.
