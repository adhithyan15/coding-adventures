# VER35cu — Admit a regular inode before invoking a readable open

#21349 blocks #21348 under #21161/#21158. The old shared input reader opens
a leaf O_RDONLY|NONBLOCK before fstat; nonblocking prevents a FIFO hang but
cannot prevent a device open handler. Strengthen the existing host boundary
without changing regular-input byte/API/identity results. No native/package
execution or stronger source/effect/eligibility claim follows.

Qualify Linux only with O_PATH, O_NOFOLLOW, O_DIRECTORY, O_NONBLOCK, O_CLOEXEC
and descriptor-relative os.open support. Unsupported facilities/platforms
explicitly refuse before opening an input. No check-then-readable-open fallback.
Current-process procfs supplied by the trusted host is a prerequisite, not a
cryptographically authenticated service or proven by filesystem type alone.

Extract a private no-follow absolute-component directory walker with held FD
and guaranteed closure. Reject parent traversal and walk root/each ancestor
with O_DIRECTORY|NOFOLLOW|CLOEXEC. Pin only the requested leaf relative to that
directory using O_PATH|NOFOLLOW|CLOEXEC; fstat must establish regular type and
exactly one link BEFORE any readable leaf open. Pinning a device itself must
not invoke a readable device operation. Reject symlinks/special/hardlinks then.

Hold /proc through the no-follow directory walker, then follow only the fixed
trusted kernel self directory magic link with O_DIRECTORY and open its fd
directory without following links. This deliberate fixed procfs exception does
not allow an input-controlled symlink or assume os.getpid matches the mount's
PID namespace. Read-open only the decimal pin descriptor relative to that
held self/fd directory; following this specific kernel FD magic link is deliberate.
Use O_RDONLY|NONBLOCK|CLOEXEC and immediately compare the full existing descriptor
stamp with the pinned inode. Keep pin/read/proc and the final input-parent
directory descriptors held while reading; earlier ancestor descriptors close
as the no-follow walk advances. Verify pin stability after use and close
everything on every path. Missing self/fd or the required host-provided procfs
premise must not produce a numeric-PID or ordinary-path fallback.
No arbitrary proc path/leaf/source override enters the public API.

Extract existing bounded regular-file/exact-one-link/size/chunk/hash/descriptor-
stamp logic as a private held-descriptor reader; `_read_identity` continues to
use it through `_open_regular`. Preserve empty/exact-size/collect/hash results,
regular input error behavior and fixed privacy. It does not own/close caller
descriptors. Existing public candidate records/capture/check interfaces and
all source/native/compiler/projection schemas/caps/commands stay unchanged.

Test an independent complete positive input first, then real temporary FIFO/
directory/symlink ancestor/leaf/hardlink refusal without a readable special open.
A harmless device O_PATH pin may be used with a wrapper that would fail before
any readable device invocation. Verify exact proc-pin/read identity, replaced
path behavior, changed pin/read metadata, unsupported platform/facilities,
missing/proc errors, regular read errors/partial/growth/limits and all descriptor
closure. Stamp fixtures must target the regular-leaf event, not a global fstat
call ordinal whose meaning changes when directory/proc admission is added.

Preserve all existing candidate/legacy/data/source/metadata tests and compare
real admitted compiler metadata/support/source byte identities through the new
boundary. High meaningful coverage/full VER35/registry/Ruff/docs/lessons and
independent exact-head security review before push. Host/procfs control,
immutable staging, unseen ABA/replacement and multi-file atomicity remain trust
limits; held pins constrain the inode actually read, not universal path history.
No registry/key/account operation or F13/release qualification.

## Independent delivery

Deliver #21349 on current main, preserving the final reviewed warehouse
reader/test/documentation bytes from 55ab01de5ac20530c2a2bf23144c98774f71dbbd.
The original design/spec amendments preceded that implementation. Commit this
complete delivery specification before copying code. Carry only input-reader
hardening, its tests/registry/docs/changelog and relevant lessons; no bundled
producer, package source, compiler command or release-qualification change.
Re-run all VER35 tests available on main, focused coverage, registry contracts,
Ruff, full DocShards/lessons and real metadata/support byte comparisons before
independent exact-head security review and an automatically merging PR.
