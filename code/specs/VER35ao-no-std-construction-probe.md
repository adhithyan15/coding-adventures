# VER35ao — Admitted no_std compiler construction controls

#21254, required infrastructure for VER35an/#21250. Exercise specific source
construction constraints through the existing ordinary offline compiler, not
string assertions. These controls establish no complete capability/effect pass.

## Admission and immutable private probes

New probe_nostd_codec accepts only the pilot's existing package/version/
source_revision/artifact/git_dir context plus explicit toolchain and optional
Docker. Reuse _admit_codec before compiler work and carry original immutable
archive member bytes. The original source/export must correspond to a committed
snapshot with its selected evidence data; correspondence alone is not truth or
authorization of those data. No new archive reader or backend selection.

VER35ap requires the fixed core_alloc=True admission path and records
source_profile core-alloc-v1. There is no caller profile override. Construct
six private input dictionaries in fixed order, changing only src/lib.rs with
the following trusted constant transformations (suffixes include leading LF):

- positive: no change, original source exactly;
- generated-type: append a private constant referring to
  crate::capabilities::PureCapabilities, which must compile;
- missing-module: require exactly one literal `mod capabilities;` binding
  line, remove only that line from a private copy, and append the same fixed
  type-reference constant; this must fail E0433 mentioning capabilities;
- ambient-std: public probe function referencing std::fs::metadata with the
  harmless constant /input/ver35-no-std-probe; no probe code executes;
- unsafe: public probe function containing only an empty unsafe block;
- allow-override: a local allow(unsafe_code) on that same empty-block function.

Keep the original dictionary and bytes unchanged; never overwrite/reopen the
admitted source/archive paths. Callers cannot supply probes, source overrides,
flags, paths or limits. Record every exact modified source identity separately
from the original member identities. Probe outputs are intentionally different
source contexts and must not be described as original artifact builds.

## Closed ordinary compiler cases

Add nostd-positive, nostd-generated-type, nostd-missing-module,
nostd-ambient-std, nostd-unsafe and nostd-allow-override to
the closed compiler profile set. All select /input/codec/src/lib.rs,
/out/codec.rlib, crate wasm_leb128 and the existing edition2021/rlib/opt-level0/
panic-abort/sysroot settings. No bootstrap, native driver or arbitrary compiler
arguments. Ordinary1MiB/512KiB frame limits and256-file/768MiB input/tool budget
remain unchanged. Reuse installed._stage, reservations, image-path/collision/
byte checks and verified per-session cleanup. Each case uses a separate owned
root, offline/nonroot/read-only/no-host-mount with bounded noexec output.

Both positive cases must compile successfully with empty stdout/stderr and the normal
nonempty rlib framing. It runs first and is required before any negative case.
Negative cases require compiler status1, empty stdout and no artifact:

| Case | Required diagnostic |
| --- | --- |
| missing-module | E0433 and capabilities reference |
| ambient-std | E0433 and std reference |
| unsafe | usage of an unsafe block and unsafe_code lint |
| allow-override | E0453 and unsafe_code lint |

Pin the exact standard Rust1.100 diagnostic spelling in implementation/control
tests, including backticks where emitted. A crash/status139, unrelated error,
mere warning, extra stdout or artifact cannot satisfy a control. Do not use
cap-lints/allow flags, weaken source attributes or accept disabled compilation
to make checks pass. Compare complete compiler tool snapshots across all six
roots; different successful tool subsets cannot share one result.

## Diagnostic scope and acceptance

Return only ver35-no-std-construction-diagnostic-v1: fixed eligibility/capability
not-evaluated, semantic completeness not-established and build receipt
not-authenticated. Retain original artifact/source/declaration/member identity,
each probe source identity, exact image/tool/invocation/script/stream context
and whether the input was original or a fixed appended probe. Keep detailed
data local, no CAS02/publishing/approval authority. This probes the specified
std path and lint behavior, not all possible aliases, explicit std imports,
dependencies, foreign/assembly/runtime/allocator/sink effects or compiler flags.
Independent analysis/runtime/artifact/source/policy/owner closure remains.

Acceptance: real Git/archive admission before tools; positive required first;
exact original/private mutated bytes survive path replacement; precise profile/
diagnostic/artifact/status refusals; runtime tool drift and teardown failure;
all immutable reservations and legacy compiler regressions; actual admitted
source six-frame run, standard-library-only tests, coverage/lint/docs/lessons/
registry and independent security review. F13 stays unavailable; no actual
filesystem probe execution, registry, hardware/key/account operation.
