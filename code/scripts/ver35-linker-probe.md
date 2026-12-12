# Offline native linker selftest

ver35_linker_probe.py snapshots a closed caller-trusted GNU linker/driver/
startup/runtime subset beside the pinned Rust toolchain. The public selftest
accepts only the trusted Rust root and optional Docker client; no candidate
source, object, command, configuration or linker flags are accepted.

The initial profile requires GCC14.2.0 and its expected system/GCC14 paths.
Fixed metadata queries select cc, ld.bfd, collect2, lto-wrapper/plugin,
startup objects and named linker scripts/libraries; unknown layouts or custom
specs refuse. Hardened reads capture only those files and the trusted tools'
native runtime. No whole system directory is copied.

    python3 -I /trusted/main/code/scripts/ver35_linker_probe.py \
      --toolchain /trusted/rust-1.100.0-x86_64-unknown-linux-gnu
    python3 -m unittest discover -s code/scripts/tests -p test_ver35_linker_probe.py
    VER35_LIVE_LINKER=/trusted/rust-1.100.0-x86_64-unknown-linux-gnu \
      python3 -m unittest discover -s code/scripts/tests -p test_ver35_linker_probe.py

A fixed harmless main program is compiled/linked only inside the offline,
read-only, nonroot, capability-free build root with no host mounts, bounded
noexec output and verified owned-resource teardown. Fixed flags explicitly
select GNU BFD and stripped output. Rust's default self-contained linker is
outside this measured profile. There is no missing-tool fallback.

The positive case requires exit0, empty diagnostics and native output admitted
by the passive x86_64 ELF projector. The control requires exit1, the specific
nonexistent object/linker diagnostic and no output. A compiler/setup error does
not satisfy that control. The output executable is never run by this selftest.

Exact selected tool/input/output/image/invocation identities and the native
projection are diagnostic data. Compiler/exporter share the unprivileged
identity; output is not an authenticated build receipt or a source/behavior
proof. Tool/runtime authenticity, installed-validator linking/execution, strict
syscall semantics and full static/evidence/policy/owner binding remain required.
F13 stays unavailable. Detailed local diagnostics are retained for failed
premises while public refusals keep fixed text.

Future persistence should use the shared CAS02 brick, and future executor
integration should reuse KILN07's stage contracts. The current Go/native
namespace pilot does not supply this Rust/BFD profile. See VER35p and #21214.
