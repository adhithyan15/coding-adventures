# Offline fixed Rust compiler selftest

ver35_compiler_probe.py tests a fixed Rust 1.100.0 Linux x86_64 GNU toolchain
inside an offline container. It accepts only a caller-trusted toolchain root
and optional trusted Docker client. There is no candidate source, command,
configuration or compiler-flag argument.

The application snapshots the fixed compiler, its trusted native runtime and
selected standard-library files. It stages only those bytes and two fixed
harmless inputs under an explicit rootfs. Pinned unused sanitizer archives are
excluded; unexpected entries and file/count/aggregate budget overruns refuse.
The host executes only trusted discovery tools, never a candidate compiler
input or produced program. Tool/runtime provenance and immutable host
configuration remain caller preconditions; hashes/version strings do not
authenticate them.

    python3 -I /trusted/main/code/scripts/ver35_compiler_probe.py \
      --toolchain /trusted/rust-1.100.0-x86_64-unknown-linux-gnu
    python3 -m unittest discover -s code/scripts/tests -p test_ver35_compiler_probe.py
    VER35_LIVE_COMPILER=/trusted/rust-1.100.0-x86_64-unknown-linux-gnu \
      python3 -m unittest discover -s code/scripts/tests -p test_ver35_compiler_probe.py

Direct rustc emits an rlib, avoiding Cargo, registry resolution, build scripts,
external macros and native linking. The fixed invocation uses an explicit
sysroot, cleared environment and uid/gid65534 with no capabilities. The root
is read-only, network disabled, IPC private and output limited to a noexec
tmpfs; pids/memory/CPU/time/output bounds and proxy unsets remain explicit.
Only the exact imported image id runs, with pulls disabled. Owned containers
must be absent and the owned image tag removed before a result returns.

Three controls require specific premises:

- Valid wrapping-add library compiles with empty diagnostics and nonempty
  ar-format output.
- Deliberate type mismatch returns E0308, exit1 and no artifact.
- The same valid input cannot emit under the read-only root: exit1, EROFS and
  no artifact. Its sealed output directory is owned/writable by uid65534, so
  ordinary directory permissions do not explain the refusal.

Compiler and exporter share the unprivileged identity. Their canonical bounded
frame is diagnostic output data, not an independent build receipt. Results
retain exact tool/input/output identities and raw streams. An archive magic
check and successful compilation do not prove the emitted library's semantics.

This fixed fixture does not admit candidate source or qualify a compiler,
runtime or release. Installed-source validation and constrained compilation,
authenticated tool/runtime closure, produced-byte binding and independent
static/runtime/evidence/policy/owner checks remain required. F13 stays
unavailable. See VER35n and #21211. No registry operation or key/account change.

The private fixed-profile lifecycle is shared by separately specified
installed-source and native-linker entries. This public selftest retains only
its three candidate-free rlib cases; it does not expose those other inputs.

VER35ao adds six closed ordinary-rustc cases solely for the separately admitted
[core/alloc construction application](ver35-nostd-probe.md). They retain the
ordinary frame/tool/input limits and fixed crate/sysroot/output settings. Two
positive cases must compile; module/std/unsafe/override controls require their
specific diagnostics, exit1 and no stdout/artifact. No general source/flag
selector, bootstrap setting, candidate execution or eligibility pass is added.
