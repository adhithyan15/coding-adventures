# VER35p — Offline native linker selftest

**Work item:** [#21214](https://github.com/adhithyan15/coding-adventures/issues/21214).
**Parent:** VER35n/o, #21172/#21183. No candidate object/source is accepted.

Before an installed rlib enters a native validator link, establish a fixed
trusted linker fixture inside the constrained root. The host may inspect only
fixed trusted tool metadata; no candidate object/binary enters host compiler,
linker or native dependency discovery.

Initially admit only Rust1.100.0 Linux x86_64 GNU with caller-trusted system
GCC14.2.0/binutils provenance and immutable configuration. Select the fixed cc
and ld.bfd drivers, collect2/lto-wrapper/plugin, reviewed startup objects and named
runtime linker scripts/libraries. Query only fixed metadata arguments; require
the expected canonical GCC14/system-library locations and absent custom specs.
Snapshot the exact selected files and fixed trusted-tool native runtime closure
using hardened reads. Do not copy a whole system directory. Unknown layouts,
unavailable inputs, path collisions and byte/file limits refuse.

Reserve fixed input bytes/files within the existing 768MiB/256-file staging
budget, including linker additions. Bake only a harmless fixed Rust main.
Add two closed private compiler profiles: native-positive and native-missing.
Use fixed bin/strip/linker settings; the latter adds only a fixed nonexistent
object input as a refusal control. No candidate flag/configuration/search path
is accepted. Preserve the candidate-free public rlib compiler selftest.
Select GNU BFD explicitly with Rust linker-features=-lld and the fixed
-fuse-ld=bfd driver argument. The target's default self-contained linker is not
part of this measured tool closure; no missing-tool fallback is permitted.

Use the same offline/read-only/nonroot/capability-free/no-host-mount root,
bounded noexec tmpfs, CPU/memory/pids/time/output limits, proxy clearing,
explicit image id and verified owned tag/container teardown. The linker may
produce native bytes in noexec output; do not execute them during this selftest.
Compiler/exporter output remains unauthenticated data, not a build receipt.

The positive premise requires exit0, empty diagnostics and bounded native
output that passes the reviewed passive x86_64 ELF projection. The control
requires exit1, the specific missing object/linker diagnostic and no output.
An unrelated error or any nonzero status is insufficient. Keep output capture
within its existing bound; oversized native output fails rather than widening
the limit without measurement/specification.

Record exact tool/input/output/image/invocation identities and the passive
native projection as diagnostics. Later work must link a fixed trusted API
validator against admitted installed bytes inside this boundary, then stage
those exact native bytes under first-instruction observation. Authenticated
tool/runtime closure, source-to-binary/behavior/evidence/policy/owner binding,
strict syscall semantics and capability qualification remain required. F13
stays unavailable.

Acceptance: fixed metadata/path/selection budgets, closed arguments, specific
control, passive output admission, lifecycle/refusal/teardown tests using inert
data/fake trusted tools; real local fixed linking where available; lint/docs/
lessons and independent security review before push. No adversarial source,
exploit demonstration, produced-code execution, registry/key/account operation
or qualified linker receipt.
