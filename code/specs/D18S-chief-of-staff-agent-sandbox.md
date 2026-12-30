# D18S — Chief of Staff Agent Sandbox and Capability Broker

## Overview

An agent declares what it needs, is launched into an OS sandbox that can grant
nothing else, and reaches the rest of the system through one inherited channel.
Everything it is allowed to do, it does by asking. Everything it is not allowed
to do, it cannot express.

This spec fixes where enforcement lives. Four mechanisms in this stack look like
they enforce capabilities, and only two of them do:

| Mechanism | What it actually gives you |
|---|---|
| Sign-time source analysis | The declaration is honest. A **check**, not a boundary. |
| Generated capability SDK | The sanctioned path is typed and obvious. **Ergonomics**, not a boundary. |
| OS sandbox at spawn | The agent cannot *express* the operation. **A boundary.** |
| Broker request handling | The agent's request is not *permitted to achieve* the operation. **A boundary.** |

Conflating the first two with the last two is the central risk. A generated SDK
that omits a function has removed a convenience, not a capability: the process
still owns its address space and can write whatever bytes it likes to whatever
descriptor it holds.

**Depends on:** D18 Chief of Staff, D18D Tool API, D18R Supervision Tree,
spec 13 Capability Security, D21 Capability Cage.

**Amends D18R.** D18R's "What this spec does not decide" left two questions
open. This spec closes both: host profiles live in the **signed agent
manifest**, and supervisor-to-agent transport is **stdio, and is the only
channel the agent has** (S-I2).

**Amends spec 13.** Spec 13's threat-scenario tables describe Layers 3-5 as
*blocking* an attacker. Under S-B1 they detect and refuse to sign; they do not
prevent execution. Those tables are reworded accordingly. Spec 13's Layer 0b
(No Install Hooks) is retained and is load-bearing for S-I4.

**Removes a dependency.** Today's deny-all is Deno's permission system
(`chief-of-staff-host-runtime/src/package.rs`, `DENO_FLAGS`). That is a real
boundary, but available to one language runtime. This spec adds an OS-level
boundary that is language-agnostic by construction, so an agent may be written
in any language.

---

## Normative status

This document went through four adversarial security-review rounds. Every round
found a CRITICAL, and **every round's CRITICAL was created by the previous
round's fix**: round 2 by the brokered-by-default default, round 3 by the
capability bars, round 4 by the pre-exec wrapper. The invariants were never
overturned; only the mechanism kept breaking.

That is a fact about the activity, not only about the text. Syscall-level
mechanism is being specified in prose with nothing to run it against, and each
mechanical detail creates new interactions with the others. A wrapper that
actually runs, with a negative test suite, settles these questions in an
afternoon and settles them with evidence.

So the two halves of this spec have different status:

**Normative — the invariants.** Stable across all four rounds. Changing one is a
spec amendment.

| | |
|---|---|
| S-B1 | Enforcement is the sandbox and the broker. Layers 0-6 are declaration. |
| S-I1a | The base deny is unconditional and not derived from the manifest. |
| S-I2 | One channel, to the broker, and the *ability* to make another is removed. |
| S-I6 | Brokered by default; the never-grantable set is barred direct **and** brokered. |
| S-K6 | A brokered request may never yield authority the agent could not hold directly. |
| S-K2 | Identity is bound at launch, never asserted by the agent. |
| S-P3 | A platform that cannot enforce fails the launch. It never degrades quietly. |

**Non-normative — the mechanism.** Everything at the level of syscall names,
flag combinations, ordering within the wrapper, and per-platform primitive
choice is *implementation guidance*. It records what four review rounds
established so an implementer does not rediscover it, and it is expected to be
corrected by the implementation and its tests. A mechanism detail that turns out
wrong is a code review finding, not a spec amendment — **provided the invariant
above it still holds.**

The build order's step 1 exists to make this real: the base-deny plan model and
its tests come before any platform work, so the mechanism has something to be
validated against.

---

## Terminology

Continues D18R's OTP vocabulary. New terms:

| Term | Meaning |
|---|---|
| **broker** | The supervisor-launched process that holds the secure channel and mediates every capability the agent exercises. A boundary, not a convenience. |
| **channel** | The inherited descriptor pair connecting an agent to its broker. The agent's entire view of the outside world. |
| **shim** | The supervisor-owned trusted stage that installs the sandbox inside the agent process before agent code runs. |
| **direct grant** | A capability the OS can enforce narrowly, granted to the agent process itself. |
| **brokered capability** | A capability denied at the OS level and available only by asking the broker. |
| **declaration check** | Sign-time or CI analysis. Confirms the manifest matches the source. Not enforcement. |

`host` remains reserved for `chief-of-staff-host`, per D18R.

---

## Where enforcement lives

Spec 13 defines Layers 0 through 6. This spec adds Layer 7 and states which
layers an attacker must actually defeat:

```
Layer 0   Zero external dependencies      declaration
Layer 0b  No install hooks                declaration  (load-bearing for S-I4)
Layer 1   Capability manifest             declaration
Layer 2   Secure wrappers                 declaration
Layer 3   Linter + banned constructs      declaration check
Layer 4   CI gate (static analysis)       declaration check
Layer 5   Hardware-key approval           authorization of the declaration
Layer 6   Sandbox fuzz verification       declaration check (CI, dynamic)
Layer 7   OS sandbox at spawn             ENFORCEMENT      <- new in D18S
          Broker request handling         ENFORCEMENT      <- new in D18S
```

Note that spec 13's Layer 6 is a CI fuzz harness, not the OS sandbox. An
engineer told to "make it impossible at layer 6" would land on a test job.

### S-B1 — enforcement lives in exactly two places, and neither is a document

The **OS sandbox** governs what the agent can express. The **broker** governs
what the agent's requests are permitted to achieve. Layers 0-6 govern what an
agent *says* it does and who approved it.

No design document, review, or gate may describe Layers 0-6 as preventing an
agent from performing an operation. They establish that the agent *declared*
the operation and that a human approved the declaration. If an operation must
be impossible, it must be impossible at Layer 7.

The corollary is the part most easily missed: because S-I6 brokers capabilities
by default, **the broker mediates most operations in the running system**. It
acts on agent-supplied arguments and is therefore a
classic confused deputy. It is reviewed as a boundary, and S-K5 governs it.

### S-B2 — sign-time analysis states its own confidence, per language

`ca-capability-analyzer` walks a Go AST, compares detected capabilities against
declared ones, and bans the escape hatches that would defeat it —
`unsafe.Pointer`, `import "C"`, `plugin.Open`, `reflect.Value.Call`,
`reflect.Value.MethodByName`, `//go:linkname`. That is the correct technique:
rather than analyzing around reflection and FFI, shrink the language to an
analyzable subset and require an explicit declared `ffi:call:*` capability to
opt back out.

The technique's cost scales with how dynamic the language is, and must be
recorded rather than glossed:

| Language | Confidence | Why |
|---|---|---|
| Go | **High**, with gaps | The analyzer walks `go/ast`. Hand-written assembly (`.s`), `//go:cgo_import_dynamic`, and direct `syscall`/`x/sys` calls are outside its view. |
| Rust | **Best-effort, lexical** | `ca-capability-analyzer` ([VER08a](VER08a-rust-capability-analyzer.md)) reads one package's source: it does not expand macros, resolve types or analyze dependencies, and it does not enforce a capability's `target`. `build.rs` and procedural macros execute arbitrary code *at build time*, before any manifest is meaningful. |
| Python, JS, Ruby | **Best-effort** | `getattr`, `eval`, `__import__`, `globalThis[x]`, dynamic `import()` are idiom, not escape hatches. Banning them rejects the ecosystem. |
| Any language with native extensions | **None for the native part** | A C extension calls `open(2)` directly. No source analysis sees it. |

