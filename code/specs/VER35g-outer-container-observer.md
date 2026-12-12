# VER35g — Outer container observer boundary

**Work item:** [#21189](https://github.com/adhithyan15/coding-adventures/issues/21189).
**Parent:** [VER35](VER35-capability-safe-release-pilot.md), VER08b.

## Separate launcher and subject

The outer launcher is a trusted tool, not the candidate-linked validation
program. Never start a candidate on the host merely to discover its startup
behavior or native dependencies. Admit its ELF/loader/dependency projection as
bounded data first. The current VER08b host rings remain diagnostics while this
boundary is incomplete. Reuse existing sandbox/tracing infrastructure where
qualified; unavailable host mechanisms must not become successful checks.

For the Docker profile, import an explicit authenticated rootfs containing only
trusted observer/runtime tools and admitted subject bytes. No candidate
Dockerfile, RUN instruction, package-manager configuration or registry pull is
executed. No host mount, socket, secret, device or publication identity enters
the container. Clear the subject environment before its first instruction,
including Docker proxy defaults; inherited descriptor grants are explicit.

Use separate identities: the trusted observer owns root-only trace storage;
the subject runs as uid/gid 65534 with no capabilities or supplementary groups.
If the observer needs SYS_PTRACE/SETUID/SETGID inside the private container,
grant precisely those to the trusted observer and prove they are absent from
the subject. The subject must be unable to signal or ptrace the observer,
modify its executable/policy, or access/forge/erase its trace files. There is
no privileged container, host PID/network namespace, SYS_ADMIN or ambient
filesystem grant. Observer authority is not library authority.

## Enforced lifecycle and recording

Require a read-only rootfs, no-new-privileges, empty network/private IPC,
bounded pids/memory/CPU/output/trace/duration, private noexec scratch and a
reviewed seccomp profile. Preserve the inner manifest-derived pure filter
where supported, without excluding startup from the outer observation.
Watch the complete subject process tree from exec through terminal exit;
unknown coverage, lost observer, exhausted limits and incomplete teardown fail.

Keep candidate stdout/stderr separate from authoritative observer trace bytes
and trusted launcher status. A candidate-written marker, forged TAP line or
normal exit cannot mint an observer receipt. A root-owned file alone is not
an authenticated export protocol: bind exact bytes and identities at the
trusted handoff. Refuse truncated/ambiguous records, and reuse reviewed strict
trace readers rather than a permissive new regex. Independently attribute
startup/runtime baseline events and candidate operations; silence is not
proof of purity, and vDSO/memory-only effects retain explicit limits.

Always destroy the scoped container and imported image on completion/failure;
do not leave descendants after a client timeout. Prove positive execution and
harmless denial controls from the first instruction. Test root trace storage
access, observer termination, environment/descriptor/capability leaks and
resource exhaustion with synthetic fixtures only, never real secrets/wallets
or external targets. No escape exploit demonstration is needed.

## Incremental acceptance

First establish the observer/subject UID separation using only fixed trusted
tool fixtures and record actual Docker behavior. That experiment is not a
capability certificate. Then build independently inspected subject staging,
complete observation/export/teardown, controls, installed-API execution and
source/artifact/tool/policy/evidence binding in bounded reviewed increments.
Do not wire a passing F13 until every required boundary is independently live
and resolved. Neither this specification nor a successful probe authorizes
registry publication or hardware enrollment.

## Fixed-tool selftest (#21195)

The first reproducible selftest has no candidate program argument. It stages
only fixed trusted `strace`, `env`, `dash`, `cat`, `id`, `kill`, `ls`, `base64` tools and their
trusted runtime closure. Host tool/configuration provenance and immutability
remain explicit application preconditions. Calling ldd on these trusted tools
does not permit calling it on candidate binaries. Bound tool capture and tar
construction, use regular payloads 0555, ordinary directories 0755 and the
root-owned trace directory 0700 under a read-only rootfs, and use the
exact image id returned by import rather than resolving a mutable run tag.

The trusted root supervisor redirects subject stdout/stderr into separate
private spool files before tracing. Its only exported stdout is a fixed five
line frame: protocol id, subject status, base64 stdout, base64 stderr and base64
trace, each terminated by a newline. Require canonical bounded base64, exact
field count/status, complete export and nonempty trace. Subject bytes cannot
write the supervisor's export channel or root trace file. Tracer diagnostics
may share the subject stderr spool and are never authoritative trace data.

Use the bounded host-tool runner for all host commands, with an aggregate
selftest deadline and separate bounded cleanup allowance. Confirm exact named
container absence after forced removal; remove only the selftest's imported
tag, checking its image identity before cleanup. Unknown cleanup fails. Do not
force-remove an arbitrary image id or affect another tag/container.

Test six fixed fixtures: numeric uid, own process status/capabilities, empty
environment, inherited descriptors, denied root trace-file read, and harmless signal0 to the root
supervisor. Require observation from successful exec through normal terminal
exit, including the expected denied operation. This narrow fixture recognition
is not a general trace parser or capability verifier. Retain raw trace byte
identities; future candidate validation still needs the reviewed strict reader,
admitted ELF staging, source/evidence/policy binding and all required controls.
