# Compiler-produced core import policy controls

`ver35_import_policy_probe.py` admits the exact original core/alloc source and
archive once, then reuses all seventeen native premises and both original
installed v2 source/import views. A shared private assembler receives retained
admitted bytes; the ordinary installed-view public API keeps its own admission.
The passed native is re-admitted against four identities and its ELF projection
before assigning it to the control role.

    python3 -I /trusted/main/code/scripts/ver35_import_policy_probe.py \
      --package code/packages/rust/wasm-leb128 --version 0.2.0 \
      --source-revision EXPECTED_COMMITTED_SOURCE \
      --artifact /trusted/exports/wasm-leb128-0.2.0.crate \
      --git-dir /trusted/main/.git \
      --toolchain /trusted/rust-1.100.0-x86_64-unknown-linux-gnu \
      --metadata-pins /trusted/policy/compiler-metadata-pins.json \
      --support-pins /trusted/policy/compiler-support-pins.json \
      --source-sha256 EXPECTED_REVIEWED_DRIVER_SOURCE_SHA256
    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_import_policy_probe.py

Three new fixed source copies append one declaration each: std aliased
ver35_policy_std must be refused by the policy; core and self aliased std must
remain distinct and satisfy the finite baseline. Every other archive member is
unchanged. Each copy and the exact passed driver run in a new immutable image
through existing extern-installed, with unchanged flags/budgets/offline/nonroot/
read-only/no-host-mount/noexec-output and scoped cleanup. Package source never
executes; full tools must agree with the original installed capture.

Each artifact's retained bytes are re-admitted and decoded in the fixed core
context. Require exactly one extra declaration and the unique intended binding
resolved to actual std/core or local-self0. An unrelated compiler failure,
malformed packet, unresolved/missing/wrong alias, lost identity, policy accident
or uncertain cleanup refuses the whole probe. Known std must actually appear
as the intended resolved identity before its expected policy refusal counts.

Detailed local output keeps the complete original installed capture and every
modified source/suffix identity, runtime/script, projection and policy outcome.
Compiler-local IDs are not joined across invocations. Expected policy denial
is a finite control observation, not an authenticated receipt or universal
honesty claim. Capability/eligibility are not evaluated; semantic/dependency
completeness and native coverage remain unestablished. Implicit/loader/use/cfg/
body/allocator/effect/evidence/owner closure stays open. F13 remains unavailable;
no qualified package or registry/key action. See
[VER35bb](../specs/VER35bb-core-import-producer-controls.md) and #21273.
