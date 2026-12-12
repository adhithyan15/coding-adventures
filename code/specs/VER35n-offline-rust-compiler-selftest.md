# VER35n — Offline constrained Rust compiler selftest

**Work item:** [#21211](https://github.com/adhithyan15/coding-adventures/issues/21211).
**Parent:** #21183, #21172, VER35. No candidate source/command is accepted.

Compilation is an input-processing boundary even with no produced-program
execution. Establish a fixed trusted fixture before compiling installed package
source. This selftest accepts a caller-trusted Rust 1.100.0 Linux x86_64 GNU
toolchain root and Docker client, never candidate paths, source, flags or tools.
Host tool/runtime provenance and immutable configuration remain preconditions;
snapshot identities and a version string do not authenticate them.

Construct an offline explicit rootfs from the hardened snapshots of bin/rustc,
its trusted native loader/dependencies, the selected target's standard-library
files and the existing fixed trusted shell/base64 tools. Map compiler-relative
paths under /opt/rust, preserving its relative runtime lookup. Never put
candidate bytes into host ldd/compiler execution. Bound selected tool files to
256, each payload to 256 MiB, aggregate to 768 MiB, and check canonical staging
names/collisions. Source symlinks may resolve only within the trusted toolchain
for compiler/stdlib selection; fixed trusted system runtime resolution remains
explicit. Read snapshots with the existing descriptor-hardened reader.
Validate compiler/sysroot resolution within the trusted toolchain before host
execution/enumeration. Select rlib/rmeta/shared stdlib files; explicitly exclude
the pinned toolchain's eight stable_rt sanitizer archives (sanitizers are not
enabled). Unknown other entries refuse. Include fixture bytes in the aggregate
budget, and reject empty native runtime discovery/invalid import identities.

Bake only two harmless fixture files: a valid public wrapping-add function and
a deliberate type mismatch. Use a fixed direct rustc rlib invocation with
edition2021, explicit sysroot, no Cargo/build script/proc macro/config/registry,
fixed crate name/codegen settings and no execution of the generated archive.
The invocation runs through env -i with only fixed PATH/TMPDIR under uid/gid65534,
all capabilities dropped, no-new-privileges, read-only root, no network/private
IPC and no host mount/socket/secret. Writable output is a bounded noexec tmpfs.
Bound pids64, memory1GiB, CPU1, each command60s and total selftest180s; reserve a
separate bounded cleanup allowance. Unavailable prerequisites fail honestly.

Run three fixed cases: valid rlib compilation, type-error rejection and an
attempt to write valid output under the read-only root. Require the
positive result before interpreting controls. Valid compilation requires exit0,
empty diagnostic streams and a nonempty ar-format output. Type refusal requires
exit1, E0308 and no artifact; read-only refusal requires exit1, the specific
read-only-filesystem diagnostic and no artifact. Stage its otherwise writable
sealed output directory owned by uid/gid65534 with mode0700, so DAC alone does
not explain the refusal. Arbitrary failure is not a
successful control. Inputs are fixed trusted text, never an adversarial payload.

Export only a canonical bounded five-line diagnostic frame (protocol/status/
base64 stdout/stderr/artifact). The compiler and fixed exporter share the
unprivileged identity: this is output data, not an independent build receipt.
Bound transport1MiB and aggregate decoded output512KiB. A failed/malformed/
truncated export fails. Record exact fixture/tool/output identities; no returned
boolean grants capability, compiler or release qualification.

Import with an owned nonce label, run the exact imported image id with pulls
disabled, and verify that label/id before deleting only the owned tag. Always
remove the exact scoped case container and confirm absence, including failures;
unknown teardown fails. Reuse the bounded trusted-tool runner and fixed rootfs
helpers, but do not widen the observer's separate capture policy or subject
authority. No privileged container, SYS_ADMIN, publication identity or daemon
socket enters the rootfs.

Acceptance: harmless fake-tool controls for selection bounds, mapping, arguments,
framing, failure specificity, identity drift and cleanup; real local fixed
compilation/controls where available; lint/docs/lessons and independent security
review before push. Later installed-source admission, isolated build inputs,
authenticated compiler/runtime closure, produced-artifact binding, static/
runtime/evidence/policy/owner checks remain required. F13 stays unavailable.
No candidate compiler execution, exploit demonstration, registry/key/account
operation or qualified build receipt is introduced by this selftest.
