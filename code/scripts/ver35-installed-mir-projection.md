# Exact installed typed function MIR capture

ver35_installed_mir_projection.py admits the original installed codec export,
passes all fixed native controls, then analyzes those exact source bytes using
the same native binary. It reuses the existing archive/Git/export admission,
installed-definition staging, trusted builder, ordinary runtime and pure
VER35aj projection receiver. No new backend or general command interface.

    python3 -I /trusted/main/code/scripts/ver35_installed_mir_projection.py \
      --package code/packages/rust/wasm-leb128 --version 0.2.0 \
      --source-revision EXPECTED_SOURCE_COMMIT \
      --artifact /trusted/exports/wasm-leb128-0.2.0.crate \
      --git-dir /trusted/main/.git \
      --toolchain /trusted/rust-1.100.0-x86_64-unknown-linux-gnu \
      --metadata-pins /trusted/policy/compiler-metadata-pins.json \
      --support-pins /trusted/policy/compiler-support-pins.json \
      --source-sha256 EXPECTED_REVIEWED_DEFINITION_SOURCE_SHA256
    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_installed_mir_projection.py

Admission precedes compiler work. Original immutable archive member bytes are
retained after source/export checks, never reread from mutable paths. Then one
trusted build passes four inventory and four MIR fixture roots, including the
distinct actual definition-budget refusal. Recover the exact native bytes from
that report's canonical bounded stream, matching both its MIR and inventory
identities. The installed root reuses those bytes and the admitted members.
Runtime tools match both the build and the passed MIR fixture subset.

Only the new literal mir-installed selects wasm_leb128 at the fixed codec
source path and typed projection output. Existing native modes remain intact;
no source/path/flags/command/limit override is accepted. The installed frame
must exit0 with empty streams and independently decode as installed-codec.
A plausible fixed-fixture record cannot satisfy that expected context.

The complete operation has one build and nine separately owned runtime roots,
ten isolated frames. Preserve nonroot/offline/read-only/no-host-mount inputs,
ordinary budgets, bounded noexec output, command-local staged library lookup,
finite deadlines and verified cleanup. The compiler and builtin derives run
inside the roots while analyzing source. Candidate machine code, Cargo/build
scripts, external procedural macros and dependencies do not execute. This is
compiler structure capture, not observation of runtime package behavior.

Detailed local diagnostics retain original artifact/declaration/member
identities, fixed fixture reports, installed tool/image/invocation/script/
stream context and structural projection counts. No expected function count
or fixture obligation replaces installed record validation. Unavailable and
unprojected owners, unresolved generic/instance/dispatch/callback/dependency
and implicit effects remain data; statement counts do not analyze operations.
Compiler-local IDs/stable crate hashes and internal correspondence claims
cannot authenticate producer/source/compiler semantics.

Eligibility/capability stay not-evaluated, semantic/source binding not-established,
receipt/producer origin not-authenticated. Native producer coverage, full
effects and source/tool/evidence/policy/artifact/owner closure, generated
interfaces, independent runtime checks and Warrant remain open. F13 unavailable;
no registry, hardware/key/account operation. VER35am, #21249/#21244/#21184.
