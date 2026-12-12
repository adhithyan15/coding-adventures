# Pinned native typed MIR fixture probe

ver35_mir_driver_probe.py extends the same fixed native extractor with one
closed mir-fixture mode, then exercises only fixed source fixtures. No installed
MIR entry or caller-selected source/path/flags/command is accepted. Source is
analyzed, never executed. The native program runs only in isolated offline
roots; no native extractor executes on the host. VER35ak, #21247/#21244.
VER35am composes the same binary's additional closed mir-installed context in
ver35_installed_mir_projection.py; this fixture entry still accepts no installed
or caller-selected source context.

    python3 -I /trusted/main/code/scripts/ver35_mir_driver_probe.py \
      --toolchain /trusted/rust-1.100.0-x86_64-unknown-linux-gnu \
      --metadata-pins /trusted/policy/compiler-metadata-pins.json \
      --support-pins /trusted/policy/compiler-support-pins.json \
      --source-sha256 EXPECTED_REVIEWED_DEFINITION_SOURCE_SHA256
    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_mir_driver_probe.py

First run the original inventory fixture probe: one trusted build plus positive,
unsupported-static, type-error and invalid-mode controls. Retain/re-admit its
same exact immutable native bytes and passive ELF projection. Four additional
ordinary runtime roots run the MIR positive fixture, unsupported assembly
fixture, deliberate type error and definition-budget refusal. Runtime tools
must match the build snapshot
and equal the successful inventory fixture subset. Each root retains existing
nonroot/offline/read-only/no-host-mount/bounded-noexec-output framing, finite
deadlines and verified scoped cleanup. This is one build and eight runtime
sessions, with independent resource ownership and no development forwarding.

The pinned driver queries optimized_mir only for Fn/AssocFn entries in the
actual mir_keys set. Earlier stealable representations and constant/constructor/
closure body queries are avoided. All other MIR keys are retained as unprojected
obligations; missing function bodies remain unavailable. Capture the final
same-invocation definition inventory after MIR queries. Exhaustively match the
typed terminator enum, refusing unsupported variants without a fallback, and
record only FnDef/FnPtr operands with unresolved instances/generic arguments.
External stable crate hashes are compiler claims, not authenticated identities.

The independent VER35aj receiver validates the exact canonical bounded result.
Separate finite fixture obligations require local/nonlocal definition operands,
an unresolved function pointer, at least three associated-method bodies, an
unavailable abstract trait method and unprojected constant/constructor keys.
The real pinned fixture emitted7 bodies/12 blocks,1 external crate,1 unavailable
function,2 unprojected keys and1 function pointer in4390 bytes. Those counts
are observations of this fixture/configuration, not arbitrary-source closure.

The harmless empty assembly fixture is compiled/analyzed only. It must reach
the exact unsupported-MIR exit5 message with no artifact; the deliberate type
error must retain exit1/E0308/no artifact. A crash, arbitrary failure or missing
positive output cannot satisfy a control. Invalid native arguments retain
exit4, unsupported definition kinds exit3. Complete records are constructed
before output writes, under the existing512KiB/4096-definition/2048-block/
65536-statement-count/1024-external-crate/256-successor ceilings.

VER35al adds a fixed public tuple struct with4097 public u32 fields. It must
reach the distinct native definition-budget exit6, exact fixed budget message
and no artifact, after the supported premise passes. Generic premise exit4,
compiler errors or crashes cannot satisfy that control. Only definition/key
count overflow uses this refusal; other resource bounds are not claimed to
have separately exercised native controls. No constructor body or fixture
machine code executes. The complete diagnostic has nine isolated frames.

Detailed local diagnostics retain build/inventory premises, fixture/native/
tool/image/invocation/script/stream context and structural counts. The compiler
and exporter share an identity. Statement counts do not analyze operations;
successors omit predicates/cleanup labels; FnDef is not resolved dispatch or
an executable instance. Global assembly and other non-function/implicit effects
remain unresolved even when not present in the projected function bodies.
Eligibility/capability stay not-evaluated, semantic completeness/source binding
not-established, receipt/producer origin not-authenticated. Installed MIR
composition, full type/instance/statement/rvalue/callback/dependency/foreign/
drop/panic/allocation effects and complete evidence/policy/artifact/owner
approval remain open. F13 unavailable; no registry, hardware/key/account action.