Which Chief of Staff crates run the Rust analyzer in their build (#22142):
`chief-of-staff-agent-manifest`, `-broker-callbacks`, `-broker-protocol`,
`-channel-epoch-activation`, `-cli-core`, `-daemon-authority-provisioning`,
`-daemon-config`, `-daemon-service-files`, `-host-control-protocol`,
`-secure-host-channel`, `-service-reconciler` and `-skill-parser`. The other
Chief of Staff crates do not run it yet, so nothing checks their manifests
against their source. This build-time check is not the sign-time gate.

That build step has two blind spots. The analyzer skips the crate's root
`tests/`, `benches/` and `examples/` folders. And a PASS does not cover
dependencies: authority reached through one only produces a warning, and the
step still succeeds (VER08a G-1).

Two problems compound this and are not solvable by better parsing: the analyzer
must cover the **whole third-party dependency closure**, not just the agent's
own files, and **compiled native code is invisible to source analysis**.

This is acceptable precisely because of S-B1. With Layer 7 holding, an
imperfect analyzer degrades from a security hole into a developer-experience
feature: a clear rejection at sign time instead of an opaque `EPERM` at runtime.

---

## Isolation rules

### S-I1 — the agent process is deny-all by default

Every agent is launched with no network, no filesystem, no subprocess
execution, no FFI or dynamic loading, and no environment inheritance, except
what S-I6 grants explicitly. The deny-all does **not** cover randomness, the
clock or threads: every agent has all three, whatever its manifest says
(S-P1a).

The design makes this cheap: because capabilities are exercised by asking the
broker, the sandbox never has to express "allow reading this path" in OS terms.
Expressing *allow* rules is where OS sandboxing becomes version-dependent and
expensive; expressing deny-all is the cheapest thing every platform primitive
does, and two of them do it natively.

**Denied syscall classes.** Path-based mediation does not cover the IPC
surface. Every agent filter denies, at minimum:

- `io_uring_setup`, `io_uring_enter`, `io_uring_register` (see S-P1)
- `ptrace`, `process_vm_readv`, `process_vm_writev`, `kcmp`
- `kill`, `tgkill`, `tkill`
- SysV IPC (`shmget`, `semget`, `msgget`) and POSIX message queues (`mq_open`)
- `bpf`, `perf_event_open`, `userfaultfd`, `keyctl`, `add_key`
- `mount`, `pivot_root`, `unshare`, `setns`, `personality`
- `socketcall` and every other syscall multiplexer
- `socket(AF_UNIX, ...)` — denied wholesale when no declared capability needs
  it. seccomp cannot distinguish abstract-namespace from pathname unix sockets
  (the name lives in the `sockaddr`, not a register), so the family is denied or
  it is not.
- the `pidfd` family — `pidfd_open`, `pidfd_send_signal`, `pidfd_getfd` (which
  steals descriptors from another process), and `prlimit64` against a foreign
  pid, `process_madvise`, `sched_setaffinity`, `setpriority`, `ioprio_set`

`/proc`, `/sys`, `/dev/shm`, and `/dev` (except `/dev/null` and
`/dev/urandom`) are unreachable in every agent's filesystem domain.

### S-I1a — the base deny is unconditional and is not derived from the manifest

The deny-all base policy is installed identically for a zero-capability agent
and for a maximally-capable one. Manifest lowering may only **subtract** from
it.

This rule exists because the natural implementation inverts it. A plan built as
`manifest.capabilities().map(lower_capability)` produces, for a
zero-capability agent — the strictest agent in the system — an **empty plan**,
and "empty plan" becomes "install nothing," which is allow-all. That is
fail-closed for Landlock (an empty ruleset denies every path) and fail-**open**
for seccomp, for the environment block, and for descriptor handling.

The plan type carries the base policy as a first-class term, and an enforcer
refuses to launch when the base policy is absent.

**Two further terms are recorded in the plan and in the launch audit record
(S-P4): `principal_model` (`shared_uid` | `distinct_uid` | `appcontainer_sid`)
and `broker_topology` (`per_agent` | `per_supervisor`).** A relaxation is
defensible only when the weaker outcome is *visible*: without these a deployment
cannot tell from its own records which model it actually got, and "the launch
proceeds and the audit record says sandboxed" is the exact failure S-P3 and S-P4
exist to prevent. `broker_topology: per_supervisor` is a launch failure under
S-K7. Observing and refusing costs no privilege.

### S-I2 — the agent's channel reaches the broker, not the supervisor

The channel is the agent's entire view of the outside world. It carries
`chief-agent-stdio-v1` (S-K4) on stdin and stdout; no fourth descriptor is
inherited (S-I3).

**fd 2 is decided here rather than derived.** It is bound to a broker-side sink
(or `/dev/null`) that is never read as protocol. It is not the protocol stream:
runtime diagnostics — Python tracebacks, Node warnings, glibc assertion
messages — would otherwise be injected mid-frame into the broker's input. Nor
does it go to the supervisor, which would contradict this rule's own headline
claim by opening an unmediated agent-to-supervisor byte channel. Nor is it left
closed, because the runtime's first `open()` would then land on fd 2 and
stderr writes would corrupt it.

The protocol is framed with a hard bound on every frame. The supervisor's
control channel uses a 4-byte length prefix. `chief-agent-stdio-v1` uses one
JSON object per line, with a maximum line length. Either way, a frame that is
over the bound or fails to parse **terminates the channel** rather than
resynchronizing. It does not reach the
supervisor. An agent that discovers the supervisor's address, socket path, or
PID can do nothing with the knowledge, because it has no syscall with which to
act on it.

State the reason correctly. The agent cannot reach the supervisor **because the
sandbox removed its ability to create a channel** — not because no channel was
configured for it. A design that relies on "we did not give it the code" has
returned to the error S-B1 exists to prevent.

**No channel descriptor may be a terminal.** Each is a `socketpair` or pipe,
verified with `isatty` before control transfers. A tty grants
`ioctl(TIOCSTI)`, which pushes characters into the controlling terminal's input
queue — command execution as the user running the supervisor. `TIOCSTI` and
`TIOCLINUX` are denied in every filter regardless, because Landlock does not
mediate `ioctl` on device nodes below ABI v5 (kernel 6.10).

### S-I3 — descriptor isolation is enforced by construction, not by audit

Every descriptor in the supervisor is opened `O_CLOEXEC` (Windows:
`WSA_FLAG_NO_HANDLE_INHERIT`) **atomically at the open site**. Between fork
and exec, the child then makes every descriptor above 2 close-on-exec:
`close_range(3, ~0U, CLOSE_RANGE_CLOEXEC)`, or `fcntl(fd, F_SETFD,
FD_CLOEXEC)` on each one where that call is unavailable. On Linux the
fallback marks every descriptor listed in `/proc/self/fd`, and a spawn that
can do neither is refused. At exec this has the same effect as
`close_range(3, ~0U, 0)`: every one of them is closed. On other Unixes the
fallback loop is bounded by the larger of the soft and hard descriptor
limits, capped at 2^20. A descriptor above that bound can only exist if both
limits were lowered after it was opened, or if it sits above the cap, and it
is not reached. Marking rather than closing keeps the runtime's own exec-error pipe
open until the exec itself, so a failed exec is still reported as a failed
spawn, not as a child that started and exited. On Windows, handles are
passed with an explicit `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`, never with
`bInheritHandles=TRUE` alone.

A spawn-time descriptor-table audit is retained as a CI lint, not as the
mechanism. The supervisor is thread-per-child; any other thread that calls
`open()` without `O_CLOEXEC` between the audit and the `execve` leaks that
descriptor. An audit is a check, and by S-B1's own logic a check is a
declaration.

A leaked descriptor is a complete escape that needs no syscall the sandbox
denies, because the process already holds the object.

### S-I4 — the sandbox is installed before the runtime creates a thread or runs agent code

Interpreted runtimes need filesystem access to start: Python reads its standard
library and `dlopen`s shared objects, Node resolves its own modules. A sandbox
applied at `exec` therefore cannot be literally deny-all for these runtimes.
The naive resolution — "let the runtime boot, then sandbox" — fails three ways,
and each failure is silent.

**S-I4a — runtime initialization is inside the agent's trust domain.**
"Before agent code" is false wherever module resolution reads from the agent
package. Python executes `.pth` files in `site-packages`, plus
`sitecustomize.py`, `usercustomize.py`, and `PYTHONSTARTUP`. Node honours
`NODE_OPTIONS=--require ./x.js`. Every ELF/Mach-O runtime honours `LD_PRELOAD`,
`LD_AUDIT`, `DYLD_INSERT_LIBRARIES`, `GCONV_PATH`.

The environment passed to an agent is therefore a **closed set defined by the
supervisor**: anything not enumerated is dropped. It is not a manifest-extensible
allowlist with a deny-list overlay, because a deny-list is an enumeration and
this spec claims language-agnosticism by construction — a new runtime would
need a new deny-list entry before it was safe. Grantable names are **enumerated in this spec**, carried in the plan as a
first-class term alongside the base policy (S-I1a), and applied at both the
supervisor's `exec` of the wrapper and the `envp` handed to the agent exec.
Additions require a spec amendment. Defining the set negatively — "containing no
loader or interpreter variable" — would be a category deny-list, the construct
this rule rejects.

A deny-list is retained only as a redundant second check. It must name at least
`LD_*`, `GLIBC_TUNABLES` (the CVE-2023-4911 vector), `DYLD_*`, `PYTHON*`,
`NODE_OPTIONS`, `NODE_PATH`, `ELECTRON_RUN_AS_NODE`, `BASH_ENV`, `ENV`,
`SHELLOPTS`, `PS4`, `RUBYOPT`, `RUBYLIB`, `GEM_HOME`, `GEM_PATH`, `PERL5OPT`,
`PERL5LIB`, `CLASSPATH`, `JAVA_TOOL_OPTIONS`, `_JAVA_OPTIONS`,
`JDK_JAVA_OPTIONS`, `DOTNET_STARTUP_HOOKS`, `CORECLR_PROFILER`, `COMPlus_*`,
`DOTNET_*`, `LUA_PATH`, `LUA_CPATH`, `JULIA_LOAD_PATH`, `R_PROFILE`,
`GCONV_PATH`, and `LOCPATH` — every one of which achieves code execution during
runtime initialization. The list is illustrative of the closed set's necessity,
never a substitute for it. A manifest naming one is rejected at sign
time and again at launch. The shim runs before site and module initialization
(`-S -I` for CPython, no preload for Node), or the runtime image is a
supervisor-owned tree the agent cannot write. Spec 13's Layer 0b is what keeps
install hooks from re-opening this.

**S-I4b — the sandbox must be installed while the process is single-threaded.**
On Linux, `prctl(PR_SET_SECCOMP, ...)` applies to the **calling thread only**;
only `seccomp(SECCOMP_SET_MODE_FILTER, SECCOMP_FILTER_FLAG_TSYNC, ...)`
synchronizes siblings, and TSYNC fails if any sibling cannot be synced.
`landlock_restrict_self()` has **no thread-sync flag at all** — threads created
before the call never receive a domain.

By the time an interpreted runtime has initialized it is multithreaded: Node
starts the libuv threadpool, the JVM and CPython-with-native-extensions
likewise. Any agent code reaching a libuv worker then executes with no filter
and no Landlock domain, while the install reported success.

The shim installs the sandbox before the runtime creates any thread, or the
launch fails. It verifies this by reading `/proc/self/task` and requiring
exactly one thread. Under S-I4d there is no case in which seccomp is
installed after threads exist, and no such case is admissible; TSYNC is retained
only as belt-and-braces on a provably single-threaded wrapper. **A Landlock domain installed after runtime boot on a
multithreaded runtime is not an admissible resolution.**

**S-I4c — nothing acquired before the sandbox may survive it.** `cap_enter()`,
`pledge()`, and `unveil()` do not revoke already-open descriptors — that is the
Capsicum design S-I2 cites approvingly. A single pre-sandbox
`open("/", O_DIRECTORY)` yields whole-filesystem access under Capsicum via
`openat`, permanently. Likewise, seccomp filters, Landlock domains, and pledge
promises are inherited only by processes created *after* installation: a
`fork()` in the pre-shim window produces a permanently unsandboxed sibling
holding the channel.

Before transferring control the shim closes every descriptor except the channel
(`close_range`), and verifies that no child process and no additional thread
was created during initialization. **On any platform whose primitive does not
revoke open descriptors — Capsicum, pledge/unveil — an unsandboxed
initialization window is inadmissible: the runtime is sandboxed at `exec` or
the launch fails.**

Compiled agents (Go, Rust) require none of this and get deny-all at `exec`.

**S-I4d — the shim is supervisor-owned, and the mechanism is a pre-exec
wrapper.** A shim linked by the agent package is inside the agent's trust
domain and may simply decline to call itself — the exact error S-K1 identifies
for the broker. But naming the constraint is not enough: S-I4a forbids
`LD_PRELOAD`/`LD_AUDIT`/`DYLD_INSERT_LIBRARIES`, S-I4d forbids linking, and no
Unix has an exec-time sandbox application — `pledge`, `cap_enter`, `seccomp`,
and `landlock_restrict_self` are all *self*-applied. An implementer facing
three mutually-exclusive constraints picks the convenient escape and rebuilds
the defect.

The mechanism is therefore stated, not left open. The supervisor `exec`s a
**supervisor-owned wrapper**, passing the agent binary as a pre-opened
descriptor. The wrapper, in its own process, in this order:

1. sets `PR_SET_NO_NEW_PRIVS` (aborting on failure, per S-P1),
2. runs `close_range` over the complement of an **exactly enumerated** survivor
   set — stdin, stdout, the fd-2 sink (S-I2), and the agent binary descriptor —
   asserting afterwards that the surviving table is precisely those four. "All
   but the channel" taken literally closes the binary descriptor step 5 needs
   and the fd-2 sink S-I2 forbids leaving closed; the implementer then invents a
   wider retained range or re-opens after the policy is installed, reopening the
   S-I4c property this step exists to enforce. The binary descriptor is
   `O_CLOEXEC` so it does not survive into the agent,
3. installs the base deny policy (S-I1a) while single-threaded (S-I4b),
4. runs the S-P4 self-test,
5. `execveat`s the agent descriptor.

**The wrapper's own mechanism grants the agent `exec`, and this must be
constrained or S-I1 is false.** The wrapper installs the base policy at step 3
and execs at step 5, so the exec syscall must be in the base allowlist — and
seccomp filters are inherited unchanged across `execve`, as the table below
says. The agent therefore holds `execveat` permanently unless something stops
it. For a compiled agent with an empty Landlock ruleset the damage is bounded,
because no path carries EXECUTE. For an **interpreted** agent, which must be
granted read+execute over the supervisor-owned runtime image, it is a full
bypass: re-exec the interpreter with attacker-chosen argv, or any helper binary
in that tree, defeating S-K6's digest-pinned target set. Silently — the plan
reports success.

Either constraint is admissible, and one is required:

- `execveat` is permitted only with argument-matched `AT_EMPTY_PATH` on the
  single pre-opened binary descriptor number, **and**
  `LANDLOCK_ACCESS_FS_EXECUTE` is withheld from every path rule including the
  runtime image; or
- `SECCOMP_FILTER_FLAG_NEW_LISTENER`, with the supervisor permitting exactly
  one exec and denying thereafter.

A base allowlist containing unconstrained `execve`/`execveat` is not an
admissible plan. "Filters survive `execve`" cuts both ways.

OpenBSD is safe here by construction — `pledge` `execpromises` applies the
strict set *after* exec — and FreeBSD is safe because capability mode has no
path-based exec and the agent holds no directory descriptor. **Linux is the
hole, and Linux is Tier A.**

This works because sandbox state survives `execve`:

| Mechanism | Survives `execve`? |
|---|---|
| seccomp filter (with `NO_NEW_PRIVS`) | yes |
| Landlock domain | yes |
| `pledge`/`unveil` (with `execpromises`) | yes |
| Capsicum capability mode | yes — and `execve` **by path** is then unavailable, so descriptor-based exec is mandatory; the descriptor needs `CAP_FEXECVE` via `cap_rights_limit` *before* `cap_enter` |

The exec is issued as `execveat(fd, "", ..., AT_EMPTY_PATH)` on a descriptor
opened `O_RDONLY`, **never** `O_PATH` and never through a `/proc/self/fd`
fallback — glibc's `fexecve` resolves that way, and S-I1 makes `/proc`
unreachable, so the launch would fail opaquely *after* the sandbox is installed
and the convenient fix is to grant `/proc/self`, reopening the introspection
S-I5 depends on being closed. A `/proc`-dependent exec path is inadmissible.

S-K1's same-object rule extends to the agent binary: the wrapper execs only a
descriptor whose digest the supervisor verified against the signed manifest.

"Sandboxed at `exec`" in S-I4c therefore means: **the first agent-supplied
instruction executes with the plan already installed.** That is achievable on
every platform here, including the BSDs where S-I4c forbids an in-process
initialization window.

### S-I5 — the agent never holds channel keys

Secure-channel keys live in the broker, which the supervisor launched. They are
never present in the agent's address space.

That claim is **conditional on principal separation**, and is void without it.
Under a shared UID an agent reaches broker memory via `ptrace(PTRACE_ATTACH)`,
`process_vm_readv`, or `/proc/<pid>/mem`, and can signal the broker, the
supervisor, and sibling agents.

**Three things carry that claim, and none of them requires a privileged
supervisor:**

1. **One broker per agent** (S-K7). A broker holds only the keys of the agent
   it serves, so even a total compromise yields the agent nothing it did not
   already hold. This is what makes the remaining measures defence in depth
   rather than the sole line.
2. **The base filter denies process introspection** (S-I1): `ptrace`,
   `process_vm_readv`, `process_vm_writev`, `kcmp`, with `/proc` and `/sys`
   unreachable. An agent cannot read its broker's memory because the syscalls
   are gone, not because the UID differs.
3. **The sandbox scopes process access on every target platform**, and does so
   unprivileged:

| Platform | How agent-to-broker inspection is denied | Privilege |
|---|---|---|
| Linux | Landlock restricts ptracing outside the domain (ABI v1), and seccomp denies the syscalls outright. **Each agent must call `landlock_restrict_self()` in its own process after fork** — a domain shared across agents does not separate them. At negotiated **ABI 0 the seccomp filter is the sole mechanism, and distinct UIDs become required rather than recommended.** | none |
| OpenBSD | `pledge` lacking `ptrace`, `proc`, and `ps`; procfs has not existed since 5.7 | none |
| FreeBSD | capability mode returns `ECAPMODE` for every global-namespace call; the only process handles are `procdesc` descriptors, and the agent holds none | none |
| Windows | each agent gets its own AppContainer SID, which needs no administrator. **The SID is derived from a name that is the digest of the attested `agent_id`** (`DeriveAppContainerSidFromAppContainerName`; its profile exists only around each process creation, step 8), so two agents never silently share one principal. Agents run as LPAC, or `ALL APPLICATION PACKAGES` (S-1-15-2-1) is explicitly denied on supervisor-owned objects, since every AppContainer token carries it. | none |
| macOS | Seatbelt `(deny mach-priv-task-port)`, `(deny mach-lookup)`, `(deny process-info*)`. `process-info*` alone gates enumeration, **not Mach task-port acquisition, which is the actual memory-read vector.** The broker and supervisor are built with the Hardened Runtime and without `com.apple.security.get-task-allow`; absent that, a same-UID caller can take their task ports regardless of the agent's own profile. | none |

Distinct UIDs on Unix remain **recommended** as defence in depth against a gap
in the base filter — four review rounds established that filters are easy to get
wrong — and where a delegated subuid/subgid range is provisioned at install the
supervisor uses it. Except at Landlock ABI 0 (above), it is not required, its
absence is not a launch failure, and **the supervisor does not run privileged.**

Broker and supervisor suppress core dumps on every platform, not only Linux:
`PR_SET_DUMPABLE=0` on Linux, `PT_DENY_ATTACH` or the Hardened Runtime on macOS,
and a restrictive process DACL on Windows. A core dump is a key-disclosure path
and two of the five platforms had no rule. Broker and supervisor set
`PR_SET_DUMPABLE=0`. `ptrace`, `process_vm_readv`, `process_vm_writev`, and
`kill` are denied in every agent filter (S-I1), and `/proc` and `/sys` are
unreachable in the agent's domain. S-I5's confidentiality claim is not restated
anywhere without these preconditions.

### S-I6 — capabilities are brokered by default; direct grants are opt-in and bounded

A declared capability defaults to **brokered**: denied at the OS level,
available only by asking. (`rand`, `time` and `thread` are the recorded
exception: they are **ambient**, S-P1a.) A capability may be promoted to a **direct grant**
only where the OS can enforce it narrowly and a measurement justifies it —
brokering per-read over a large data directory is the motivating case.

**Never grantable, direct or brokered, for read *or* write:** any `fs:*` whose
target intersects the runtime image, the wrapper binary, the shim, the broker
binary, the supervisor binary, the agent package directory, the manifest, the
**vault backing store and its directory**, the **audit log and its directory**,
the **sandbox plan and policy files**, or the **principal or subuid mapping, where one exists**.

The vault and audit entries are not optional extras. VLT06's per-secret
`allowed_agents` is enforced by the vault, not by the filesystem, so reading the
backing store directly reads every secret regardless of policy — and under
brokering it is the *authority-bearing broker* that performs the read.
Writing the audit log destroys the record S-P4 and S-I5 depend on. **A
policy-mediated resource is never reachable as a raw path**: the vault is
reachable only through the vault capability. A manifest declaring one is rejected at sign time
and again at launch.

This is a bar on the *capability*, not on promotion, and the distinction is the
whole point. Barring these from promotion alone would pin them to **brokered** —
and brokered means the authority-bearing broker performs the write on the
agent's behalf. The agent asks the broker to rewrite the shim, the broker
consults the signed manifest, sees the capability declared, and complies. The
harm S-I4 exists to prevent is target-dependent and mechanism-independent, so
the bar must be too.

**Never eligible for promotion to direct:** any `ffi:*` and any `proc:exec`
(see S-K6, which governs what brokering them may mean). Promotion requires an
OS-level target-exact grant; wildcard targets are never promotable.

**Overlapping *writable* direct grants across agents are recorded and reviewed
as an inter-agent channel.** Two agents granted the same writable directory have
a fully sanctioned, unmediated bidirectional path, including `flock`-based
signalling. That is a manifest-review gap rather than an OS defect, and it is
exactly what S-I7's narrower wording is meant to keep reviewers looking for.

Per-agent memory bounds are set pre-exec with `RLIMIT_AS`/`RLIMIT_DATA`, which
needs no privilege. cgroup delegation would be stronger but sits in the
privileged row, and the Capacity section names memory as the first thing that
fails — without a bound an agent can drive the broker into the OOM killer.

Every promotion is recorded in the manifest and visible in review. The default
direction matters: brokered-by-default fails closed, and a direct-by-default
system silently grants whatever the OS happened to allow.

### S-I7 — there is no agent-to-agent surface to isolate

This rule states a property of the paradigm, not a mediation requirement.

**In V1, agents do not know about other agents.** An agent reaches anything
outside itself through its secure channel to the supervisor, and nothing else.

The rule is stated as a property of the agent's *view*, because that is what can
be checked:

> **The agent's view contains no agent identity — not a peer's, not its own —
> and the agent cannot supply one.** An agent addresses a `channel_id`, never an
> agent. Routing is the supervisor's concern, expressed in `D18P`
> `ChannelDefinition` records the agent never sees.

**Conformance.** A V1 agent-facing tool, wire field, or host import that carries
or accepts an agent identity is non-conforming.

The Level 4 transport already conforms: `chief-agent-stdio-v1`'s `AgentInput`
carries `channel_id`, `message_id`, `sequence`, `timestamp_ns`, `content_type`,
and `payload_b64` — no agent identity
(`chief-of-staff-agent-stdio-protocol/src/lib.rs`). `D18P`'s `originator
.agent_id` and 1..1024 `receivers[].agent_id` are the **supervisor's** wiring
view and are correctly absent from the agent's.

Two surfaces do **not** conform and are not exposed to agents in V1:

| Surface | Where | V1 status |
|---|---|---|
| `agent.spawn`, `agent.send`, `agent.await` | `D18D` §delegation | not exposed in V1 — each names a peer |
| `vault.request_direct`'s caller-supplied `consumer_agent_id` | `D18-chief-of-staff.md:1996` | not agent-supplied in V1 |

The vault is already sound underneath: it authorizes on the **attested**
`requesting_agent_id` (`chief-of-staff-vault-runtime/src/lib.rs:331`), never on
the asserted field, and `D18D` already calls a binding that treats
`consumer_agent_id` as proof of authorization non-conforming. V1 removes the
field from the agent's reach rather than relying on that discipline.

The OS-level discovery path is closed by S-I1 rather than by principal
separation: `/proc` and `/sys` are unreachable, and the process, IPC and
message-queue interfaces are denied. An agent cannot enumerate a sibling it was
never told about, because the interfaces that would enumerate it are gone.

**The mechanism is S-P1's strict allowlist, not S-I1's enumeration.** S-I1 lists
denied classes so a review can check them; the allowlist is what actually holds,
and anything not allowlisted is denied whether or not it appears in that list.

Earlier drafts of this rule required distinct OS principals as *the* enforcement
mechanism for mutual isolation. That imported a generic multi-tenant threat
model in which mutually distrusting workloads share a namespace and must be kept
apart. This design has no such namespace. Principal separation remains
**recommended defence in depth** (S-I5), not the mechanism, and its absence is
not a launch failure.

Where an OS supplies per-agent principals for free it is still used: an
AppContainer SID needs no administrator, so each Windows agent gets its own,
derived from its `agent_id`, and never shared (step 8).

#### The checkable half is key NAMES, and that is accepted

The clause *the agent cannot supply one* is enforced by walking schemas and
values for keys that name an agent — `tools_naming_another_agent` over declared
positions, `reject_agent_identity_keys` and `reject_declared_identity_keys` over
undescribed ones. All three match key **names**. None inspects a value, so
`{"arguments": "agent:peer-7"}` passes every check.

**Declared names are ASCII (P1.16).** Matching by name is only as good as the
name. A schema property `аgent_id`, with a Cyrillic `а`, normalizes to a string
the vocabulary has never seen. It would register on an agent surface, and
because its position is declared, the value walk would never look at it.

So two gates apply:

1. **Validation.** `ToolDefinition::validate` refuses any schema property or
   `required` name that is not ASCII. Every registration path validates.
2. **The agent-surface walk.** `tools_naming_another_agent` treats a
   non-ASCII declared name as naming an agent. It does not rely on the first
   gate having run.

Both gates use the same predicate as the undescribed-position walk: anything
non-ASCII. No shipped definition uses a non-ASCII key.

Matching names but not values is an accepted risk, not an oversight, on two
measurements.

**There are no instances.** Every agent identity that enters from caller-supplied
data is read from a field addressed **by name**, across every
`chief-of-staff-*` crate:

- `chief-of-staff-smart-home-tools` — nine reads, all
  `optional_string(arguments, …)` keyed on `principal_id`, `requested_by` or
  `agent_id`.
- `chief-of-staff-vault-dispatch` — `field(arguments, "consumer_agent_id")`.
- `chief-of-staff-daemon-api` — `field(params, "agent_id")`, on the control
  plane rather than a model-facing surface.

Searching the complement finds nothing: there is no `AgentId::trusted(...)`
anywhere that takes a bare value rather than a keyed lookup. The only other
construction is `principal_for_context`, which takes the **caller's own**
identity from `ToolExecutionContext.agent_id` — injected by the runtime, never
agent-supplied.

So no handler reads a positional string and treats it as a principal, and the
key-name walkers are co-extensive with the actual surface. The measurement to
repeat is the complement, not the list: a site that read an identity
positionally would appear as an `AgentId` construction whose argument is not a
key lookup.

**And the control is not specifiable.** `AgentId` is generated by
`smart-home-core`'s `id_type!` macro, which validates only that the string is
non-empty. Eleven sibling types come from the same macro — `IntegrationId`,
`BridgeId`, `DeviceId`, `EntityId`, `SceneId`, `CapabilityId`, `CommandId`,
`EventId`, `CorrelationId`, `VaultRef`, `CapabilityGrantId`. An agent id is
therefore *structurally indistinguishable* from a device id or a correlation id.
A value-level predicate would have to flag all twelve kinds or none, which means
flagging most strings the catalog returns.

Closing this would require giving agent identities a reserved syntax the type
system does not have. That is a change to the identity model, not to the
checker, and it is out of scope for V1 — recorded here so the boundary is a
decision with evidence rather than a gap someone re-derives.

### S-I8 — an optional in-runtime layer, which may only ever subtract

Where a language runtime has its own capability enforcement, an agent may be
launched under it **in addition to** the OS sandbox. Compromising the agent then
takes two independent steps instead of one.

Three rules keep this defence in depth rather than defence instead of:

1. **It is derived from the same signed manifest.** Two capability sources that
   can disagree is a worse position than one. `chief-of-staff-skill-parser`
   already does this — `deno_permissions()` lowers the same
   `Capability{category, action, ...}` values into `--allow-read`,
   `--allow-net`, `--allow-run`, `--allow-ffi`.
2. **It may only subtract.** The in-runtime layer is never wider than the OS
   plan, and its presence **never** justifies relaxing the OS plan. A Deno agent
   does not get a looser Layer 7 because Deno is watching. That inversion is how
   defence in depth becomes a single point of failure wearing two names.
3. **It is not a boundary under S-B1.** It is enforced by code sharing an
   address space with the code it constrains. Deno's is strong — V8 isolates JS
   from the host and `--deny-ffi` closes the obvious escape — but strong is not
   the same as being the thing the design rests on.

**Availability is poor outside JavaScript, and the industry is moving away from
in-process sandboxing rather than toward it.** This is recorded so nobody plans
around a facility that no longer exists:

| Runtime | In-runtime enforcement | Status |
|---|---|---|
| **Deno** | `--deny-net`, `--deny-read`, `--deny-write`, `--deny-env`, `--deny-sys`, `--deny-run`, `--deny-ffi` | Supported, first-class. Already used here. |
| **Node.js** | `--permission` with `--allow-fs-read`, `--allow-child-process` | Real, but young (experimental in v20) and has had bypasses. Usable with the caveat recorded. |
| **Lua** | restricted environments | Supported; sandboxing is a design goal of the language. |
| **wasm / WASI** | capability-based by construction | Supported, and the only **language-agnostic** option here — see below. |
| **Java / JVM** | `SecurityManager` | **Gone.** Deprecated for removal by JEP 411, permanently disabled by JEP 486. No replacement is planned. |
| **.NET** | Code Access Security | **Removed** in .NET Core. |
| **Ruby** | `$SAFE` taint mode | **Removed** in Ruby 3.0 (deprecated 2.7). Nothing replaces it. |
| **Python** | none | `rexec`/`Bastion` were withdrawn in 2003 as unfixable. PEP 578 audit hooks are *observability*, not enforcement, and native extensions bypass them. RestrictedPython is a subset compiler its own authors decline to call a security boundary. |
| **Go, Rust** | none | Compiled; no runtime to enforce anything. |

So for the two languages most likely to be asked for after JavaScript — Python
and Ruby — **there is no inner layer to add, and there will not be one.** Their
agents run with Layer 7 alone, which is precisely why Layer 7 had to be the
boundary and not this.

### S-I8a — wasm is the intended destination; the table above is transitional

The per-runtime patchwork is a transitional state, not the target. The target is
that **agents are wasm modules and nothing else.** This repo is already building
toward it: W01 specifies a full WASM 1.0 runtime (~182 instructions, pluggable
host interface), W02 specifies the complete `wasi_snapshot_preview1` ABI, and
`wasm-runtime` implementations exist in Go, Python, Dart, Perl, and TypeScript.
The runtimes currently ship minimal WASI stubs, so the destination is real but
not yet reachable.

Recording it here because it changes what the layers are *for*, and an
implementer should know which way this is heading:

**Today** — Layer 7 contains the agent, because the agent is a native process
that can attempt syscalls. S-I8's inner layer is a bonus available only to
JavaScript.

**In the wasm end state** — the agent has **no syscalls at all**. A wasm module
can only call the host functions it was given, so capability enforcement moves
into the host interface and becomes total by construction rather than by
enumeration. Layer 7 does not go away: it contains the **engine**, which is
itself attack surface (wasm engines have had escape CVEs). Its role changes from
*the* boundary to the containment around a boundary that now holds by
construction.

Two consequences worth fixing now, while the choice is still cheap:

1. **An agent module must not be given `wasi_snapshot_preview1`'s file and
   socket surface.** WASI is a *syscall* interface; handing an agent
   `path_open` and `sock_connect` rebuilds the entire problem inside the
   sandbox, with a less mature enforcement layer. What agents get is the
   **broker's capability interface as the host imports** — S-K5's rules apply
   unchanged, because the broker is still the thing on the other side. WASI's
   value here is its module-isolation model, not its syscall surface.
2. **The invariants in this spec are runtime-independent, and were written to
   survive this transition.** S-B1, S-I1a, S-I2, S-I6, S-K6, S-K2 and S-P3 hold
   whether the agent is a native process or a module; only the mechanism moves.
   That is the payoff of separating them (see Normative Status).

The cost of the end state is a compilation constraint on agent authors, which
cuts against "any language you like" — though less each year, and it buys Python
and Ruby the isolation they can never get natively.

---

## Broker rules

### S-K1 — the supervisor launches the broker, and verifies the object it executes

If the agent package ships the broker and the agent starts it, the broker is
inside the agent's trust domain and mediates nothing.

Verifying a path and then `exec`ing that path is a TOCTOU: anything that can
replace the file between the two wins. Digest verification and execution
reference the **same object** — open the file, hash the descriptor, `fexecve`
that descriptor; on Windows, verify and launch from the already-open handle.
All executables are invoked by absolute path with no `PATH` resolution.

### S-K2 — identity is bound at launch and never asserted by the agent

The broker is told which `agent_id` it speaks for, by the supervisor that
already holds the attested value. No field on the wire carries an identity the
agent supplies.

This preserves the existing attestation chain — signed manifest
`manifest.agent` to `HostName` to `HostRegistration` to `agent_id` — which is
what makes the vault's per-secret `allowed_agents` meaningful. An agent
permitted to state its own identity makes every per-secret policy in VLT06
worthless.

### S-K3 — the broker enforces the manifest; the SDK does not

The broker re-validates every request against the signed manifest. The
generated SDK is the manifest's ergonomic projection: typed, attenuated,
pleasant. When the two disagree, the broker wins and the request is refused.

A generated SDK is still worth building — it makes the sanctioned path the
obvious one and gives compile-time feedback — but it is on the declaration side
of S-B1.

### S-K4 — the transport is language-neutral

`chief-agent-stdio-v1` (D18, Level 4) requires only stdin, stdout, JSON, and
base64. Every language can speak it with no SDK, no FFI, and no runtime
dependency. The generated SDK layers over this protocol; it does not replace
it.

### S-K5 — the broker treats every field of every request as hostile

The broker acts on agent-supplied arguments. It is
the confused deputy in this design and is reviewed as one.

- **Path arguments** are resolved beneath a pre-opened root descriptor, by the
  platform's own primitive. A validated path is never re-resolved from a string
  afterwards. `openat2` is Linux-only and this spec implements BSD first, so the
  rule is stated per platform rather than left to the implementer — the default
  reach is `realpath()` + `open()`, which is a TOCTOU on a authority-bearing
  process taking agent-supplied paths, i.e. the confused deputy S-K5 exists to
  prevent, and it fails silently.

  | Platform | Primitive |
  |---|---|
  | Linux ≥ 5.6 | `openat2` with `RESOLVE_BENEATH \| RESOLVE_NO_SYMLINKS \| RESOLVE_NO_MAGICLINKS` |
  | FreeBSD ≥ 13 | `O_RESOLVE_BENEATH`, or capability-mode `openat` from a rights-limited directory descriptor |
  | OpenBSD | `unveil`-confined `openat` with `O_NOFOLLOW` on every component |
  | macOS ≥ 12 | `openat` with `O_NOFOLLOW_ANY` |
  | Windows | `FILE_FLAG_OPEN_REPARSE_POINT` plus a normalized-prefix check |

  Absence of a beneath-resolution primitive is a launch failure under S-P3, not
  a soft fallback.
- **Requests are length-bounded and rate-limited**, per agent.
- **Parsing is total.** Agent-supplied JSON and base64 are decoded by a parser
  that cannot be driven to unbounded allocation or recursion.
- **The broker never returns a descriptor to the agent** over `SCM_RIGHTS`
  unless that grant is itself a declared direct capability — and the descriptor
  is attenuated before transfer. Passed descriptors are **regular files only,
  never directories**: a directory descriptor hands over the whole subtree via
  `openat`, permanently, and invisibly to Landlock, which mediates path
  resolution rather than held descriptors. Under Capsicum that is exactly the
  whole-filesystem escalation S-I4c warns about, reintroduced through the
  sanctioned path. Descriptors carry the exact rights the capability names and
  no more, never execute rights, and are `cap_rights_limit`ed before transfer
  on FreeBSD.
- **The broker's pre-opened roots are supervisor-chosen** and are proven
  disjoint from S-I6's never-grantable set at broker start, before any request
  is served. A root that *is* the agent package directory makes beneath-resolution
  vacuous.

### S-K6 — a brokered request may never yield authority the agent could not hold directly

This is the invariant that makes brokering safe, and it does not hold by
construction. S-I6 brokers by default; barring a class from *direct* grant
therefore pins it to *brokered*, where the operation is performed by the one
process holding the channel keys (S-I5), the vault path, and — if the broker is
per-supervisor — every other agent's channel. For two capability classes that
inverts the boundary completely.

**`ffi:*` and every `dlopen`-shaped capability are `Unsupported` by default and
are never executed in the broker's address space, under any circumstances.**
Calling an agent-chosen native function with agent-chosen arguments inside a
process holding authority the agent does not is a complete Layer 7 defeat reachable through a
declared, reviewed, hardware-key-approved capability. There is no supported path for it in this spec.

That is stated flatly because the obvious escape hatch is unsatisfiable by
construction: a helper that performs the call must hold `dlopen` plus
read+execute on the target library — authority the requesting agent cannot hold,
since `ffi:*` is never direct. A rule permitting such a helper would contradict
this rule's own title. Enabling `ffi:*` requires a named amendment to this
document, not an implementer's judgement.

**Brokered `proc:exec` spawns only through the same `spawn_verified` path used
for agents**: supervisor-owned wrapper, and targets restricted to a
manifest-declared digest-pinned set. Never `PATH`-resolved.

The child receives **its own sandbox plan, computed as a subset of the
requesting agent's**, and inherits none of the broker's descriptors (S-I3) and
none of its plan. Stating this as "runs under the agent's principal, not the
broker's" would be vacuous wherever the two share a UID, which S-I5 now permits.

**The broker never execs.** A brokered exec is a *request to the supervisor*,
which performs `spawn_verified`; the broker's own plan therefore contains no
exec authority at all. Without this the broker needs exec to satisfy S-K6, and
S-K7's containment becomes unsatisfiable.

**"A plan that is a subset of the requester's" is a computed predicate, not a
adjective.** Plans are per-platform and heterogeneous, so the comparison is
defined per platform — seccomp allowlist subset; Landlock rights subset over
identical path sets; `pledge` promise-set subset; AppContainer capability-SID
subset — evaluated at helper launch. If it cannot be decided, the launch fails
under S-P3. Left undefined, an implementer compares declared capability *lists*
rather than lowered plans, or reuses "the same plan plus what the helper needs",
and either reintroduces the inversion this rule closes.

### S-K7 — the broker is itself contained

S-I3's descriptor discipline applies to **every** supervisor-launched process,
the broker included: it does not inherit the supervisor's descriptor table —
vault handles, audit-log descriptors, other agents' channels.

The broker runs under its own sandbox plan, holding **its own minimum — the
channel keys, its audit descriptor, its pre-opened roots — plus the union of its
agents' declared capabilities, and nothing else**, enumerated in the plan as a
first-class term. Stating the bound as "no more than its agents declare" alone
is unsatisfiable, since no agent declares the channel keys; an unsatisfiable
bound gets ignored.

Whether there is one broker per agent or one per supervisor is therefore a
**blast-radius** decision before it is a capacity one: it determines whether an
S-K5 parsing defect compromises one agent or all of them. **The broker is one process per agent.** This is normative, because S-I5 cites
it as the pillar that demotes principal separation to defence in depth, and a
pillar may not rest on something this spec declines to decide.

A per-supervisor broker multiplexing many agents through one process is
inadmissible: it would hold every agent's channel keys, so an S-K5 parsing
defect becomes a cross-agent compromise. Compartmenting it "per agent" inside
one address space — separate structs, or a thread each — satisfies the words and
is not a boundary; that is the S-B1 error this spec exists to prevent.

---

## Platform rules

### S-P1 — every capability maps to a primitive with an honest coverage label

`capability-os-sandbox` lowers manifests into per-platform plans labelled
`direct`, `brokered`, `launch_time`, `ambient`, or `unsupported`. (`advisory`
exists to be refused: S-P2.) Those labels are load-bearing and are never
rounded up.

| Label | What it claims |
|---|---|
| `direct` | a kernel primitive names the exact declared target |
| `brokered` | the base denies the operation; a broker performs it after checking the manifest |
| `launch_time` | the boundary is set when the process is spawned |
| `ambient` | **no claim**: the base sandbox grants it to every agent, declared or not (S-P1a) |
| `unsupported` | the platform cannot enforce it; the launch fails (S-P3) |

| Platform | Primitives | Privilege | Floor |
|---|---|---|---|
| **OpenBSD** | `pledge`, `unveil`, `fd_inheritance` | none | 5.9 / 6.4 |
| **FreeBSD** | Capsicum `capability_mode`, `cap_rights`, `fd_rights`; jail `rctl`, `vnet_firewall` | none | **11+** |
| **Linux** | `seccomp` (process, brokered resolver; clock, entropy and threads are ambient, S-P1a), `landlock.path_beneath`, `fd_table` | none | 3.5 seccomp; Landlock ABI-negotiated |
| **Linux, privileged mode only** | `mount_namespace`, `cgroup_bpf.sock_addr` | `CAP_BPF`/`CAP_NET_ADMIN`, cgroup delegation | — |
| **macOS** | `seatbelt.profile`, `posix_spawn.file_actions`, env allowlist | none | 10.5+ |
| **Windows** | AppContainer ACL and network capability, `restricted_token`, `job_object`, `process_mitigation.dll_policy`, `handle_inheritance` | none for AppContainer | 8+ |

The table lists the primitives each platform **has**, not the labels the
lowering uses. Since P2.1, `direct` is used only for exact-path filesystem
rules (`landlock.path_beneath`, Seatbelt literals, AppContainer ACLs,
`cap_rights`, `unveil`). Every network and process grant is brokered. `ffi`
is unsupported on every platform. No lowering uses the privileged Linux row.
A measured promotion to `direct` under S-I6 may use the other primitives
later, subject to the conditions below.

**Required seccomp filter shape.** "Deny `socket`" is not a filter design.

1. Every filter begins with an `arch` equality test against the single
   permitted ABI and kills on mismatch. Without it the filter is bypassable via
   the i386 compat ABI or x32, where syscall numbers differ.
2. **`io_uring_setup`, `io_uring_enter`, and `io_uring_register` are denied
   unconditionally.** seccomp filters syscall *entry*; io_uring submits
   `IORING_OP_SOCKET`, `IORING_OP_CONNECT`, `IORING_OP_OPENAT` to kernel-side
   workers that never pass through the filter. A filter permitting io_uring is
   not a boundary. Landlock does not cover the gap: it has no network rules
   below ABI v4 (6.7), which S-P1's own version analysis excludes.
3. Multiplexers are denied alongside their unmultiplexed forms — `socketcall`
   reaches `socket`/`connect`/`bind` on 32-bit ABIs.
4. `PR_SET_NO_NEW_PRIVS` is set before any sandbox install; its failure aborts
   the launch. Without it `seccomp(SET_MODE_FILTER)` and
   `landlock_restrict_self()` both fail unprivileged, and it is the only thing
   that neutralizes setuid binaries.
5. Filters are a deny-by-default **allowlist** of syscall numbers, never a
   denylist.

**Landlock is ABI-negotiated, not version-assumed.** The running ABI comes from
`landlock_create_ruleset(NULL, 0, LANDLOCK_CREATE_RULESET_VERSION)`.

| Right | ABI | Kernel |
|---|---|---|
| `FS_REFER` | v2 | 5.19 |
| `FS_TRUNCATE` | v3 | **6.2** |
| network TCP bind/connect | v4 | 6.7 |
| `FS_IOCTL_DEV` | v5 | 6.10 |
| `SCOPE_SIGNAL`, `SCOPE_ABSTRACT_UNIX_SOCKET` | v6 | 6.12 |

Debian 12 ships 6.1 and RHEL 9 ships 5.14, so on both **`truncate(2)` is
unmediated by Landlock**: a grant described as read-only does not stop the
agent truncating any file DAC permits, including vault and audit files. Rights
unavailable at the running ABI are never silently dropped — the kernel's
`best_effort` idiom is forbidden here by S-P3. The capability is downgraded to
brokered, or the launch fails. **No filesystem capability may be granted
`direct` below ABI v3.**

**Network denial is seccomp's job**, not Landlock's, given those floors.

**A direct `net:*` grant reopens the abstract unix namespace below Landlock ABI
v6 (6.12).** Landlock v4 network rules mediate TCP bind/connect only. Once
`socket`/`bind`/`connect` are allowlisted for a direct grant, two agents on a
6.7-6.11 kernel can bind and connect abstract-namespace unix sockets to each
other with no mediation at all — exchanging bytes, `SCM_CREDENTIALS`, and
`SCM_RIGHTS` descriptors, which is an S-I3-class escape. Abstract sockets carry
no filesystem path and no DAC check, so **distinct UIDs would not stop this
either**; only a network namespace or Landlock v6 does, and namespaces are
excluded from the required path. Below ABI v6, a direct network grant therefore
requires AF_UNIX to be separately denied by argument-filtered seccomp, or the
capability stays brokered.

**Unprivileged user namespaces are restricted by default** on Ubuntu 23.10+ via
AppArmor and historically on Debian. Nothing in the required path depends on
namespaces.

**The "Privilege: none" column is now true of the whole required path**,
including principal handling — see S-I5. An earlier draft required a privileged
supervisor for per-agent UID allocation and contradicted this column; that
requirement is withdrawn.

**macOS `sandbox_init` is formally deprecated** (since 10.8) and remains what
production browsers use. There is no supported alternative for spawning
sandboxed children; this is accepted with the deprecation recorded.

**Every sandbox-install call site checks its return value and aborts the launch
on failure.** `ENOSYS` from `cap_enter` on a kernel without `options
CAPABILITIES`, `EOPNOTSUPP` from `landlock_create_ruleset`, and `EINVAL` from
`seccomp` are launch failures under S-P3, never warnings. An unchecked return
leaves the process entirely unsandboxed while the plan reports success.

### S-P1a — randomness, the clock and threads are ambient in the base sandbox

**Recorded exception (#22161, #22549).** `rand:read`, `time:read`,
`time:sleep`, `thread:spawn` and `thread:message` are not enforced per
capability. They are lowered to `ambient` on every platform, Portable
included, under the primitives `<os>.base.ambient_entropy`,
`<os>.base.ambient_clock` and `<os>.base.ambient_threads`. Every agent has
them, with or without the capability:

| Platform | What the base grants every agent |
|---|---|
| Linux | seccomp allows `getrandom`, `clock_gettime`, `clock_getres`, `gettimeofday`, `nanosleep`, `clock_nanosleep`, `clone` with `CLONE_THREAD` and no `CLONE_NEW*` bit, and `futex` (`clone3` answers `ENOSYS`, so libc falls back to `clone`); Landlock grants read of `/dev/urandom` |
| macOS | Seatbelt allows reading `/dev/urandom` and `/dev/random`; it does not mediate the clock, `getentropy` or thread creation |
| Windows, FreeBSD, OpenBSD | AppContainer (and a job that limits processes, not threads), Capsicum capability mode and `pledge("stdio")` all leave randomness, the clock and threads available |

An earlier draft of the lowering labelled these `brokered` ("the broker serves
entropy", "the broker answers them"). That was false: no applier denied them,
so no broker was ever in the path.

**Why they stay granted.**

- Rust std, libc and the dynamic loader call `getrandom` at start and at
  run time (hash map seeds, allocator hardening). A program without it does
  not run.
- The same is true of the clock. On Linux most clock reads are answered by
  the vDSO with no syscall at all, so a seccomp filter cannot see them, and
  CPU instructions such as `rdtsc` and `rdrand` are outside any syscall
  filter.

- Rust std and most language runtimes create threads, so withholding thread
  creation from agents that declare none is not practical. No primitive could
  scope a thread to a declared role either: a role is a name inside the
  agent's own address space.

Threads were first lowered to `unsupported`. Since the Linux base allowed
`clone(CLONE_THREAD)` to every agent regardless, that refused only the
manifest that *declared* a thread role, and left one that declared none no
more confined (#22549).

**What the label means.** A manifest that declares `rand:read`, `time:*` or
`thread:*` is accurate, and it launches: `launch_preconditions` accepts an `ambient`
rule. The rule restricts nothing and grants nothing the agent did not already
have. A summary counts it in `ambient_rules`, never as brokered or native
enforcement.

**The D21 consequence.** D21 gives `rand`, `time` and `thread` capabilities so that a
simulated host can control every source of nondeterminism. The kernel sandbox
does not deliver that. **The absence of a `rand`, `time` or `thread`
capability does not make an agent deterministic, replayable or
single-threaded**, and no consumer may infer it from
a manifest or from a sandbox plan. If determinism is ever required it needs a
separate mechanism: for example, code reaching clocks and entropy only through
its generated capability interface, with brokered implementations behind it
(#22142), backed by build-time checks against direct use.

`ambient` here describes the D18S agent sandbox only. A stricter boundary may
still enforce one of these classes: the VER08b runtime gate denies `clone`
unless a thread role is declared and its caller accepts the coarse mapping.

**The rule that keeps this honest.** A capability class other than `fs` may be
labelled `brokered` only if the base filter gives every agent no syscall and no
file path that performs it. `fs` is the exception: the base already lets every
agent read the runtime library trees and a few fixed device files
(`LIBRARY_DIRECTORIES` and `BASE_FILES` on Linux), so an `fs:read` grant inside
those paths adds nothing beyond the base. On Linux and macOS a test pins the
base grants to the classes labelled `ambient` (Linux: entropy, clock and
threads, by running the seccomp program; macOS: by reading the profile). For
Windows, FreeBSD and OpenBSD a test pins the modelled `BasePolicy` primitive
list and the labels, and on Windows that the applier accepts an ambient rule;
none of those tests observes what the OS itself permits.

### S-P2 — advisory coverage is not a grant

`Advisory` may not appear in an accepted plan. Lowering that would yield
`Advisory` yields `Brokered` instead, or `Unsupported`, which is a launch
failure. `advisory` describes a primitive that narrows a class of behavior
without constraining the exact target: a useful defence, not an enforcement
claim.

Before P2.1 the lowering violated this:
- `lower_openbsd` mapped `Category::Net` and `Category::Proc` to
  `pledge`/`Advisory`;
- `lower_linux` emitted `Advisory` for wildcard `fs` and for `time`.

OpenBSD is implemented first in the build order and was where the lowering
was most advisory, so this rule had to hold before step 3. P2.1 removed every
such lowering (build step 1).

### S-P3 — a platform may not silently degrade

If a target platform cannot enforce a declared capability at the level the
manifest requires, the launch fails loudly. It does not proceed with weaker
enforcement. A sandbox that quietly becomes advisory is worse than no sandbox,
because the deployment believes it is contained.

`SandboxCoverage` gains an `Unsupported` variant so this is representable in
the model rather than by convention, and `summary().advisory_rules == 0` is a
launch precondition.

### S-P4 — enforcement is confirmed before agent code runs

S-P3 requires loud failure when a platform *cannot* enforce. This rule requires
positive confirmation that enforcement *is* live, because the failures in
S-I1a, S-I4b, and S-P1's return-value checks are otherwise silent.

The base filter's default action is `SECCOMP_RET_KILL_PROCESS` (S-P1 item 5).
A self-test that probed such a syscall would die rather than report, so the
launch-time and CI halves are separated rather than conflated:

- **At launch**, the wrapper probes only a narrow set of classes deliberately
  mapped to `SECCOMP_RET_ERRNO` and named in the plan, and requires the
  expected errno. Any success aborts the launch. **Each probe class is chosen so
  that its outcome *without* the sandbox is success** — verified in the Layer 6
  harness — and the filter-mapped errno is distinct from the ambient one, so the
  probe distinguishes enforcement from an ambient DAC denial. A probe that would
  return `EPERM` anyway under the agent's unprivileged UID passes identically
  whether or not the filter installed, which is the exact failure S-P4 exists to
  catch.
- **In CI**, the full-coverage negative test runs in the Layer 6 harness, where
  dynamic verification already lives and a killed process is an expected
  outcome.

Demoting every denied syscall to `RET_ERRNO` so a single probe can cover
everything is not admissible: it loses the crash signal, lets an attacker
enumerate the filter at leisure, and is dangerous wherever a caller ignores a
return value. Forking a probe child is likewise barred by S-I4c.

The audit record states which classes were verified at launch and which only in
CI, so it does not overclaim.

---

## Capacity

The sandbox is not the scaling constraint, and design effort should not be
spent as though it were.

**Steady state.** seccomp runs a cBPF filter per syscall — order 100-300ns with
a well-structured filter, roughly 1-3% on syscall-heavy workloads and
unmeasurable on compute. Landlock hooks path operations only, not every
syscall. AppContainer resolves to token checks the OS already performs. This
design's agents are close to the best case: an agent whose only egress is one
channel makes almost no syscalls.

**Spawn cost.** Linux seccomp plus Landlock is sub-millisecond. macOS
`sandbox_init` compiles a profile, single-digit milliseconds. Windows
AppContainer is tens of milliseconds and is the expensive one — and per S-I7
that cost is paid per agent, because profiles are not shared. Against a
30-300ms language-runtime boot it remains noise.

**What actually limits fan-out**, in order:

1. **Memory.** At 300 agents: Python around 40MB each (~12GB), Node around
   55MB (~16GB), Go or Rust around 8MB (~2.4GB). Language choice is a ~5x
   scaling lever and dominates every sandbox decision.
2. **Descriptors in the supervisor.** Three per agent; 300 agents is ~900
   against a soft `RLIMIT_NOFILE` still commonly 1024. This fails before
   anything else and looks like an unexplained spawn error.
3. **Supervisor I/O model.** `chief-of-staff-process-supervisor` is
   thread-per-child with blocking reads. Threads blocked on `read` are not
   runnable and Rust's 2MiB default stack is virtual, so several hundred agents
   cost single-digit MB resident. Adequate to the low hundreds; revisit past
   ~1000.

**One non-obvious cost.** Installing a seccomp filter causes many kernels to
apply speculative-store-bypass mitigation to the process
(`spec_store_bypass_disable=seccomp`), which can cost several percent. It is
tunable per-process via `prctl(PR_SET_SPECULATION_CTRL)`, **but on a host whose
purpose is running mutually distrusting agents, disabling Spectre-v4 mitigation
to recover a few percent is a bad trade.** SSBD is relaxed only for an agent
tier explicitly marked trusted, never for an agent running third-party code,
and the relaxation is recorded in the manifest and visible in review.

---

## What this spec does not decide

- **Which capabilities earn direct grants.** S-I6 sets the default, bars a
  class outright, and requires a measurement; it pre-approves nothing.
- **The sign-time analyzer for languages other than Go.** S-B2 requires
  confidence be stated per language. It does not specify the analyzers.
(Broker topology was listed here as undecided. It is decided: **one broker per
agent**, normatively, in S-K7 — S-I5 rests on it.)
(`DENO_FLAGS` was listed here as undecided. It is decided: **retained**, as the
Deno case of S-I8. Deleting a working in-process layer once the OS layer lands
is a net reduction, not a cleanup.)

Decided, and recorded here because earlier drafts left it open: the launcher
shim is **supervisor-owned and injected** (S-I4d), never a library the agent
package links.

---

## Build order

Tier A covers realistic deployment. Tier B is small and validates the model
before the expensive platform is attempted.

**Tier B first, deliberately.** OpenBSD `pledge`/`unveil` and FreeBSD Capsicum
are the two platforms where "only the descriptor you were given" is enforced
natively and in a few lines. Getting them working proves the shape of S-I1
through S-I3 before two weeks are spent on Windows.

1. **Base-deny plan model** (S-I1a, S-P2, S-P3): add the unconditional base
   policy term and the `Unsupported` coverage variant; assert no `Advisory`
   rule survives lowering. Platform independent, and every later step is
   unsound without it.
   **Status (P2.1):** done in `capability-os-sandbox`.
   - `SandboxPlan.base` is a `BasePolicy` built from the OS alone. It lists
     the primitives the deny-all base installs, and records
     `principal_model` and `broker_topology`.
   - `SandboxCoverage::Unsupported` exists.
   - No lowering produces `Advisory` any more, and no lowering rounds up to
     `Direct`. `Direct` is kept for a kernel primitive that names the exact
     declared target. Lowering applies these rules on every OS, before any
     platform table:
     - `ffi:*` is `Unsupported`, because native code runs in the agent's
       address space and nothing can broker it (S-K6, S-I6).
     - All `proc:*` grants are brokered. No primitive names a program or a
       PID, so the supervisor spawns (`spawn_verified`) and the agent never
       execs.
     - All `net:*` grants are brokered. No unprivileged primitive scopes a
       socket or a lookup to one host.
     - A wildcard or glob target is brokered.
     - `rand` and `time` grants are `ambient`: the base grants them to every
       agent, so no rule restricts them (S-P1a, #22161). P2.1 first labelled
       them brokered, which no applier made true.
     - `thread` grants are `ambient` for the same reason (S-P1a, #22549).
       They were first `unsupported`, while the Linux base allowed threads.
   - What stays `Direct` is exact-path filesystem rules: Landlock, Seatbelt
     literals, AppContainer ACLs, Capsicum and unveil. The Linux applier must
     probe the Landlock ABI and refuse the launch when the kernel cannot
     express a rule (S-P3).
   - `SandboxPlan::launch_preconditions` re-derives the plan rather than
     trusting its public fields:
     - the base must equal `BasePolicy::for_os`;
     - each rule must equal its capability's lowering for the plan's OS;
     - the coverage verdict comes from that re-derived rule.

     It refuses an advisory or unsupported rule, a missing or altered base,
     a per-supervisor broker, and the portable target, which has no kernel
     boundary. `run_with_kernel_sandbox` checks it before anything is
     installed. `Ok` means the plan is launchable as written, not that it
     is enforced (S-P4).
   - A filesystem target is `Direct` only when it is one normalised absolute
     path. A directory is a wildcard in disguise: Landlock, `unveil`,
     Capsicum and inheritable ACEs grant the whole subtree. So `/`, a
     trailing `/`, relative paths, `~`, `.` or `..` components, empty
     components and control characters are all brokered. The check knows
     the OS: a `/` path is exact only on the Unix families, and a drive path
     only on Windows. On Windows, a component ending in a dot or space, or
     containing `:`, is also brokered, because Windows renames the first
     and treats the second as a stream. Reserved device names (`NUL`,
     `CON`, `COM1.txt` and so on) still pass this syntactic check. The
     Windows applier (step 8) refuses them along with the directory check
     it makes at launch.
   - The never-grantable check (S-I6) is not in this model:
     - For a brokered `fs:*`, the broker does it before opening anything
       (S-K5, broker hardening, step 6).
     - For a `Direct` grant, the applier does it at launch. The applier also
       refuses a `Direct` target that resolves to a directory (steps 3, 4,
       7, 8).
   - **The base is modelled, not yet installed.**
     - The one existing applier (macOS Seatbelt) still writes an
       `(allow default)` profile. Steps 3, 4, 7 and 8 make each applier
       install its base. Until then, the summary reports
       `base_installed: false`.
     - The base lists are the S-I1 deny classes. They do not yet name every
       term an applier will need, such as `/proc`, `/sys` and `/dev` being
       unreachable, an argument-filtered `AF_UNIX` denial, RLIMITs, Landlock
       v6 scope restrictions and Windows LPAC. Each platform step adds its
       own.
     - The principal model and the broker topology are fixed for each OS for
       now. They become inputs when a deployment can choose them.
2. **Descriptor isolation and the channel contract** (S-I2, S-I3):
   `O_CLOEXEC` at every open site, `close_range` in the child, no-tty check.
   **Status (P2.2):** done for the agent spawn sites in
   `chief-of-staff-spawn-isolation`. That crate holds the one `unsafe`
   `pre_exec` hook, so the supervisor crates keep `#![forbid(unsafe_code)]`.
   It is applied in three places: the production supervisor
   (`ProcessHostSupervisor::spawn_verified`), the Level 4 stdio host and the
   Deno runtime path. At each of them:
   - **fd 2 is `/dev/null`**, not inherited from the daemon.
   - **The child refuses to exec** if fd 0, 1 or 2 is a terminal. A pipe or
     `/dev/null` never is, so this verifies the construction.
   - **The child starts its own session** (`setsid`), so it has no
     controlling terminal. Checking fds 0-2 is not enough on its own: a child
     left in the supervisor's session can `open("/dev/tty")` and use
     `TIOCSTI` on the terminal the supervisor was started from. The security
     review demonstrated that. Opening a terminal by path (`/dev/pts/N`)
     remains the sandbox's job: the `TIOCSTI` filter above, and Landlock.
   - **Every descriptor above 2 is made close-on-exec** between fork and exec.
     - Linux uses `close_range` with `CLOSE_RANGE_CLOEXEC`. Where that is
       unavailable (before 5.11, or denied by seccomp), it marks every
       descriptor listed in `/proc/self/fd`, read with `getdents64`, and
       refuses the spawn with `EPERM` if `/proc` cannot be read.
     - Every other Unix uses an `fcntl` loop up to the larger of the soft and
       hard descriptor limits, which are read in the parent.

   Not done here:
   - **Windows' explicit handle list.** Stable Rust's `Command` cannot pass
     `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`, so it is step 8's applier. On
     Windows, P2.2 only sets stderr to null.
   - **`generic-job-runtime`'s worker pool.** It still inherits stderr, and
     its reader skips a malformed line rather than ending the channel. One
     agent path goes through it: `SupervisedOrchestratorRuntime`'s
     `spawn_deno_from_package` and `spawn_deno_verified` in
     `chief-of-staff-host-runtime`, which no production caller uses today.
     Isolating it needs a pre-spawn hook in `StdioProcessPoolOptions`,
     whose other users span other crates.
   - **A CI lint for raw open sites** without `O_CLOEXEC`. Today every raw
     open in the daemon's tree sets it. `kqueue()` has no flag, but BSD does
     not let a forked child inherit a kqueue.
3. **OpenBSD `pledge`/`unveil`; FreeBSD Capsicum** (Tier B). Days, not weeks.
   Proves the model. Requires step 1 because the current OpenBSD lowering is
   the most advisory in the tree.
4. **Linux `seccomp` + Landlock** (Tier A): arch check, io_uring denial,
   allowlist filter, ABI-negotiated Landlock. Covers CI and most deployment.
   **Status (P2.4):** the applier exists, in `chief-of-staff-linux-sandbox`,
   for compiled agents. It is not yet wired into `spawn_verified`: that is
   step 9, and it needs the shim (step 5) for interpreted runtimes.

   *Where it runs.* It is a `pre_exec` hook installed after
   `chief-of-staff-spawn-isolation`'s, so it runs in the forked child, while
   that child is still single-threaded (S-I4b). Nothing of the agent's runs
   before the boundary is in place. Compiled agents get deny-all at `exec`
   (S-I4c). The child takes these steps in order, and any failure refuses
   the spawn (S-P3):
   1. `prctl(PR_SET_NO_NEW_PRIVS)`.
   2. `landlock_restrict_self`, with a ruleset built in the parent.
   3. `seccomp(SECCOMP_SET_MODE_FILTER)`, with a program built in the parent.

   *Landlock.*
   - The ABI is read with `LANDLOCK_CREATE_RULESET_VERSION`, and the ruleset
     handles every filesystem right that ABI knows.
   - From ABI 4 it also handles TCP bind and connect. From ABI 6 it adds
     abstract-unix and signal scoping. Neither gets a rule, so both deny.
   - Landlock unavailable is a launch failure. A plan with a `Direct`
     filesystem grant needs ABI 3 or later (`FS_TRUNCATE`), per S-P1.
   - The only rules are these:

     | Path | Access |
     |---|---|
     | the agent executable and its ELF interpreter | read and execute |
     | the shared-library directories (`/lib`, `/lib64`, `/usr/lib`, `/usr/lib64`) and `/etc/ld.so.cache` | read only |
     | `/dev/null` | read and write |
     | `/dev/urandom` | read |
     | each `Direct` read or write grant in the plan, an exact existing file | read, or write and truncate, as granted |

   - So `/proc`, `/sys`, `/dev` and every other path cannot be opened (S-I1).
   - A grant must be an existing regular file, opened with
     `openat2(RESOLVE_NO_SYMLINKS)`. It must not be the agent's executable
     or interpreter. A directory would grant its whole tree, and a symlink
     anywhere in the path would grant whatever it points at. A writable
     image would let the agent rewrite the code it runs (S-I6).
   - The interpreter comes from the executable's `PT_INTERP`, so the agent's
     author chooses it. It is resolved, must lie under one of the library
     directories with a loader's name (`ld-*.so*`), and is then opened like
     a grant (no symlinks, a regular file). Otherwise a directory there would become a whole-tree read rule,
     and any file a read-and-execute rule.
   - The ELF parse that finds it checks all of its arithmetic. A malformed
     header refuses the launch; it never panics the supervisor.
   - A write grant inside a library directory is refused. The libraries
     are the runtime image of every agent and of the host (S-I6).
   - The rest of S-I6's never-grantable set (the vault, the audit log, the
     shim, the broker, the plan files) is checked by the supervisor at step
     9, which is the only place those paths are known.
   - Landlock mediates opening, not lookup. `stat` and `access` still answer
     for any path, so an agent can learn that a file exists, and its size and
     times, but not its contents.
   - A `Direct` create or delete grant is refused: Landlock can only express
     it as rights over the whole parent directory.

   *seccomp.*
   - The program starts with the arch check: x86_64 and aarch64 are built,
     and any other architecture is refused when the filter is built. x86_64
     also refuses x32 syscall numbers.
   - It is an allowlist of syscall numbers, with `SECCOMP_RET_KILL_PROCESS` as
     the default (S-P1). The list covers what a compiled program needs:
     memory, signals, futexes, time, reading and writing its descriptors,
     opening files (which Landlock then decides), and exiting.
   - Argument filters:
     - `clone` only with `CLONE_THREAD` and none of the namespace flags
       `CLONE_NEWNS`, `CLONE_NEWCGROUP`, `CLONE_NEWUTS`, `CLONE_NEWIPC`,
       `CLONE_NEWUSER`, `CLONE_NEWPID` and `CLONE_NEWNET`, so threads are
       allowed but processes and new namespaces are not. The kernel's own
       refusals are not relied on: it rejects only the user and PID flags
       beside `CLONE_THREAD`, and the rest only for a caller without
       `CAP_SYS_ADMIN` (#22726);
     - `clone3` returns `ENOSYS`, so libc falls back to `clone`;
     - `ioctl` never with `TIOCSTI` or `TIOCLINUX`;
     - `prctl` only to get or set a thread name;
     - `prlimit64` only on the calling process;
     - `readlink` and `readlinkat` return `EACCES`. Landlock does not mediate
       them, and through `/proc/<supervisor>/fd` they would name every file
       the supervisor holds open.
   - Absent from the list, and so a kill: everything S-I1 names. That
     includes `io_uring_*`, `ptrace`, `socket` and `socketpair`, `kill`, SysV
     and POSIX IPC, `bpf`, `mount`, `unshare` and the `pidfd` family.

   *What it does not do.*
   - *The exec (S-I4d).* The parent opens the agent `O_RDONLY | O_CLOEXEC`
     at prepare time, moved to a descriptor number at 512 or above. The
     hook execs it itself: `execveat(fd, "", argv, envp, AT_EMPTY_PATH)`,
     never `std`'s exec by path. The seccomp program kills `execve`, and
     allows `execveat` only when its descriptor argument is that number and
     its flags are `AT_EMPTY_PATH`. The Landlock rule is added from the same
     descriptor, so the file that runs is the one that was parsed and given
     its rule, even if its path is replaced after prepare.
   - The envp passed to that exec is built in the parent from exactly the
     variables set on the command. Nothing is inherited (S-I4a's closed set).
     `std` installs the command's environment only for its own exec, so the
     child's `environ` at hook time is still the supervisor's.
   - **Amendment to S-I4d's first option.** That option withholds
     `LANDLOCK_ACCESS_FS_EXECUTE` from every path rule, but Landlock checks
     `EXECUTE` on the file being exec'd, and on its `PT_INTERP` loader, when
     the kernel opens them for the exec. A domain installed before the exec
     must therefore grant `EXECUTE` on exactly those two files, and this
     applier grants it on nothing else. What remains is this:
     - An `AT_EMPTY_PATH` exec with an absolute path ignores the descriptor
       argument, so the agent can still exec its own binary or the loader.
       So can a `dup2` onto the pinned number.
     - The loader can run any readable ELF named in its argv, mapping it
       itself, and Landlock does not mediate `mmap`.
     - For a compiled agent this is bounded. The code that runs is readable
       already, and it runs in the same seccomp and Landlock domain, with
       no syscall the agent did not already have.
     - For an interpreted agent it is not bounded: re-exec'ing the runtime
       with chosen argv defeats S-K6's digest pinning. Step 5 therefore moves
       every agent to S-I4d's second option, exec once (below), which closes
       this residual for compiled agents too.
   - The S-P4 launch-time probes are the shim's (step 5).
   - Here, the full negative coverage runs in CI as the probe tests: each
     denied class kills the probe with `SIGSYS`, and each Landlock denial
     returns `EACCES`.
5. **The shim** (S-I4, S-P4): single-thread precondition, env deny-list,
   `close_range`, negative self-test. Required before any interpreted agent
   gets true deny-all.
   **Status (P2.5, Linux):** the shim is the same `pre_exec` hook in
   `chief-of-staff-linux-sandbox`.
   - *Why the hook can be the wrapper.* S-I4d asks for a supervisor-owned
     wrapper running in its own process. The hook is exactly that: the
     supervisor's own code, in the forked child, which is single-threaded
     by construction (`fork` copies only the calling thread), before
     anything of the agent's exists. This skips a second exec, and with it
     passing the agent binary across that exec as an inherited descriptor.
   - *Exec once (S-I4d's second option).* The seccomp program returns
     `SECCOMP_RET_USER_NOTIF` for `execveat` on the pinned descriptor with
     `AT_EMPTY_PATH`, and kills `execve` and any other `execveat`. It is
     installed with `SECCOMP_FILTER_FLAG_NEW_LISTENER`.
     - The hook sends the listener descriptor to the parent over a
       socketpair made for that `apply` (`SCM_RIGHTS`; the first filter
       allows `sendmsg` only on that socket's descriptor number), then
       closes its own copy.
     - **The seal.** The hook then stacks a second filter that kills
       `sendmsg` and `seccomp`. Stacked filters only tighten, so the agent
       never has either. The first filter allows `seccomp` only as
       `SET_MODE_FILTER` with no flags, so not even the hook can open a
       second listener. (Without the seal, a pinned descriptor number is not
       an object: with a socket for a channel, which S-I2 permits, the agent
       could `dup2` it onto that number and pass descriptors.)
     - A thread in the parent receives it, answers the first notification
       with `SECCOMP_USER_NOTIF_FLAG_CONTINUE`, then closes the listener.
       With no listener, every later `execveat` fails with `ENOSYS`.
     - The thread is started before `spawn`, because `spawn` blocks until
       the exec completes.
     - The thread trusts nothing it receives. A message that is not exactly
       one descriptor, or a descriptor that is not a seccomp listener
       (checked with `SECCOMP_IOCTL_NOTIF_ID_VALID`), is closed and skipped.
       The wait for the exec is bounded, at 30 s. On any failure the
       listener is dropped, so the spawn errors with `ENOSYS` and never
       hangs.
     - The exec it continues is always the hook's own. No agent code runs
       before it, so `CONTINUE`'s documented weakness (the target can change
       its arguments in memory after the check) has nothing to exploit: the
       answer does not depend on the arguments.
     - So once the agent runs, it cannot exec anything at all, and the step
       4 residual (re-running the binary or the loader) is gone.
   - *Exactly the survivors (S-I4d step 2).* Before Landlock, while `/proc`
     is still reachable, the hook lists `/proc/self/fd` with `getdents64`.
     Fds 0, 1 and 2 must be open, and every other descriptor must be
     close-on-exec, or the spawn is refused. The exceptions are the pinned
     binary and the listener socket, which are close-on-exec too.
   - *Single thread (S-I4b).* At the same point the hook requires
     `/proc/self/task` to list exactly one thread.
   - *The environment's closed set (S-I4a).* These are the grantable names,
     enumerated as S-I4a requires:
     `TZ`, `LANG`, `LANGUAGE`, `LC_ALL`, `LC_COLLATE`, `LC_CTYPE`,
     `LC_MESSAGES`, `LC_MONETARY`, `LC_NUMERIC`, `LC_TIME`, `NO_COLOR`.
     - A command setting any other name is refused at `apply`.
     - A value must be a name, not a path: letters, digits and `._+-@,`,
       with `/` only inside (`America/New_York`), and never `..`. Otherwise
       glibc would read the path it names at start.
     - A refused `apply` also poisons the command, with a hook that refuses
       every spawn, so an ignored error cannot launch an unconfined agent.
     - The deny-list is checked as well, redundantly: the `LD_`, `DYLD_`,
       `PYTHON`, `COMPlus_` and `DOTNET_` prefixes, and every exact name
       S-I4a lists.
     - Adding a name requires amending this list.
     - A manifest's `env:read` grants must name members of this set.
       Choosing values is the supervisor's job (step 9).
   - *The launch probes (S-P4).* After all three installs, before the exec,
     the hook makes two probes. Each must fail with `EACCES`, or the spawn
     is refused:

     | Class | Probe | Without the sandbox |
     |---|---|---|
     | seccomp (`SECCOMP_RET_ERRNO`) | `readlinkat(AT_FDCWD, "/proc/self/exe")` | succeeds, or `ENOENT` without `/proc`; never `EACCES` |
     | Landlock | `openat(AT_FDCWD, "/", O_RDONLY \| O_DIRECTORY)` | succeeds |

     - The CI tests check the right-hand column.
     - Exec once cannot be probed at launch without spending the one exec,
       and every kill class cannot be probed without dying. Both are covered
       in CI only.
     - `LinuxConfinement::launch_verification()` reports which classes were
       verified at launch and which only in CI, for the audit record.
   - *Availability.* `NEW_LISTENER` returns `EBUSY` under an ancestor filter
     that already has a listener, as some container runtimes install, and
     the shim's checks need `/proc`. Both refuse every launch (S-P3); they
     never degrade.
   - *Not done here:*
     - runtime profiles for interpreted agents: the syscall allowlist and
       the runtime-image read rules Deno or CPython (`-S -I`) need;
     - their wiring into `spawn_verified`.

     Both are step 9.
6. **Broker hardening** (S-K5) and principal separation (S-I5, S-I7).
   **Status (P2.6):** the broker today is not a process. One dispatcher in
   the daemon serves every agent's data-plane requests, and it holds every
   agent's channel keys. That is the per-supervisor broker S-K7 calls
   inadmissible. So S-I5's confidentiality claim stays void, as this section
   says, until P2.6d lands. Step 6 is split into four increments, each one
   verifiable on its own:
   - **P2.6a, core dumps (S-I5).** Done. `chief-of-staff-process-hardening`
     makes the daemon refuse to start unless it suppressed its own core
     dumps:
     - every Unix sets `RLIMIT_CORE` to zero, soft and hard, so it cannot
       be raised again;
     - Linux also sets `PR_SET_DUMPABLE=0`, which also stops a same-UID
       process from ptracing the daemon or reading `/proc/<pid>/mem`;
     - macOS also uses `ptrace(PT_DENY_ATTACH)`;
     - each setting that has a getter is read back to check it.
       `PT_DENY_ATTACH` has none.

     Some measures are still missing, and the report the function returns
     lists them:
     - Windows' process DACL, which is step 8;
     - on macOS, the Hardened Runtime without `get-task-allow`. That signing
       setting, not `PT_DENY_ATTACH`, is what stops `task_for_pid` memory
       reads.

     Agents become dumpable again, because `exec` resets dumpability for
     the new image. Every child does inherit the zero core limit.
   - **P2.6b, per-agent rate limits (S-K5).** Each supervised host has its
     own token bucket, checked when a data-plane request arrives, before it
     reaches the dispatcher or the pending slot.
     - The default is a burst of 128 requests, refilled at 64 per second,
       measured on the supervisor's injected monotonic clock. That is far
       above what a legitimate host sends: an idle host polls 4 times a
       second, and a busy turn sends a few dozen requests. A host looping
       as fast as it can is capped at the refill rate.
     - An over-limit request is answered at once with `Failed { Unavailable
       }`. Hosts already treat that as "idle, retry later", so the wire
       protocol does not change, and the agent is not ended for it.
     - Each host's count of refused requests is readable from the
       supervisor, for the audit record.
     - A host must back off on `Unavailable`. The reference host sleeps for
       its idle poll interval, 250 ms. A host that retries at once only
       burns its own refusals.
     - Two more bounds stop one host from holding the supervisor's single
       thread:
       - one `refresh` handles at most 64 records per host, and the rest
         wait for the next refresh;
       - responses go to the host through a writer thread with a queue of 8
         frames. A host that stops reading its stdin fills the queue, and
         the next send ends it, rather than blocking the supervisor.
         Ending it breaks the pipe, which frees the writer. Startup frames
         use the same writer.
       - ending a host kills its whole session (`killpg`): it leads its own
         session (S-I3's `setsid`), so whatever it left behind dies with it.
         The kill runs before the reap (`waitid(WNOWAIT)`), so the group id
         is still the host's. A descendant that started a session of its own
         escapes it, and only a subreaper or a cgroup would catch that. The
         sandbox denies agents process creation in the first place. Joining
         the reader is bounded at 2 s;
       - a host still `Starting` when the bootstrap timeout has passed is
         ended. That one deadline runs from the spawn and covers both the
         host's hello and its Ready (issue 22138).
     - Length bounds already exist on every frame and field, and are
       unchanged.
     - The request budget does not bound the CPU a host can cost: heartbeats
       are not requests, and a refusal is still a decryption and an
       encryption. Since issue 22506 every frame is also charged to a frame
       budget (256 at once, 128 a second), and the host's pump waits, rather
       than refusing, until it has a token. D18R (**Frame budget**) describes
       it. It supersedes the 64-records-per-`refresh` bound above, which went
       when the pump took over from `refresh`.
   - **P2.6c, beneath-resolution (S-K5).** It lives in
     `chief-of-staff-broker-roots`. No brokered `fs:*` operation exists
     yet; when one does, it must go through this crate.
     - `BrokerRoot::open(path, never_grantable)` opens a supervisor-chosen
       root directory. It refuses the root if, after resolving symlinks,
       the root lies inside any never-grantable path, or any never-grantable
       path lies inside the root. This is the start-time proof S-K5 asks
       for. It fails closed: a never-grantable path it cannot compare
       exactly is treated as an overlap. That covers a `..` after its last
       existing directory, and an ancestor that exists but cannot be
       searched. After opening the root, it asks the kernel for the
       descriptor's path (`/proc/self/fd` on Linux, `F_GETPATH` on macOS),
       and refuses unless that path is the one it checked.
     - `open_beneath(relative, Read | Write)` resolves an agent-supplied
       path by the platform's own primitive, never by `realpath` and then
       `open`:
       - Linux: `openat2(RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS |
         RESOLVE_NO_MAGICLINKS | RESOLVE_NO_XDEV)`. `RESOLVE_NO_XDEV` also
         refuses to cross a mount point, so a bind mount placed inside a
         root cannot be walked into;
       - macOS: `openat` with `O_NOFOLLOW_ANY`, after refusing absolute
         paths and `..` components. An older kernel would silently ignore
         that flag, so `BrokerRoot::open` first checks that the flag is
         honored: opening `/etc/hosts` must fail with `ELOOP`. Otherwise
         the root is `Unsupported`. macOS has no mount-crossing refusal;
         mounting inside a root needs privilege an agent does not have;
       - every other platform: a refusal. Without the primitive, the
         broker does not offer the operation (S-P3).
     - What it returns is a **regular file**, never a directory. It is
       close-on-exec, and it carries only the access asked for. A write
       never creates or truncates: truncating inside `open` would happen
       before the checks. A caller replacing contents calls `set_len`
       after the checks.
     - The open is non-blocking until `fstat` proves the file regular, so
       a FIFO planted in the root cannot hang the broker.
     - A file with more than one hard link is refused. That catches a hard
       link into the root from anywhere, the vault included, without the
       broker having to know every never-grantable inode. It also refuses
       a legitimately hard-linked file, which costs nothing here.
       The check is **defence in depth**, not a guarantee. An actor who
       can link a protected file into the root can unlink it again between
       the open and the `fstat`, and the count reads 1. Agents cannot link
       at all: the sandbox plan grants neither `link` nor the Landlock
       right. So the guarantee rests on the daemon keeping every
       never-grantable directory mode 0700, because linking a file needs
       search permission on its directory. P2.6d must check that when the
       broker starts.
     - Paths are length-bounded (4 KiB), and refused if they contain NUL.
   - **P2.6d, one contained broker per agent (S-K7).** Channel keys move
     out of the daemon into one process per agent. Each process holds only
     its agent's keys and runs under its own sandbox plan.

     **Where things stand.** `DurableHostDataPlaneDispatcher` runs inside
     the daemon. It serves Receive, Publish, Acknowledge, Complete,
     CompleteWithTools, ListModelTools and ExecuteTool for every host, out
     of shared structures:
     - `ExactChannelKeyAuthority`: one map of every agent's channel keys;
     - one delivery-receipt map, capped at 4096 entries across all agents,
       so one agent that never acknowledges blocks every other agent's
       Receive;
     - one tool-surface map.

     It runs synchronously on whichever thread refreshes the supervisor,
     while that thread holds the control-plane lock. So one slow
     `net.fetch` or model completion stalls every host.

     **What moves, and what does not.** The broker holds what S-I5 is
     about: the channel keys, and the crypto that uses them (Receive's
     decryption, Publish's encryption, signing and key grants).
     Everything else stays in the daemon, for now:
     - **Smart-home tools** are one shared controller, with one trusted
       identity. They are shared by nature.
     - **`net.fetch` and model completions** need outbound network, and
       the sandbox cannot yet restrict outbound network to declared
       endpoints without privilege. Moving them into the broker would hand
       it general network access.

     So the supervisor routes the three channel operations to the agent's
     broker, and serves the rest itself, as today. The rest moves off the
     refresh thread onto a worker (P2.6d-4), which fixes the stall.

     **What this does not contain.** The secure host channel still ends in
     the supervisor. The supervisor decrypts and decodes every host request
     before routing it, because correlation, rate limiting (P2.6b) and the
     response check depend on that. So the first parse of hostile bytes
     still happens in the shared daemon, and Publish and Receive plaintext
     still passes through it.

     P2.6d contains defects in *handling* a request: the crypto, the key
     use, the per-agent state. It does not contain defects in the first
     parse. That is weaker than S-I2's "the agent's channel reaches the
     broker, not the supervisor". Closing the gap means the broker
     terminating the host channel itself, which is later work; it is
     recorded here, not hidden.

     What P2.6d does gain:
     - a compromised broker exposes only its own agent's keys;
     - storage holds ciphertext and public signed records. One qualifier:
       every message header carries an *unsalted* SHA-256 of its plaintext,
       in the clear. So anyone who reads storage or a backup can confirm a
       guessable message ("yes", "turn on the porch light") by hashing
       candidates. This predates P2.6d. The fix is a keyed hash, derived
       from the epoch key, which the broker computes and the daemon only
       copies. That changes the D18F and D18P wire formats, so it is
       follow-up work with new fixture versions, not part of P2.6d;
     - receipts become per agent, so one agent's unacknowledged messages
       block only itself.

     It is not confidentiality of plaintext from the daemon.

     **Until P2.6d-3, none of this is a claim.** An unsandboxed broker runs
     as the daemon's user and can open every agent's key file by path.
     P2.6d-1 and -2 build the mechanism. P2.6d-3 makes it a boundary: a
     confined broker can open no file by path at all.

     **Identity (S-K2).** A broker serves one resolved
     `HostPipelineBinding`: a pipeline id and the channel `AgentId` within
     it. That is not the manifest agent, and not the `HostName`. The
     supervisor gives the broker the binding at launch. No request or
     callback carries an identity; the daemon fills identities in from the
     binding of the pipe a callback arrived on.

     **The Publish split.** The message nonce is `channel_id || sequence`.
     The header carries the sequence and the plaintext's hash, and it is
     both the AEAD's associated data and the signed bytes. So storage must
     assign the sequence before anything is encrypted:

     ```text
       broker                                daemon (no keys)
       ------                                ----------------
       hash the plaintext       ── reserve(channel, hash) ──►  assign the next
                                                               sequence, mint
                                                               message id and
                                                               timestamp, keep
                                ◄── header ───────────────    the header pending
       check the header; refuse
       a sequence at or below
       the last one it used
       (per broker lifetime)
       encrypt and sign         ── commit(message) ────────►  check: pending header,
                                                               originator, signature;
                                ◄── sequence ─────────────    store; clear pending
     ```

     - The daemon never sees a key, and needs only the plaintext's hash,
       not the plaintext.
     - Encryption is deterministic: a deterministic nonce and Ed25519. So
       the commit's crash recovery becomes a byte comparison instead of a
       re-encryption.
     - A commit that fails is followed by an `abandon` for the same
       sequence.
     - **The abandon can fail too**, often for the same reason as the
       commit (a full disk, a locked file). Nobody would then give the
       reservation back until the broker was replaced, and every later
       publish on the channel would be refused as `PendingAppend`. So:
       - The broker reads the abandon's answer. If it was refused, the
         request answers `Unavailable` ("try again"), whatever failed
         first. A reply to some other callback is fatal.
       - The broker is not trusted to recover, and is not ended for this.
         When the daemon receives a request's `Response`, it gives back
         any reservation that request left open. It does this before the
         host sees the response. If storage still refuses, it remembers
         the reservation and tries again before and after each later
         request. The channel is refused until storage heals, and then
         works again.
       - The same happens when a request ends with no `Response`: the
         broker exits, stalls past its deadline, sends a bad frame or makes
         a violating callback. When the relay ends, for any reason, it
         notes the request in flight and makes one more pass. No callback
         is served by then, so a broker not yet killed cannot commit. The
         relay reports its end first, so a slow store does not delay the
         kill, and is joined only after the pass.
       - The memory is bounded: 64 message ids per channel, grouped by
         channel, with one state read per channel per pass. Past the cap
         the oldest is forgotten, and the abandon at the next launch
         covers it.
       - The daemon remembers the message id it minted, not the sequence.
         So it also finds a reservation whose write landed but reported an
         error. It abandons the pending header only if that header carries
         this id: never another broker's reservation.
       - Once a request has asked to abandon, it can never commit, even if
         the abandon was refused. Only the abandon may be repeated. No
         later request can commit the old header either: a commit needs a
         reservation made in its own request.
       - The abandon at the next launch, below, covers whatever the last
         pass could not. The daemon does not rely on it alone, because a
         restart policy may never launch another broker.

       Rejected: ending the broker on a refused abandon. The abandon at
       launch would hit the same storage fault, and a passing hiccup would
       cost the agent its broker and host.
     - Killing a broker between `reserve` and `commit` would leave the
       channel stuck behind the pending header. So, before a new broker
       serves an agent, the daemon abandons any pending reservation on
       that agent's write channels. There is at most one live broker per
       agent. The order matters: the old broker is killed *and reaped*
       (P2.6b's kill-before-reap) before the abandon. A slow old broker
       must not commit after its reservation was abandoned. The abandon runs
       on the new broker's relay thread, off the control-plane lock (issue
       22681); until that thread finishes, no other broker is launched for the
       agent or for a channel it may write, so it cannot clear a newer
       broker's reservation (D18R).
     - The daemon still mints message ids and timestamps, so timestamps
       share one origin. That makes the receiver's duplicate-id check (a
       message id must not come back at another sequence) the broker's own
       job: `open_delivered_message` does not make it.
     - The sequence guard lasts one broker lifetime. After a restart, a
       daemon that replays an old header could get the broker to encrypt a
       second plaintext under a used nonce. This is accepted: the daemon
       already sees every plaintext, and the Ed25519 header signature stops
       a forged message. To close it, the broker would seed its floor at
       start from the newest message it committed and signed.
     - **Remaining risk.** The daemon can check a committed message's
       signature, but not its AEAD tag. A compromised originator broker
       can commit a correctly signed message with garbage ciphertext. A
       receiver stops at the first message that fails to decrypt, so that
       message blocks every receiver of the channel. It is a denial of
       service by an originator against its own channel. It is recorded
       here, and not fixed in P2.6d.

     **Callbacks are shaped per operation, never get or put.** A generic
     storage relay would be a confused deputy. A broker could:
     - rewind the channel's state record, which means nonce reuse;
     - rewrite or destroy the definition;
     - move other receivers' cursors;
     - plant records that block a channel it only reads.

     So there are exactly these callbacks: `LoadDefinition`,
     `ReadReceiverPage`, `Acknowledge`, `LoadMissingGrants`, `SaveGrants`,
     `ReserveAppend`, `CommitAppend`, `AbandonAppend`. The daemon accepts a
     callback only when all of these hold:
     - a request from that broker's host is in flight;
     - the callback names that request's channel;
     - the operation fits the request: Receive allows `LoadDefinition` and
       `ReadReceiverPage`; Acknowledge allows `LoadDefinition` and
       `Acknowledge`; Publish allows the definition, grant and append
       callbacks;
     - the direction is right: Read channels get receiver callbacks, Write
       channels get originator callbacks;
     - the binding, re-resolved on every callback, still names the
       channel, so unwiring a pipeline revokes a running broker;
     - the request has callbacks left in its budget (16). A Publish gets at
       most one `ReserveAppend`, followed by at most one `CommitAppend`,
       and `AbandonAppend` if that fails or is never made, so a budget
       cannot be spent looping reservations.

     `ReadReceiverPage` returns the receiver's grants for every epoch in the
     page along with the messages. So Receive needs no separate grant
     callback, and `open_delivered_message` gets its grants from that
     reply. `SaveGrants` is write-once per epoch and receiver: a grant
     already stored is never replaced. Otherwise an originator broker could
     swap a valid grant for a signed but useless one.

     Grants and messages are checked without keys before they are stored:
     - the signature;
     - the originator is the bound agent;
     - the epoch is the definition's;
     - every receiver is in the definition.

     Any violation ends the broker.

     **Pages are bounded by bytes, not only by count.** A page holds whole
     messages up to 960 KiB, within the 1 MiB frame. A single message
     larger than that is refused as `TooLarge`, which is how an oversized
     page already fails today. A definition larger than one frame fails
     closed.

     **Key custody.**
     - The supervisor opens the agent's owner-only key files: read-only,
       through the secret-file walk that follows no symlinks. It passes
       them as descriptors 3 to 3+n, with a slot table naming each one's
       channel and kind.
     - This amends S-I3 for the broker only. A broker inherits exactly its
       key descriptors above fd 2; an agent still inherits none.
     - The broker reads each descriptor with `pread` from offset 0, checks
       that it is an owner-only regular file of exactly 32 bytes, rejects
       an all-zero key, and closes it.
     - The rules `ExactChannelKeyAuthority` enforces move into the broker:
       no duplicate slot, no slot for an unbound channel, no
       cross-direction slot.
     - The broker's `Ready` frame reports each key's *public* half. The
       supervisor checks those against the channel definitions, so a wrong
       key file fails before the host starts.
     - "The supervisor never reads them" is about which address space holds
       the keys. It is not an authority boundary, because the daemon can
       still open every key file.
     - Three consequences for launch:
       - The slot descriptors must survive the broker's exec. Today
         spawn-isolation marks everything above fd 2 close-on-exec, and
         the P2.5 shim's survivor check accepts only 0 to 2. Both need a
         broker variant that keeps exactly the slots and nothing else.
       - The supervisor closes its own copies of the key descriptors once
         the broker is spawned.
       - The descriptor check requires the file's owner to be the broker's
         effective uid. That ties brokers to the daemon's uid. Moving them
         to a distinct uid (S-I5's recommended separation) needs an
         expected-owner parameter, or a different handover.

     **Launch (S-K1).** The supervisor execs the broker by a digest pinned
     in config, through the verified-object exec path (digest the
     descriptor, exec the descriptor). The supervisor does not have that
     path yet; P2.6d-2 adds it.

     **Deadlines.** A broker's response deadline excludes time the broker
     spends waiting on its own callbacks. The daemon serves callbacks off
     the refresh thread. A broker that exits, misbehaves, or misses its
     deadline ends its agent, as a host that does so ends today. Receipts
     die with the broker, and the host receives again, as after a daemon
     restart today.

     **Out of scope.** D18T epoch rotation is not wired into the data plane
     today: the data plane always publishes at the definition's epoch. It
     needs durable key custody that a sandboxed broker fed read-only key
     descriptors does not have. Its v2 state record also cannot share a
     channel with the data plane's v1 record. Rotation needs its own
     design before brokers can rotate.

     **Increments**, each its own pull request:
     0. **P2.6d-0:** storage and crypto APIs that take no keys, with no
        behaviour change:
        - reserve with a given hash;
        - commit an already-encrypted message;
        - a verify-only message signature check;
        - the per-message receive checks as a function with no storage
          access;
        - the data-plane request codec, made public;
        - reading an inherited secret descriptor.

        The existing D18P and D18F fixtures prove the wire format did not
        change.
     1. **P2.6d-1:** three crates:
        - the broker protocol (frames, bounds, a total codec);
        - the broker binary, which serves Receive, Publish and Acknowledge
          for one binding and suppresses its core dumps (P2.6a);
        - the daemon-side callback server, with every check above.

        They are tested against each other in process, and the binary is
        tested against a fake supervisor.

        Built as `chief-of-staff-broker-protocol`,
        `chief-of-staff-agent-broker` and `chief-of-staff-broker-callbacks`.
        Nothing launches a broker yet; P2.6d-2 does. Two details settled in
        the building:
        - The channel store gained `abandon_pending_at(sequence)`, so an
          abandon gives back only the reservation it names.
        - The in-process path (no `[hosts.broker]`) publishes with the store's
          one-call append, which settles its own reservation when the commit
          fails (D18P, "One-call append").
        - A second acknowledgement of the same message is refused, as the
          old dispatcher refused it, because its receipt is gone once
          acknowledged.
        - A page's messages are bounded so they always decrypt into a
          response the host can take. Messages plus grants are bounded to
          fit one frame.
        - A refused commit may be abandoned within the same request, so a
          failed publish does not leave the channel stuck until the broker
          is replaced. A refused abandon is covered by the daemon (above;
          issue #22151). The first build ignored it, and also let a commit
          follow a refused abandon.
     2. **P2.6d-2:** the supervisor launches a broker per agent, by digest,
        and routes the channel operations to it. Pending reservations are
        abandoned at launch. `ExactChannelKeyAuthority` leaves the daemon
        path.

        It ships in three parts, each safe on its own.

        **2a, the mechanism, unused in production.**
        - **`VerifiedExecutable`** (spawn-isolation, Linux):
          - the broker binary is opened once, by absolute path, and must
            be a regular file that is not group- or world-writable, owned
            by root or by the daemon's user;
          - it is hashed through the descriptor, with its size checked
            before and after, against the SHA-256 pinned in config;
          - it is re-hashed before each launch, and that same descriptor
            is exec'd (`execveat(fd, "", AT_EMPTY_PATH)`). Path-based
            launch is never an option for it (S-K1).
        - **`isolate_and_exec`:** `isolate`, then exactly n descriptors
          placed at 3..3+n.
          - The sources are first relocated above 3+n with close-on-exec,
            so no `dup2` can overwrite a source still to be moved.
          - After the first `dup2`, the hook never returns an error: std's
            exec-error pipe may sit in a slot. A failure after that point
            exits 127, which the supervisor sees as a broker that never
            sent `Ready`.
        - **`chief-of-staff-broker-launcher`:**
          - the key-file table, mapping each binding to its slots;
          - `launch`: open the keys, spawn, Bootstrap, then the `Ready`
            check. Each public key must match the definition: the
            receiver's key, or the originator's, for this agent;
          - abandoning pending reservations on a binding's write channels;
          - the relay: one thread per broker serving `CallbackServer`, with
            a broker-time deadline that excludes time spent in callbacks,
            and a binding resolver *pinned* to the launch identity. A
            rewired host is not served as a different agent by the old
            broker. The relay only queues writes to the broker, to a
            writer thread, so a broker that stops reading is caught by
            the deadline rather than holding the relay.
          - `VerifiedExecutable` takes an optional **read gate** (issue
            22659), asked before each read it makes while hashing. It can
            delay or fail a read and never sees or supplies bytes, so it
            cannot make a binary pass. Tests use it to stall the hash.
          - Residuals, recorded:
            - The `Ready` check cannot see a wrong *channel master key*:
              it has no public half. A broker with a wrong one publishes
              messages that receivers cannot open, a denial of service
              against its own channel. Follow-up: a key-check value (an
              HMAC of the key) stored in the definition and reported in
              `Ready`.
            - Between `verify()` and `execveat`, the binary can be
              rewritten in place only by root or by the daemon's own
              user. That user can already read every key file, so this
              gains them nothing. Follow-up, if wanted: execute a sealed
              `memfd` copy of the verified bytes. The hash covers the
              broker binary only; its interpreter and shared libraries are
              the system's.

        **2b, supervisor wiring, behind `[hosts.broker]`.**
        - The broker is verified and launched on its relay's thread, off the
          daemon's control-plane lock (issue 22659), and the supervisor does
          not wait for it or for its Ready (issue 22645): the host's process
          is spawned without waiting for the broker and is offered its secure channel only after
          Ready has passed (D18R). The host's end ends the
          broker; the broker's end, or a violation, ends the host. Both are
          killed and reaped.
        - At most one live broker per agent, and per writable channel: a
          relaunch waits until the old relay thread has joined. Only then does
          the new relay thread abandon pending reservations (issue 22681).
        - The agent package is verified on a preparation thread, off the lock
          (issue 22681). The host is spawned by a later `start`, under the
          lock, after the bindings are read (D18R). The host's own
          verification against the registered digest is unchanged.
        - The relay thread answers the host itself, through a shared host
          link (the secure channel and the writer behind one lock). So a
          channel operation does not wait for the next refresh.
        - Non-channel requests stay with the in-daemon dispatcher.
        - Without `[hosts.broker]`, today's path is unchanged.
        - The table is `executable` plus `sha256`, both required. The
          digest is the trust anchor, so a table without one is refused.
          The daemon verifies the binary at startup, so a wrong one stops
          the daemon rather than every launch. The launcher verifies it
          again before each launch, through the descriptor it executes, on the
          thread that then executes it (issue 22659). The hash is not cached:
          the open descriptor fixes *which* file runs, not its bytes, which
          root or the daemon's user could rewrite in place after startup.
        - The broker's key table is `[data_plane] channel_keys`, slot for
          slot. The daemon opens none of those files for the broker: the
          launcher opens one agent's files when it launches that agent's
          broker. In 2b the daemon still provisions the same keys for its
          own path; 2c removes it.
        - Off Linux, `[hosts.broker]` is refused at startup (S-P3). That
          is not the open 2c decision below, which is about
          `channel_keys` *without* `[hosts.broker]`.
        - Tested end to end in `chief-of-staff-broker-e2e`, on Linux: the
          supervisor, the real broker serve loop and a scripted host, as
          three processes.

        **2c, the flip.**
        - `channel_keys` requires `[hosts.broker]`.
        - `ExactChannelKeyAuthority` and the in-daemon channel operations
          are removed.
        - Behaviour change, fail-closed: a host bound to a channel with no
          configured keys fails to launch, rather than failing each
          channel request.
        - **Owner's decision (2026-10-12): refuse.** Off Linux, where no
          verified broker launch exists yet, `channel_keys` is refused at
          startup (S-P3). There is no in-daemon fallback on any platform.
          macOS gains channels with P2.7b, and Windows with step 8.

        **How.**
        - *The daemon.* A non-empty `channel_keys` without `[hosts.broker]`
          stops the daemon at startup (`ChannelKeysNeedBroker`). Off Linux
          `[hosts.broker]` is itself refused (`BrokerUnsupported`), so
          there `channel_keys` cannot be configured at all. The daemon
          opens no channel key file: authority provisioning keeps only
          the model providers, and `compose_channel_brokers` is public so
          a test composes the brokers exactly as the daemon does.
        - *The data plane.* `ChannelKeyAuthority`,
          `ExactChannelKeyAuthority` and the service's receive, publish
          and acknowledge are deleted. A channel request that reaches the
          service anyway is answered `Unauthorized`. In production none
          can: the next rule stops such a host before it runs.
        - *The supervisor.* `refusing_unbrokered_channels()` makes a
          host whose launch bindings name any channel fail to launch
          (`ChannelsNeedBroker`) unless channel brokers are configured.
          The orchestrator always sets it. With brokers configured, a
          channel with no key slot already fails the broker's launch
          (`slots_for`), so in both cases the host never runs. The
          supervisor's own tests, which answer channel requests through
          the manual adapter API, leave it unset.
        - *One broker body.* `chief-of-staff-agent-broker`'s library
          exports the process entry point (`run_inherited`), so the
          production binary and each test fixture binary are one call.
        - *Tests.* The weather reference agent (P1.5) and the level-one
          host's production-composition test now run their channels
          through a real, confined broker, and assert one ran. Off Linux
          they show the composition refusing instead, until P2.7b brings
          the broker to macOS.
          (P2.7b: they now run through a broker on macOS as well.)

        **Status: done.** No channel key's bytes reach the daemon process
        on any platform (the launcher opens each key file only to pass its
        descriptor to the broker), and no host bound to a channel runs
        without its broker.

        Review notes, recorded:
        - `process::run_inherited` is a safe function that adopts
          descriptors 3..3+n. It is sound only as the whole of `main` in a
          process the launcher exec'd, which its documentation says. The
          library is `deny(unsafe_code)` so that this one module can
          allow it, and a unit test keeps any other `allow` out.
        - The host crate's test broker is behind the `test-broker`
          feature, so a release build or `cargo install` of the host does
          not produce it.
     3. **P2.6d-3:** the broker's sandbox plan (Linux, P2.4 applier):
        - its key descriptors and its pipes, nothing else;
        - no network;
        - no exec, ever (S-K6).

        At start it refuses to serve unless every never-grantable
        directory is mode 0700, which is what P2.6c's link check relies on.
        From here, S-I5's per-agent claim holds on Linux.

        **How.** The broker is launched by the P2.4/P2.5 applier, under a
        deny-all Linux plan: a manifest with no capabilities. So it gets
        exactly what a compiled agent with no grants gets:
        - Landlock: its own executable, its loader, the shared libraries,
          `/dev/null` and `/dev/urandom`, and nothing else. It cannot open
          another agent's key file, or its own, by path. No TCP, and no
          abstract unix sockets or signals outside its domain.
        - seccomp: the compiled-agent allowlist. No `socket`, no new
          processes, no `ptrace` or `process_vm_readv`, no `kill`.
        - exec once (S-I4d's second option): the one `execveat` that starts
          it, then `ENOSYS` for every exec, and the seal.
        - the shim's checks and the launch probes, as for any agent.

        Three changes to the applier make that possible:
        - **Prepared from the verified descriptor.** The confinement is
          built from a duplicate of `VerifiedExecutable`'s descriptor, not
          by opening the path again. The bytes that were hashed are the
          bytes that are parsed for `PT_INTERP`, given the Landlock rule,
          and executed. The launcher re-verifies before each launch, as in
          2a.
          The descriptor is read positionally (`pread`, never `read`), so
          its shared file offset is untouched and one verified program can
          be prepared any number of times.
        - **Inherited descriptors.** `apply` with a list of descriptors
          places them at 3..3+n in the child, and only there:
          - the parent first duplicates each one close-on-exec to a high
            number, so the shim's survivor check passes and nothing the
            hook uses can sit in a target slot when it is needed;
          - the hook installs everything and runs the probes first, all of
            which may still fail with an error;
          - only then does it `dup2` the keys onto 3..3+n, which clears
            close-on-exec on exactly those, and execs. A failure after the
            first `dup2` exits 127, because std's exec-error pipe may have
            been in a target slot (as in 2a).
          - at most 64 descriptors, so the targets stay far below the high
            numbers.
          This replaces 2a's `isolate_and_exec`, which is removed.
        - **Core dumps.** The broker suppresses its own core dumps after
          exec, because exec resets dumpability. seccomp allows
          `prctl(PR_SET_DUMPABLE, 0)` and `PR_GET_DUMPABLE`, for every
          confined process: both can only make it less inspectable. Any
          other `PR_SET_DUMPABLE` value is still a kill.

        **The 0700 check is the launcher's.** Divergence from the text
        above, which says the broker checks. The confined broker holds no
        paths and could only `stat` them; the launcher knows them. So
        before every broker launch it refuses unless each never-grantable
        directory exists, is a directory, is owned by the daemon's user,
        and grants nothing to group or others (`mode & 0o077 == 0`). The
        set is the directories that hold secrets: the vault's storage
        directory and the directory of each configured channel key file.
        The broker's and the shim's own directories are not in it: what
        protects those binaries is S-K1's not-writable-by-others check and
        the digest.

        **Status: done on Linux.** The launched broker reports
        `NoNewPrivs: 1` and `Seccomp: 2`. Holding inherited keys, it cannot
        open another key file by path (`EACCES`), and `socket` or a fork
        kills it (`SIGSYS`). A secret directory open to group or others
        refuses the launch.

        **Residuals, recorded.**
        - The broker can still `stat` any path (Landlock mediates opening,
          not lookup), as an agent can.
        - A secret directory that does not exist yet is skipped, and checked
          at the first launch after it appears. The daemon also runs the
          check at startup, so a layout that would refuse every launch
          (a home directory of 0755 holding the KEK, a symlink on the path)
          stops it there with one error.
        - Off Linux there is no broker launch at all yet (2b refuses
          `[hosts.broker]`).
     4. **P2.6d-4:** non-channel requests (completions and tools) are
        served on a worker thread, off the refresh path.

        **How.** Each host gets one dispatch worker when a dispatcher is
        configured. A request the budget admits, and that is not a channel
        operation for a broker, is handed to that worker; the supervisor's
        thread goes straight back to the other hosts. The worker calls the
        dispatcher and answers through the shared host link, exactly as a
        broker's relay does (2b): encrypting and queueing under one lock,
        so frames still reach the host in sequence order.
        - One outstanding request per host is all the control protocol
          allows, so the worker's queue holds one.
        - A request with the worker is not offered to the manual adapter
          API, as for one with the broker.
        - If the worker cannot answer (the host stopped reading, or the
          dispatcher returned a response that does not answer the
          request), it records the fault on the link; the next refresh
          ends the host with that error, as the synchronous path did.
        - The host's end drops the worker's queue. A dispatch already
          running finishes on its own (it is bounded by the dispatcher's
          own timeouts) and then finds the link closed. A request queued
          just before the end is not dispatched.
        - A restart waits until the previous incarnation's dispatch has
          finished (`DispatchBusy`; the reconciler retries), so a host
          restarted while its dispatcher hangs cannot pile up workers.
        - A dispatcher that panics ends its host rather than leaving it
          waiting forever.

        **Status: done.** A host waiting on a slow dispatch no longer
        holds the supervisor: another host's requests and heartbeats are
        served meanwhile (tested with a dispatcher that blocks until
        released).

        **Tool deadlines (#22545).** A tool handler is synchronous and
        cannot be stopped from outside, so a hung one used to hold its
        host's dispatch worker for ever. The daemon, the application
        boundary that may own threads, enforces each tool's timeout:
        - **Deadline.** Every model-tool call, smart-home and agent tools
          alike, carries `deadline_at = requested_at + timeout_seconds *
          1000` (saturating, Unix ms). A definition with no
          `timeout_seconds` gets 60 s, which is above every timeout declared
          by a tool the daemon offers (the longest is `net.fetch`'s 45 s).
          Handlers see it as `ToolExecutionContext::deadline_at`, and
          `net.fetch` takes the earlier of it and its own 45 s (D18V V-R5).
        - **Bounded pool.** The call runs on one of a fixed number of tool
          workers, shared by all hosts: `[data_plane] tool_workers`, 16 by
          default, 1 to 256. The dispatch worker waits for it no longer than
          the timeout.
        - **Abandoned results.** A call still running at its deadline is
          answered `ToolTimeout` (`details.reason = "deadline_exceeded"`).
          The handler keeps running and what it returns is dropped, never
          delivered. Its worker rejoins the pool when it returns.
        - **Refusal when full.** With every worker busy, a new call is
          refused at once and never run: `ToolConflict`
          (`details.reason = "tool_workers_busy"`), the kind already used
          when a bounded resource such as the lease table is full. Not
          `ToolTimeout`, which would leave open whether the call happened.
          Nothing is queued and no thread is added.
        - **Panics.** A handler that panics gives the host an internal
          failure for that call, and the worker survives. (The host is no
          longer ended for it: the panic is no longer on its dispatch
          worker.)

        **Residuals, recorded.**
        - `ToolTimeout` does not mean nothing happened. A call with side
          effects may complete after it, and records its handler writes
          itself (the smart-home authorization audit) then show the late
          outcome.
        - `CancellationToken` is a plain copied flag that nothing outside
          the handler can set, so a timed-out handler is not asked to stop.
        - The system DNS lookup in `net.fetch` cannot be interrupted. The
          caller gets its answer on time, but a hung resolver keeps one tool
          worker occupied until the operating system gives up.
        - The pool has no per-host share. One host whose calls hang can fill
          it, after which every host's tool calls are refused until a
          handler returns. The same holds for handlers queued on one lock,
          such as the smart-home controller's.
7. **macOS Seatbelt** (Tier A). macOS has none of the three things the
   Linux applier (steps 4 and 5) is built on:
   - there is no `execveat`, so every exec is by path;
   - Seatbelt is installed by `sandbox_init`, which compiles its profile
     and so allocates. A forked child of the multi-threaded supervisor may
     make only async-signal-safe calls, so it cannot install a profile
     between fork and exec;
   - there is no listener that could allow exactly one exec.

   So the install happens in a fresh process image: **the Seatbelt shim**,
   a small binary of our own, pinned by SHA-256 like the broker.

   ```text
     supervisor                         shim (fresh image)        agent
     ---------------------------------  ------------------------  ---------
     MacosConfinement::prepare_verified
       re-verifies shim and agent
       checks paths and grants
       builds the profile (a String)
     apply(&mut command)
       checks the environment
       captures argv and envp, with
       the instructions (profile,
       agent and grant inodes, fds)
       parks inherited fds
     spawn ── fork, isolate,
              execve(shim) ──────────►  places inherited fds
                                        checks its environment
                                        RLIMIT_CORE = 0
                                        same inodes?
                                        sandbox_init(profile)
                                        launch probes (S-P4)
                                        only 0-2 (+ keys) open?
                                        same inodes?
                                        execve(agent) ──────────► first
                                                                  instruction,
                                                                  confined
   ```

   Seatbelt applies to the whole process and survives exec, so the agent's
   first instruction runs under the profile (S-I4c). Any failure in the
   shim exits 127 without exec'ing (S-P3).

   **The profile.** It starts `(deny default)` and allows only these:

   ```text
     operation                     on
     ----------------------------  ---------------------------------------
     process-exec                  the agent's canonical path (literal)
     file-read*, file-map-exec.    the agent; /usr/lib; /System/Library;
                                   /System/Volumes/Preboot/Cryptexes/OS;
                                   /System/Cryptexes/OS;
                                   /private/preboot/Cryptexes/OS
                                   (dyld and its shared cache, under
                                   each name Seatbelt may resolve it to)
     file-read-data                /dev/urandom, /dev/random
     file-read-data, -write-data   /dev/null
     file-read-metadata            any path (dyld stats its search paths)
     file-read-data                the directory / itself, not beneath it
                                   (dyld opens it to find its cache)
     sysctl-read                   a fixed list of hw.* and kern.* names
                                   (CPU count, page and cache sizes, OS
                                   version; kern.bootargs and
                                   security.mac.lockdown_mode_state,
                                   without which dyld halts on macOS 26),
                                   and hw.optional.*
     signal, process-info*         the agent itself only
     each Direct fs grant          file-read-data or file-write-data on
                                   its literal path
   ```

   Everything else is denied: `mach-lookup` and `mach-priv-task-port`
   (S-I5's macOS row), `process-fork`, `process-info*` for any other
   process, `network*` (every net grant is brokered), `ipc-posix*`,
   `iokit-open` and every other path. Every other sysctl is denied too:
   `kern.proc.*` lists every process, and `kern.procargs2` reads the argv
   and environment of any process of the same user, the supervisor's
   among them (review round 1). On macOS 26 the default deny alone did
   not refuse `kern.procargs2` or `proc_pidpath` on another process (CI,
   P2.7a), so the profile ends with explicit denials of both,
   `(deny process-info* (target others))` and
   `(deny sysctl-read (sysctl-name-prefix "kern.proc"))`, last so that
   they win.

   **Grants.** A Direct grant must name an existing regular file through
   no symlink, as on Linux. It must not be the agent or the shim, and a
   write grant must not lie under a system library directory. Its literal
   is the canonical path, compared byte for byte, because Seatbelt matches
   resolved paths (`/var` is `/private/var`).

   Linux pins a grant to an inode (the Landlock rule is added on a
   descriptor). Seatbelt matches by path for the agent's whole life, so
   on macOS what matters is who can put a different file at that path
   (review round 1). A grant therefore gets the executables' path rules
   below, and its file must also be owned by root or the supervisor's
   user and writable by no one else. The shim re-checks each grant's
   `(dev, ino)` with the agent's.

   **Exec by path, pinned to an inode.** The supervisor re-verifies the
   agent's digest through its descriptor when it prepares the
   confinement, which a launcher does for every launch. The path is what
   runs, so it also checks that:
   - the path is canonical;
   - the path names the same `(dev, ino)` as the hashed descriptor;
   - every directory above it is owned by root or the supervisor's user
     and is writable by no one else, unless it is sticky. "Writable" is
     judged by the mode bits and by the ACL, on sticky directories too
     (an ACL `delete_child` is honoured before the sticky bit): an
     `allow` entry, inherited or not, granting `add_file`,
     `delete_child` or any other change refuses;
   - it lies on a local APFS or HFS volume that honours ownership. On a
     volume that ignores ownership, every file reads as the caller's; on
     FAT-family volumes a replaced file can reuse an inode number.

   The shim checks the `(dev, ino)` again immediately before `execv`.
   The same rules apply to the shim's own path.

   **The launch probes (S-P4).** After `sandbox_init`, the shim requires
   a denial (`EPERM`, or `EACCES`, which is not ambient either) from two
   operations that succeed or fail differently without the profile:
   - reading its own executable (which the supervisor just hashed, so
     the read is permitted without the profile);
   - a TCP connect to `127.0.0.1:1` (`ECONNREFUSED` without the profile).

   Any other outcome exits 127. The profile's full coverage is checked in
   CI by a probe agent on `macos-latest`.

   **Descriptors and the environment.**
   - `apply` captures argv and the environment, as on Linux, and the
     child's hook execs the shim with exactly those. Changes to the
     command afterwards do not reach the shim. A refused command is
     poisoned, so spawning it anyway fails.
   - Spawn isolation (step 2) marks every descriptor above 2 close-on-exec.
   - For a broker, `apply_inheriting` parks the key descriptors as
     close-on-exec duplicates, and closes the caller's copies. (Not at a
     high floor: macOS's default soft descriptor limit is 256.) The
     hook clears close-on-exec on exactly the parked ones. The shim moves
     them to 3..3+n and closes the parked copies.
   - Just before the exec, the shim lists its open descriptors
     (`proc_pidinfo`, `PROC_PIDLISTFDS`) and refuses any it was not told
     about. A list too long to read refuses too.
   - The environment's closed set is Linux's (`GRANTABLE_ENVIRONMENT`):
     no `DYLD_*`, ever. The supervisor checks it, and the shim checks its
     own environment again.

   **Residuals, recorded.**
   - *Exec by path.* Between the shim's last inode check and `execv`,
     the path can be swapped by anyone able to write its directory. The
     directory rule leaves only root and an unsandboxed process of the
     supervisor's own user, which already equal the supervisor.
   - *Re-exec.* The agent may exec its own image again, under the same
     profile. That gives it nothing it did not have.
   - *Metadata.* `stat` (and `readlink`) of any path answers, as on
     Linux: dyld stats its search paths.
   - *dyld before the shim's `main`.* A `DYLD_*` variable would load code
     into the shim before it can check anything. The supervisor never
     passes one. Signing the shim with the Hardened Runtime makes dyld
     ignore them, and is recommended for release builds.
   - *Deprecated API.* `sandbox_init` with a profile string is
     deprecated and undocumented, as recorded above. It is what
     `sandbox-exec` and production browsers use.
   - *Task ports.* The Hardened Runtime without `get-task-allow` (S-I5)
     is a signing property of the release build, and is not checked at
     launch.

   Sub-steps:
   1. **P2.7a:** the shim, `chief-of-staff-macos-sandbox`'s
      `MacosConfinement`, and `VerifiedExecutable` on macOS. Tested on
      `macos-latest`: a probe agent proves each denial, and that a
      Direct grant is readable while its neighbour is not.
   2. **P2.7b:** the broker on macOS. The launcher confines it through
      `MacosConfinement::apply_inheriting`, and the daemon accepts
      `[hosts.broker]` on macOS with the shim pinned in its config. The
      broker end-to-end test runs on `macos-latest`.

      **How.**
      - *Config.* `[hosts.broker]` gains `seatbelt_shim` and
        `seatbelt_shim_sha256`. They come as a pair: one without the
        other is refused when the config is read, on every platform.

        ```toml
        [hosts.broker]
        executable = "~/.chief-of-staff/bin/chief-of-staff-agent-broker"
        sha256 = "<64 hex>"
        seatbelt_shim = "~/.chief-of-staff/bin/chief-of-staff-seatbelt-shim"
        seatbelt_shim_sha256 = "<64 hex>"
        ```

        On macOS the pair is required: `[hosts.broker]` without it stops
        the daemon at startup (`BrokerShimMissing`), since there is no
        confined launch without the shim. On Linux the shim is not
        opened; the Linux applier needs none.

        The shim is as trusted as the broker. It runs unconfined while it
        holds the parked key descriptors, until its `sandbox_init`, so its
        digest is a trust anchor on the same footing as the broker's.
      - *The program.* The launcher takes a `BrokerProgram`. On Linux it
        holds the verified broker. On macOS it holds the verified broker
        and the verified shim. The shim is refused when it is the broker,
        by inode or by digest: a copy of the broker pinned as the shim
        would ignore the instructions and run unconfined, holding the
        keys. Both paths are checked at startup against the applier's path
        rules, as every launch checks them, so a layout that would refuse
        every launch stops the daemon once (`BrokerShim`). Elsewhere no
        value of it can exist, so `launch` cannot be reached and
        `[hosts.broker]` is still refused (`BrokerUnsupported`).
      - *The launch.* It takes the Linux steps in the same order. First
        the secret directories are checked and the key slots computed.
        Then `MacosConfinement::prepare_verified` runs, with a plan of no
        capabilities for `OsFamily::Macos`: it re-verifies both binaries
        and builds the profile. The key files are opened next, and
        `apply_inheriting` places them at 3..3+n. The broker is spawned,
        sent Bootstrap, and its Ready is checked. The profile grants
        nothing beyond the base. The broker reads its own image and the
        system libraries, holds its keys and its pipes, and can open no
        other file by path. It has no network and cannot fork, and exec
        is limited to its own image (the re-exec residual above).
      - *Tests.* `chief-of-staff-broker-e2e` runs on `macos-latest`. It
        uses a shim fixture binary, the macOS crate's own shim body
        under another name, pinned by digest like the broker. The
        weather reference agent and the level-one host's
        production-composition test run their channels through a real
        broker on macOS too, through the host's `test-broker` shim
        fixture. The Linux-only assertions, `NoNewPrivs` and the seccomp
        mode, stay Linux-only.
8. **Windows AppContainer** (Tier A). The expensive one; schedule accordingly.

   Windows has an OS principal per agent for free, and the kernel checks it
   on every access, so there is no filter to install and no shim to run.
   What it lacks is a way to say any of this through Rust's `Command`:
   `PROC_THREAD_ATTRIBUTE_*` needs `STARTUPINFOEXW`, and std's support for
   it (`raw_attribute`) is unstable. So the applier creates the process
   itself, with `CreateProcessW`, and owns the child it returns.

   ```text
     supervisor                                        agent
     ------------------------------------------------  ----------------
     WindowsConfinement::prepare_verified(plan, agent, agent_id)
       re-verifies the agent through its held handle
       the path is canonical and names that handle
       the AppContainer SID for agent_id
       an ACE: that SID may read and execute the image
     spawn(argv, env, stdin, stdout)
       a job: kill-on-close, one process, UI limits
       CreateProcessW(SUSPENDED, attributes below)
       launch checks (S-P4), from outside:
         token is AppContainer, LPAC, that SID,
         no capabilities, Low integrity
         the process is in the job
         its mitigation policies are the ones set
         its image is the file whose handle is held
       ResumeThread ───────────────────────────────►  first
                                                       instruction,
                                                       confined
   ```

   Nothing of the agent runs before the checks pass: the process is
   created suspended, so not even its loader has run. It is created
   detached, with no console: a console needs a console host, which
   Windows starts as a child of the agent, in its job and under its
   policies, all of which forbid one. Any failed check
   terminates it through the job and refuses the launch (S-P3).

   **The attributes.** One `PROC_THREAD_ATTRIBUTE_LIST` carries them all:

   ```text
     attribute                       value
     ------------------------------  -----------------------------------------
     SECURITY_CAPABILITIES           the agent's AppContainer SID, no
                                     capabilities: no network, no
                                     library or device access
     ALL_APPLICATION_PACKAGES_POLICY OPT_OUT: a less privileged AppContainer
                                     (LPAC), so ALL APPLICATION PACKAGES
                                     (S-1-15-2-1) grants nothing (S-I5)
     HANDLE_LIST                     stdin, stdout, stderr (NUL), and the
                                     handles passed on (S-I3); nothing else
     JOB_LIST                        the job, so the process is in it from
                                     its creation
     CHILD_PROCESS_POLICY            RESTRICTED: it can create no process
     MITIGATION_POLICY               (DEP and SEHOP for a 32-bit agent),
                                     bottom-up and high-entropy
                                     ASLR, terminate on heap corruption,
                                     strict handle checks, no extension
                                     points, no dynamic code, no remote or
                                     low-label images, system32 first, no
                                     non-Microsoft DLLs, no non-system fonts
   ```

   **The job** has `KILL_ON_JOB_CLOSE`, an active-process limit of one,
   `DIE_ON_UNHANDLED_EXCEPTION`, and every UI restriction (desktop,
   display settings, exit, global atoms, user handles, clipboard, system
   parameters). The supervisor holds the only handle to it, so dropping
   the child kills the agent and anything it could have started.

   **The principal (S-I5's Windows row).** Each agent gets its own
   AppContainer SID, derived (`DeriveAppContainerSidFromAppContainerName`)
   from the name `chief-of-staff.<32 hex digits>`: the first 16 bytes of
   SHA-256 over the attested `agent_id`. The derivation is deterministic,
   so an agent has the same principal on every launch, and two agents
   share one only through a SHA-256 collision. A profile
   (`CreateAppContainerProfile`) gives the agent a storage folder under
   `%LOCALAPPDATA%\Packages` and a registry key, both writable by its SID
   and kept across runs, which is persistent state S-I1 does not allow.
   But `CreateProcessW` needs one: it looks the SID up among the
   registered profiles and fails with `ERROR_FILE_NOT_FOUND` otherwise
   (seen on windows-2025; an earlier draft of this step said the kernel
   needed only the SID). So the profile exists only around the creation:
   registered just before `CreateProcessW`, removed (folder and key with
   it) while the agent is still suspended, before any check and before its
   first instruction. The process keeps its container through its token.
   After the removal, the storage folder Windows reported for the profile
   must be gone (`DeleteAppContainerProfile` can succeed and leave storage
   it could not delete). A removal that fails, or leaves the folder, ends
   the agent unrun. Only a process with the agent's SID could write to the
   profile while it exists, so the supervisor runs at most one instance of
   an agent at a time: a spawn claims the agent's name, and the claim is
   released only once that instance has exited (one that does not exit
   within ten seconds of being ended keeps it for good). The
   register-create-remove span is serialized within the supervisor, so one
   creation never loses its profile to another's removal. A profile found
   already registered was left by an earlier spawn whose removal failed,
   or by a crash inside that span; it is removed like a fresh one.

   **Exec by path, pinned to a held handle (S-K1).** `CreateProcessW` takes
   a path, never a handle. So:
   - `VerifiedExecutable` on Windows opens the file sharing read only, so
     no one can write, rename or delete it while it is held. It does not
     follow a reparse point at the last component and refuses one, and it
     refuses anything but a regular file. Its digest is checked through
     the held handle at open and before every launch.
   - The share mode keeps out handles opened while it is held, not a
     writable mapping someone made earlier. So, as the Unix owner and mode
     rule does, the file must be owned by this user, Administrators, SYSTEM
     or TrustedInstaller, and its access list may give no one else any
     write-class right (write or append data, delete, change the list or
     the owner, generic write or all). A file with no list is refused.
   - The path must be canonical: exactly the final path of the held handle
     (`GetFinalPathNameByHandleW`), case included.
   - After the suspended creation, the child's image name
     (`QueryFullProcessImageNameW`, the path the image was opened by) and
     the held handle's final path must both still equal the verified path.
     The held file cannot be renamed, and a directory above it cannot be
     renamed while it is open without delete sharing; these checks confirm
     that the path led to the held file at the creation.

   **Reading its own image.** An LPAC token cannot read a file merely
   because ALL APPLICATION PACKAGES may. The applier adds one ACE to the
   agent's image: its AppContainer SID may read and execute it. The ACE
   is removed once the agent has exited (issue 22162; it used to stay, one
   per agent id, on a broker binary that every agent's broker shares).
   Removal names one SID, so it leaves the entries of brokers still
   running from that image, whose SIDs differ.
   It is added by reading the list, adding to it and writing it back
   through a handle reopened from the held one, never by path. That
   read-modify-write is serialized within the supervisor, so two agents
   prepared at once from one image never drop each other's entry.
   The working directory is the system directory, which ALL RESTRICTED
   APPLICATION PACKAGES (S-1-15-2-2) may read.

   **LPAC, as the launch check reads it.** `TokenIsLessPrivilegedAppContainer`
   cannot, by inference, be queried on windows-2025 (an unlabelled
   `ERROR_INVALID_PARAMETER` from the launch check, which every token query
   now labels). What makes a token LPAC is its `WIN://NOALLAPPPKG` security
   attribute, which access checks consult to leave out ALL APPLICATION
   PACKAGES, so the check reads `TokenSecurityAttributes` for it when the
   information class is refused. Any other failure refuses the launch.

   **The environment** is the closed set of the macOS applier: only names
   set on the command, each in the grantable set, with plain values. It is
   passed as an explicit Unicode block, never inherited. The applier adds
   two names Windows needs: `SystemRoot`, which its own libraries read,
   and `LOCALAPPDATA`, without which `CreateProcessW` refuses an
   AppContainer (`ERROR_ENVVAR_NOT_FOUND`, seen on windows-2025). The
   latter is set to the container's own `AC` folder, where Windows is
   reported to point it in any case, and which is removed before the agent
   runs; Windows may point `TEMP` and `TMP` there as well.

   **Direct grants (P2.8c).** Only a `Direct` `fs:read` of one exact file
   is expressed. Each is an allow ACE on that file for the agent's
   AppContainer SID. Every other `Direct` rule refuses the launch
   (`Unsupported`), never runs without it:
   - *Create, delete and list* would need rights over a whole directory,
     as on Linux and macOS.
   - *Write* is refused on Windows for a reason of its own. An
     AppContainer token is Low integrity, and the default no-write-up
     policy refuses a write to an ordinary (Medium) file whatever its
     list says. Expressing the grant would mean lowering the file's
     label to Low for the agent's life. Every Low-integrity process of
     the user whose list entries already admit it could then write the
     file too. If the supervisor died, the label would stay lowered. So
     a write stays brokered on Windows (step 6). Lowering the label would
     be a decision of its own, recorded if ever taken.

   Each grant is checked when the confinement is prepared. The file is
   opened, and that handle is held from then until the agent has exited:
   - It is opened for reading, sharing read and write but **not delete**,
     with the last component's reparse point not followed. While it is
     held, the file cannot be renamed or deleted, and no directory above
     it can be renamed, so the path names this file for the agent's whole
     life. Its owner may still write it, as on macOS.
   - It must be a regular file and not a reparse point. A directory, a
     junction, a symbolic link, a device or a reserved name (`NUL`,
     `COM1.txt`) is refused. A device has no final path, which the next
     check needs.
   - The path must be exactly the handle's final path, case included, as
     the image's must.
   - The executable's owner and access-list rule applies:
     - the owner must be the user, Administrators, SYSTEM or
       TrustedInstaller;
     - no one else may hold any write-class right.

     This is macOS's "owned by root or this user and writable by no one
     else". Who can change the file matters, because the grant lasts as
     long as the agent does.
   - It must not be the agent's own image. Identity is compared by volume
     serial number and file index, so a hard link to the image is the
     image.
   - The rest of S-I6's never-grantable set (the vault, the audit log,
     the shim, the broker, the plan files) is the supervisor's to check
     at step 9, as on Linux. Only it knows those paths.

   *The ACE.* One per grant:
   - it names the agent's SID, with read rights (`FILE_GENERIC_READ`),
     never execute, and is not inheritable;
   - it is added before `CreateProcessW`, by the image's
     read-modify-write, through a handle reopened from the held one and
     under the same lock;
   - it is merged into the SID's allow entry if one is there already
     (`GRANT_ACCESS`), so granting twice leaves one entry;
   - the list is written back with its protection as it was. A protected
     list, such as an owner-only file's, must not start inheriting its
     directory's entries;
   - a list that cannot be changed refuses the launch, for example a
     file whose owner is SYSTEM;
   - after it is written, the owner and access-list rule is checked
     again on the held handle. Writing a list back re-applies its
     directory's inheritable entries, which the check at preparation
     never saw. A file someone else may now write refuses the launch,
     and the grant is taken back.

   *Removal.* Once the agent has exited, every explicit ACE naming its
   SID is removed from each granted file, under the same lock. "Exited"
   means the child's drop has ended its job and seen the exit, or a
   spawn failed after the ACEs were added. If the process has not exited
   within the drop's ten seconds, the ACEs are removed anyway: removing
   access early only denies more. The image's ACE is removed with them.

   *The grant ledger (issue 22162).* A supervisor that dies while the
   agent runs cannot remove anything, and a removal can fail. The SID is
   the same on the next launch, so a later run could read a file its plan
   no longer grants. A file's list cannot be searched for by SID across a
   disk, so the applied grants are recorded:
   - **Where.** One record per AppContainer name, in storage the
     supervisor injects (`GrantLedgerStore`); the applier opens no file for
     it. The daemon uses its state storage: namespace
     `chief-of-staff/windows-grants`, key the container's name. It builds
     the store itself (`StorageGrantLedger`) and gives the launcher only
     that, which reaches no other namespace.
   - **Format.** UTF-8 text: the line `chief-of-staff-grants 1`, one drive
     path per line (sorted, no repeats, both checked on reading), then
     `end <number of paths>`; at most 64 KiB. A path is `X:\` and names: no
     `.` or `..` component, no `/`, no other `:` (so no alternate data
     stream).
   - **Network drives.** A drive letter may name a share, so the letter's
     type is asked (`GetDriveTypeW`) before the ledger's code opens a path. A
     remote drive, or one of unknown type, is not opened and counts as a
     removal that failed. This checks only the letter (residuals).
   - **Order.** A path is saved before its ACE is added, and leaves the
     record only once the file there is opened and the SID has no entry on
     it, read back.
   - **One writer.** Every save is conditional on the revision last read or
     written (`if_revision`, or `if_absent` for a first record). A record
     someone else changed or removed is read again, reported, and never
     written over; the launch is refused. The condition is atomic only within
     one process, so **one daemon per state directory is assumed**: the daemon
     takes no single-instance lock, and a second daemon on the same directory
     can lose a recorded path.
   - **Reconcile at preparation.** After claiming the agent, and before
     granting anything, the applier removes the SID's explicit allow
     entries from every recorded path and every path the plan grants (the
     image included), so the SID then holds exactly what this launch adds,
     with exactly those rights.
   - **A corrupt record**, one of another version, or one over 64 KiB,
     refuses the launch and is left as it is. It is never read as empty.
     The operator recovers it (below).
   - **A removal that fails** keeps its path in the record.
     `ConfinedChild::release` returns the failure; a drop cannot, so the
     next preparation retries, and refuses the launch (`Revoke`) while it
     still fails: an agent never starts with more than its plan. The
     broker launcher releases every broker it ends, and the supervisor
     reports a failure (`BrokerRevoke`); a refused launch is `BrokerLedger`
     or `BrokerStaleAccess`, and `LaunchError::Confinement` names the
     container, and the path or namespace.
   - **A path with nothing at it** (the file, a directory or the drive is
     missing) does not block, and is kept; recorded paths whose file was
     renamed away cannot be swept until it returns to the same path;
     file-identity tracking is a follow-up. So the record grows by one path
     for each distinct path left empty, such as one per broker image version,
     until it is over 64 KiB and the launch is refused (recovery below).
   - A recorded path no longer held is opened for its access list alone,
     with a reparse point not followed. Only this SID's entries are ever
     removed, so a record that was tampered with can only take access away.

   *Recovering a ledger record.* Needed when a launch is refused for the
   ledger (corrupt, too many paths, or unreadable):
   1. Stop the daemon.
   2. Find the record. It is under the daemon's state directory, in the
      storage namespace `chief-of-staff/windows-grants`, key the container's
      name (`chief-of-staff-broker.<32 hex>`, named in the refusal). The
      file storage hex-encodes both: the file is
      `<state dir>\63686965662d6f662d73746166662f77696e646f77732d6772616e7473\<hex of the container name's bytes>`.
   3. Read it (a short binary header, then the text above) and keep a copy.
   4. Remove that one file, and no other.
   5. **Check by hand the access list of every file it named**
      (`icacls <path>`), and remove any entry for the container's SID. A
      removed record is read as "nothing recorded", so nothing else will.
      If the record was too damaged to read, check the broker image and
      every file any agent was granted.
   6. Start the daemon.

   *Residuals.*
   - A granted file, or a broker image, renamed or moved after its
     supervisor died keeps its ACE: the record names paths, not file
     identities. Its old path is kept; recorded paths whose file was renamed
     away cannot be swept until it returns to the same path; file-identity
     tracking is a follow-up.
   - A path is dropped when what is there now has no entry. So if a file is
     replaced at the same path, or the path is redirected through a junction,
     the path leaves the record, and the original file, if it still exists
     elsewhere, keeps its ACE.
   - The drive-type check covers only the drive letter: an intermediate
     symlink or junction to a share is still followed, and planned grant
     files are opened before the check.
   - The conditional write is atomic only within one process: the file
     storage does not make its `if_revision` check and rename one step across
     processes, and the daemon has no single-instance lock. One daemon per
     state directory is assumed; a second daemon on the same directory can
     lose a recorded path.
   - An agent that is never prepared again keeps what a crash left, until
     a sweep at daemon start exists. So do image ACEs added before the
     ledger, on agents not launched since.
   - The list is serialized only within this process. A second
     supervisor, or someone editing the list at the same moment, could
     restore an entry just removed, or drop one. The daemon is the only
     supervisor.
   - A deny entry naming the agent's SID is not a supported control.
     Granting merges with it, and removal does not restore it. What an
     agent may read is its plan's.
   - At step 9 the supervisor checks S-I6's never-grantable set. It must
     compare by file identity, as the image check here does, not by
     path: a hard link to the vault is the vault.
   - The file's owner can change its contents while the agent reads it,
     as on macOS. Linux pins the inode, but not the bytes.

   **Residuals, recorded.**
   - *A concurrent std spawn.* A handle on the list must be inheritable.
     std's `Command` spawns with `bInheritHandles=TRUE` and no list, so a
     std child created by another supervisor thread in the window could
     inherit one: the agent's stdin (and read what is sent to it), its
     stdout (and hold the supervisor's end-of-file back). The applier marks
     the handles immediately before its `CreateProcessW` and closes its
     copies right after. **Before 8b passes a broker's keys this way, every
     Windows spawn in the supervisor takes one spawn lock** (std's and this
     applier's; P2.8b-1), so the window holds no other spawn. It ends
     entirely when every agent spawn goes through this applier (step 9).
     Every std spawn in the daemon process takes it: the host, the
     broker launcher's, the approval helpers' (notification, biometric,
     hardware key), and the host runtime's verified Deno run (P2.8b-2).
     A new spawn site must too.
   - *One agent, two instances.* Two launches of one `agent_id` would share
     a SID, and processes of one AppContainer can open each other; either
     could also write into the profile the other's spawn registers. So a
     supervisor runs one instance of an agent at a time (above), claimed
     at preparation, since preparation removes the SID's entries. Before 8b
     a broker runs under a SID of its own (P2.8b-1: a `chief-of-staff-broker.`
     container over the agent's digest). The claim is per agent id, but
     the supervisor's busy check is per pipeline and agent. So a second
     pipeline's broker for the same agent, while the first runs, is
     refused (`BrokerLaunch`), never run beside it. A broker that does
     not exit within ten seconds of being ended keeps its agent's claim
     until the daemon restarts. Both fail closed, at the cost of
     availability.
   - *One supervisor per user.* The profile span and the one-instance rule
     hold within one supervisor process. A second supervisor, or any tool
     of the same user, managing the same agent's profile could make a
     creation fail (its profile removed early, `ERROR_FILE_NOT_FOUND`).
     A second supervisor running the same agent would also reopen the
     shared-SID window above, caught then only by the folder check (the
     profile's registry key is not re-checked). The daemon is the only
     supervisor.
   - *Old image ACEs.* Removed at release, and by the ledger at the next
     preparation after a crash (above).
   - *Grants.* Until 8c no `Direct` grant could run, and a plan with one
     was refused (`Unsupported`). From 8c a read grant runs (above), and
     every other `Direct` rule is still refused.

   Sub-steps:
   1. **P2.8a:** `VerifiedExecutable` on Windows, and
      `chief-of-staff-windows-sandbox`: `WindowsConfinement` and its
      `ConfinedChild`. Tested on `windows-2025`: a probe agent proves each
      denial against an unconfined control. The denials are files outside
      the agent, the network, processes, other processes' handles, the
      registry outside its container, inherited handles, and the token
      and policies themselves.
   2. **P2.8b:** the broker on Windows. Its key handles go on the handle
      list, and their values reach it in one environment variable. The
      supervisor-wide spawn lock and the broker's own SID come first (see
      the residuals). The daemon accepts `[hosts.broker]` on Windows, and
      the broker end-to-end tests run on `windows-2025`. In two parts, so
      that each piece is proven natively before anything depends on it:
      - **P2.8b-1, the pieces.**
        - *Owner-only key files on Windows.* `open_owner_only_secret`,
          `read_owner_only_secret_from` and `check_owner_only_directory`
          gain Windows forms (today they refuse there). A key file passes
          the same policy `read_owner_only_secret` already enforces: the
          user owns it, and a protected DACL holds exactly one allow ACE,
          the user's. It is opened through held, delete-locked ancestors,
          sharing read only, never through a reparse point, and the
          policy is checked on the open handle; that handle is what the
          broker inherits, and the broker checks it again before reading
          exactly the key's length from it. A secret directory passes if
          the user, SYSTEM or Administrators own it and every allow ACE
          names one of those three, or CREATOR OWNER on an inherit-only
          entry (it becomes a child's creator, and only those three can
          create here); a user profile's own directories pass as created,
          and nothing else may list or change it.
        - *One spawn lock.* `chief_of_staff_spawn_isolation::spawn_lock()`
          is a process-wide lock. Every process creation in the
          supervisor holds it: the applier's whole inheritable span (from
          marking the listed handles to closing its copies), and every
          std `Command::spawn` in the daemon process makes (the host, the
          launcher's, the approval helpers'), through
          `chief_of_staff_spawn_isolation::spawn`. So no std child, which
          inherits every inheritable handle, can be created while a
          broker's key handles are inheritable. The applier's listed
          handles and the lock are one value, so the handles are closed
          before the lock is released on every path, a panic's included.
        - *The broker's own container.* `WindowsConfinement` gains a
          broker role. Its container is named
          `chief-of-staff-broker.<32 hex>` over the same digest of the
          agent's id, a namespace no agent's `chief-of-staff.<32 hex>`
          can reach. So a broker and its agent have different SIDs (they
          cannot open each other as one AppContainer may its own), and
          the one-instance rule holds for each independently.
        - *The broker adopts its keys.* On Windows the broker reads
          `CHIEF_OF_STAFF_HANDLES` (the applier's variable), adopts
          exactly as many handles as the bootstrap names slots, in order,
          and refuses (exit 66) a count that differs, a repeat, or a value
          that is not a multiple of 4 below 2^32 (Windows ignores a handle
          value's low two bits; larger values are pseudo-handles). This
          replaces the
          Unix descriptor walk; `serve_process` is unchanged.
        - Each is tested on `windows-2025`: the key-file policy and its
          refusals, the lock's exclusion, two containers for one agent,
          and the broker binary, confined by the applier, loading keys
          from handles and answering `Ready`.
      - **P2.8b-2, the wiring.**
        - *The launch.* The launcher gains a Windows `BrokerProgram`: the
          broker alone, with no shim. It launches through the applier with
          the plan for `OsFamily::Windows`, in the order Linux and macOS
          use:
          1. secret directories;
          2. slots;
          3. `prepare_verified_broker` over the agent's id, which
             re-verifies the binary;
          4. the key files, opened owner-only;
          5. the spawn, with the files as the handle list;
          6. Bootstrap and the `Ready` check.

          Bootstrapping a started broker and checking its `Ready` is one
          function, shared by every platform.
        - *One broker child.* The broker child is one type,
          `BrokerChild`: std's `Child` on Unix, the applier's
          `ConfinedChild` on Windows. It offers its id, whether it has
          exited (seen without reaping) and its end. On Unix the end kills
          the session, then reaps. On Windows it ends the job and waits up
          to ten seconds; a broker that outlives that keeps its
          container's claim for good. So `LaunchedBroker`, the relay and
          `OwnedBroker` are the same code on every OS. (An earlier draft
          planned a trait here. One cfg'd type does the same with less.)
        - *The daemon* verifies `[hosts.broker]` on Windows as on Linux.
        - *The end-to-end tests.* `broker-e2e`'s supervised tests run on
          `windows-2025`, with an agent per test, because a container
          runs one instance at a time.
   3. **P2.8c:** `Direct` file grants, as per-object ACEs for the agent's
      SID, checked as on macOS and removed when the agent ends. Read only:
      a write grant is refused (see "Direct grants" above). Tested on
      `windows-2025`:
      - the probe agent reads a granted file and is denied its neighbour;
      - after the agent ends, the file names no ACE for its SID;
      - a write grant, a directory, a junction, a file someone else may
        write, a non-canonical spelling and the agent's own image are
        each refused.
9. **Wire into `spawn_verified`.** Deno becomes one supported runtime rather
   than the enforcement mechanism — its flags are retained beneath the OS plan
   as the S-I8 inner layer, not deleted.

Steps 1-4 are the smallest useful increment: they give compiled agents a real
OS boundary on Linux, which is where CI runs.

**No step before 6 is deployable outside a single-tenant CI runner.** Principal
separation (S-I5, S-I7) and broker hardening (S-K5, S-K6, S-K7) land at step 6;
before it, S-I5's confidentiality claim is void by its own terms and the
confused-deputy surface is unhardened. `spawn_verified` wiring (step 9) is the
only supported entry point for a multi-agent deployment.

---

## Citations

- Watson, Anderson, Laurie & Kennaway, *Capsicum: practical capabilities for
  UNIX* — the pre-opened-descriptor model behind S-I2, and the
  descriptors-survive property behind S-I4c.
- de Raadt et al., OpenBSD `pledge(2)` and `unveil(2)` — the minimal-surface
  argument behind Tier B.
- Saltzer & Schroeder, *The Protection of Information in Computer Systems* —
  least privilege and complete mediation; S-B1 is complete mediation restated,
  and S-K5 is why the broker is inside the mediation boundary.
- Hardy, *The Confused Deputy* — the failure mode S-K5 exists to prevent.
- spec 13 Capability Security — Layers 0 through 6 and the 19-pair taxonomy.
- D21 Capability Cage — the enforcement rings this spec's Layer 7 completes.
- D18R Chief of Staff Supervision Tree — tier vocabulary and `spawn_verified`.
