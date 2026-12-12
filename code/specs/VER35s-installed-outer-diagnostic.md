# VER35s — Byte-preserving installed validator outer diagnostic

Work item #21219, following VER35r/l/m. This composition establishes a bounded
diagnostic path, not a capability verdict, authenticated receipt or eligibility.

Add a byte-bearing native capture entry. Require exact immutable bytes, the
caller-expected lowercase SHA-256, the existing native size/architecture/ELF
and dependency profile before any host tool. Reuse the existing fixed subject
argv and independent outer lifecycle unchanged. The path-based entry remains
a hardened descriptor snapshot adapter. Both entries share passive byte
admission and fixed capture; neither runs a host native loader on the subject.

Compose installed admission/compilation/linking from VER35r with that entry.
Read the link session's artifact record using strict bounded canonical base64,
exact field/type/digest/length checks and the installed-validator decoded bound.
The passive native projection's expected digest must agree with those exact
bytes. Pass immutable bytes directly into capture; do not write a temporary
subject then re-open it. The image assembler stages those same bytes read-only.

Decode and verify the returned raw trace record with the structural reader's
bound. Frame every record against the exact independently selected launch argv.
Keep trace framing identity/counts/normal-exit status distinct from syscall
permission semantics, inner phase/TAP claims and eligibility. A refusal or
partial trace never returns a successful composed diagnostic. Never accept an
inner marker as independent evidence of arming or capability honesty.

Return source/archive/declaration/support/build identities and diagnostic raw
capture streams. Check that the linked subject, capture projection and framing
refer to the same bytes/trace. Keep eligibility and capability verdict explicitly
not-evaluated, receipt not-authenticated, and source/tool/support build origins
unestablished. Existing Docker/tool bounds, cleared environments, immutable
inputs and verified owned-resource cleanup remain required without relaxation.

Tests use inert ELF, real source/archive admission and fake tool boundaries;
cover exact byte roles and path replacement, bytes/hash/type/budget/profile
refusal before tools, canonical stream validation, fixed capture context,
malformed trace refusal and scoped cleanup. A separate real installed-validator
diagnostic runs inside the offline outer root with independent tracing from
exec. Independent security review before push. Persist future evidence through
CAS02 and reuse qualified KILN07 stage contracts.

Full static/generated-interface analysis, authenticated tool/runtime/support
closure, startup syscall semantics, independent declared/static/observed
agreement, Warrant binding and hardware approval remain requirements. F13 stays
unavailable. No registry upload, account enrollment or key operation.
