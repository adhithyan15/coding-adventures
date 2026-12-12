# Isolated fixed compiler callback probe

ver35_driver_probe.py composes the fixed trusted driver build with two separate
offline runtime roots. It executes only that candidate-free probe, with one
fixed valid source and then one fixed deliberate type-error source. No caller
source/flags or installed package context is accepted, and no driver runs on
the host.

    python3 -I /trusted/main/code/scripts/ver35_driver_probe.py \
      --toolchain /trusted/rust-1.100.0-x86_64-unknown-linux-gnu \
      --metadata-pins /trusted/policy/compiler-metadata-pins.json \
      --support-pins /trusted/policy/compiler-support-pins.json \
      --source-sha256 EXPECTED_REVIEWED_FIXED_SOURCE_SHA256
    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_driver_probe.py

The native output is re-admitted from bounded canonical stream bytes and its
passive projection before runtime tools. Retain those immutable bytes, never
re-open a native output path. Runtime snapshots use ordinary256-file/768MiB
budgets with driver/fixture reservations, must cover their payload entries and
match build tool identities, and reject known development/support basenames.
Do not forward build metadata/support or native-linker inputs to runtime roots.
Caller-owned immutable tool inputs and trusted host adapters remain premises.

Both runs are nonroot, offline, read-only, capability-free and have no host
mounts. Writable output remains bounded/noexec. A fixed command-local library
lookup path selects staged compiler/runtime libraries; no build bootstrap
variable or source feature mechanism enters the runtime command. Each session
retains finite deadlines and verified scoped cleanup. The complete operation
has exactly one build and two runtime sessions.

The positive fixture must exit0 with empty streams and the exact bounded
callback marker/count4 (root, explicit function, implicit std import and
edition prelude use). This count follows the pinned fixed source and compiler
context, not an inferred universal callable inventory. The negative fixture
must exit1 with specific E0308 and no observation. Crashes, arbitrary failures,
missing/noncanonical/oversized output, another count or context drift refuse;
the negative case never begins without the positive premise.

Diagnostics bind driver/fixture identities, build and runtime tool/image/
invocation/output records and fixed scripts including local environment and
export framing. Script recording is unqualified context, not authentication
that a producer executed the reviewed script. The compiler/exporter are one
identity; complete tool/assembler source/provenance/policy closure is separate.
Keep detailed live outputs local. Future static CAS02 storage needs its own
reviewed profile.

Eligibility/capability verdict remain not-evaluated, semantic completeness
not-established and build receipt not-authenticated. A finite local-definition
count is not a structured inventory, complete dispatch/instance/dependency/
effect analysis or proof of honesty. Generated interfaces, independent
declared/static/observed agreement, Warrant/evidence/policy/source/artifact
binding and owner approval remain required. F13 unavailable; no registry,
account/key/enrollment or hardware operation. VER35af, #21235.
