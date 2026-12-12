# VER35u — Installed validator startup resource envelope

Work item #21222. Parent VER35s/t and #21161/#21189. This finite x86_64
glibc/Rust validator profile checks observed resource use, not library purity
or release eligibility. Trusted independent trace origin, Docker/observer/root
integrity and actual staged runtime identities remain explicit preconditions.

First verify the independently observed pure seccomp installation (VER35t).
Inspect every earlier record, including failed attempts. Use a separately
authored fixed resource policy; do not derive an allowlist from candidate text.
Track fd3 through exclusive successful open/read/map/stat/query/close lifetimes;
fd0/1/2 are launch streams, with no startup data I/O permitted. Reject unknown
descriptors, double opens/closes, descriptor ambiguity and an open fd at install.
The strict structural profile already excludes additional exec/process/thread
creation and signals. Candidate markers do not select the boundary.

Resource paths are fixed runtime libgcc_s.so.1/libc.so.6 under
/lib/x86_64-linux-gnu, self-only /proc/self/maps, /proc/self/cgroup,
/proc/self/fd and /sys/fs/cgroup/cpu.max. Only fd3 opens, read-only exact flags,
are supported; /proc/self/fd additionally requires NONBLOCK|DIRECTORY. The loader
may probe absent /etc/ld.so.preload, /etc/ld.so.cache and fixed libgcc hwcaps
x86-64-v2/v3/v4 file/directory paths, with ENOENT only. No arbitrary path or
relative resolution is accepted, even when the attempted access failed.
Readlink of /proc/self/fd/3 is only an ENOENT check after fd3 is closed.
Metadata-only statx of /sys/fs/cgroup/cgroup.controllers is separately scoped.

Decode bounded complete C-string bytes without evaluation. For paths require
the exact ASCII bytes above, no NUL/control/traversal aliases. Read/pread buffers
must decode completely and agree with returned lengths/count bounds. Read,
pread64, fstat, empty-path statx and lseek operate only on the live scoped fd.
Directory enumeration is only on the fd-audit resource, with complete entry
names limited to dot/dotdot and descriptors0..3; unknown entries refuse.
Opaque metadata values do not authenticate file contents or resolver behavior.

Require the three fixed staged native runtime identities (libgcc/libc/loader)
as caller-trusted inputs, with strict SHA-256/length fields and finite limits.
They bind resource names to the capture's actual staged identities; they do not
authenticate build/source origin. Unknown catalog entries never widen resource
policy. Bind selected identity bytes canonically into the diagnostic report.

Memory setup is self-only and bounded: anonymous nonexecutable private mappings
with only known FIXED/STACK variants, or the fixed anonymous DROPPABLE random
state mapping; executable file mappings only from the currently open fixed
runtime DSO, private DENYWRITE with optional FIXED, never writable-executable.
No file mappings of proc/cgroup resources. Positive lengths and offsets are
bounded; total observed mapping length at most64MiB, individual at most16MiB.
Mprotect only removes access to NONE or READ; no executable/writable widening.
Brk and munmap retain bounded canonical self-memory argument forms.
This resource profile does not prove address-space or loader correctness.

Recognize only fixed self setup: ARCH_SET_FS; set_tid_address/gettid agreeing
with the observed pid; set_robust_list length24; rseq length32/flags0/signature
53053053; self stack-limit query or zero core-limit setting; zero-time poll
of fd0..2 with no requested events; scoped SIGPIPE/SEGV/BUS action setup,
alternate-stack query/setup and the two fixed self signal-mask operations;
self affinity queries; getrandom of8 NONBLOCK and32 flags0 bytes, at most two
calls/40 bytes total; no-new-privileges setup; Landlock ABI-only query with
bounded result or ENOSYS. Unsupported calls, flags, result shapes or quantities
refuse. These validator setup operations are separate from an empty library
capability grant and may not be exported as package permissions.

Compose the existing installed diagnostic with both observed filter and startup
reports over the same exact trace/launch/runtime bytes. Preserve distinct raw
capture, structural framing, kernel-install/post-install agreement and startup
resource-envelope claims. Any disagreement/refusal fails the diagnostic.
Keep capability_verdict/eligibility not-evaluated and receipt not-authenticated.
Startup resource accounting is finite observed evidence, not proof that the
library was never entered before arming, complete source/trait coverage or a
guarantee against memory/vDSO/compiler/kernel/observer attacks.

Tests use harmless hand-authored complete trace records with inert data and
identities, no copied private raw diagnostic. Cover ungranted paths/failed
attempts, writable opens, fd laundering, directory escapes, buffer/identity/
memory budgets, cross-process setup, unknown flags/calls and consistent combined
trace binding. Check the separately captured real installed trace. No host
service in the pure checker; use existing capture composition for real runs.
Independent security review before push. Full static/generated interfaces,
declared/static/observed/evidence binding, authenticated tool/support origins,
Warrant and hardware approval remain required. F13 stays unavailable. No
registry/account/key operation. Future persistence reuses CAS02.
