# VER35bp — Pinned LLVM tool-role inputs

#21292 continues VER35bo. Before isolated native profile processing, admit the
three explicitly pinned tool resources through a host-free core and separate
read-only host application adapter. Reuse the bounded strict JSON receiver and
descriptor-safe byte reader; introduce no executor, store or native parser.

`ver35_llvm_tools.admit_llvm_tools(pins, *, read_asset)` accepts exact bytes
<=8KiB, JSON depth<=4/nodes<=128, duplicate/noninteger/nonfinite refusal. Exact
fields: schema=ver35-llvm-tool-pins-v1, rust_version=1.100.0,
compiler_commit=0ef1bc386059596dada8fb65b50425aab2ea637a,
llvm_version=23.1.5, llvm_commit=0a5579eb649d3634a9c30ac873300cc2944fa070,
target=x86_64-unknown-linux-gnu, assets. Assets are exactly cov, profdata and
llvm-library, each exact lowercase SHA256/positive exact-int length. Executable
roles <=2MiB each; shared library <=256MiB; total<=260MiB. Reject all incomplete,
extra, cross-profile, malformed or over-budget policy before any asset read.

The required explicit reader accepts only `(resource_id, limit)`; these IDs
are portable opaque role names, never caller/native paths or descriptors. No
default reader/host backend. Read each role exactly once with its admitted
length bound, require exact immutable bytes/length/SHA, freeze retained bytes
and deterministic role catalog. Provider errors become fixed refusals without
provider text, local paths or payload. No binary format/version parser runs.
Descriptions contain identities/closed profile metadata, no original pin text
or host roots. Pin schema, reported versions and hashes do not authenticate
origins, validate tool format/version, bind the compiler's LLVM library or
authorize a binary to execute. Processing/measurement stay not-performed and
eligibility/capability not-evaluated. Later assembler must own admission and
check the compiler library bytes plus isolated actual versions/context.

`ver35_llvm_tools_snapshot.snapshot_llvm_tools(pins, *, artifact_root)` is an
explicit host adapter, not imported by the core. Read bounded pins once, then
provide a reader restricted to the three fixed relative paths bin/llvm-cov,
bin/llvm-profdata and lib/libLLVM.so.23.1-rust-1.100.0-stable. Validate canonical
absolute root syntax without aliases/traversal; use existing hardened reads
to reject symlink/hardlink/special-file/changed-file/ancestor escapes. Keep
host root out of the catalog and no execution/network/environment authority.
The callback remains scoped to those roles and declared maximums even if
called directly; never expose an unrestricted filesystem object.

Controls: strict policy before reads, exact role/length/type/digest boundaries,
bounded provider callbacks and privacy failures, retained/frozen bytes and
relocation-stable catalog, no implicit host acquisition, descriptor-safe
adapter traversal/alias/special-file/path replacement refusals. Meaningful
coverage well above80%, VER35/registry tests, Ruff/docs/lessons/changelog and
independent exact-head security review before push. Actual matching tools may
be passively snapshotted locally; never publish private hashes/paths/bytes.
Native tools/profiles are not executed/parsed here; existing compiler SDK,
production/instrumented commands/protocols and qualification stay unchanged.
F13 unavailable; no package/registry/hardware-key/account operation.
