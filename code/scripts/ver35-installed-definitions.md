# Exact installed codec typed definition capture

ver35_installed_definitions.py composes the existing source/export admission,
fixed extractor fixtures and independent VER35ag data receiver. It accepts
only rust/wasm-leb128's existing pinned package context and explicit trusted
tool/pin inputs. This is an application boundary, not an effect analyzer.

    python3 -I /trusted/main/code/scripts/ver35_installed_definitions.py \
      --package code/packages/rust/wasm-leb128 --version 0.2.0 \
      --source-revision EXPECTED_SOURCE_COMMIT \
      --artifact /trusted/exports/wasm-leb128-0.2.0.crate \
      --git-dir /trusted/main/.git \
      --toolchain /trusted/rust-1.100.0-x86_64-unknown-linux-gnu \
      --metadata-pins /trusted/policy/compiler-metadata-pins.json \
      --support-pins /trusted/policy/compiler-support-pins.json \
      --source-sha256 EXPECTED_REVIEWED_DEFINITION_SOURCE_SHA256
    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_installed_definitions.py

Source/export correspondence is checked before compiler work. Git objects are
read from the explicit trusted object database directory, not mutable checkout
files; original admitted archive member bytes stay in memory. The fixed probe
must pass its positive/unsupported/type-error/invalid-mode controls, including
verified cleanup, before installed analysis. Retain its exact native bytes;
do not rebuild, reopen or substitute another driver between these steps.

The same native binary accepts either no mode argument (fixed fixture) or
exactly installed-codec (fixed /input/codec/src/lib.rs and wasm_leb128 context).
No arbitrary flags, source path, command or environment selector is accepted.
Invalid mode returns a distinct exact refusal before compiler work. Installed
output must pass the receiver's externally selected installed-codec profile,
not a context copied from the record. Source is analyzed, never executed;
there is no Cargo/build-script/external-procedural-macro/dependency execution.
The trusted compiler and builtin derives execute only in the isolated roots.

All admitted members and driver bytes are reserved/staged with ordinary runtime
limits, canonical image paths and collision/count/byte checks. Development
inputs stay in the build root. Runtime tools must both match build identities
and exactly equal the successful fixed-fixture runtime subset. The installed
root preserves the offline/nonroot/read-only/no-host-mount/noexec-output policy,
finite deadlines, bounded canonical framing and verified scoped teardown.

The diagnostic retains original artifact/declaration/member identities, fixed
fixture report and installed tool/image/invocation/script/stream/inventory
context locally. Source/export correspondence is not source-to-binary proof or
an authenticated receipt. Compiler IDs are invocation-local; pretty names and
source-controlled claims grant no authority. Eligibility/capability remain
not-evaluated, semantic completeness not-established, receipt not-authenticated.
Full calls/instances/dispatch/callback/dependency/native/implicit effects,
generated interfaces, independent runtime observation, complete evidence/policy
binding, Warrant and owner approval remain open. F13 unavailable. VER35ai,
#21242/#21236; no registry/key/account operation.
