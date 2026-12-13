# VER35bx — Closed instrumented definition and MIR fixture capture

#21300 continues reviewed VER35bw's actual structured MIR control. Preserve
the existing definition-coverage selector, its four cases, scripts/schema and
all standard compiler/runtime cases. Add only named selector mir-coverage,
restricted to exactly those four definition cases, the four original fixed
typed-MIR cases and typed-mir-json-type-error. Reject installed/build/other
profiles, invalid/duplicate/empty tuples or unknown selectors before host work.
It uses unchanged six-record opaque profile transport, command-local fixed
LLVM_PROFILE_FILE, ordinary budgets/classification, offline isolation and
mandatory source/tool/image/container cleanup. New sessions have the separate
ver35-instrumented-mir-session-v1 schema; previous session metadata is unchanged.

`ver35_mir_coverage.probe_mir_coverage` takes only existing toolchain, compiler
metadata/support pins, fixed producer-source digest and optional Docker path.
Own a fresh VER35bw production probe (10frames), then separately build the
instrumented producer (one frame). Re-admit both exact native ELF/role/projection/
driver identities; require distinct production/instrumented ELF bytes and
matching fixed source digest/description, metadata/support/tools/linker input
context. No source/profile/native/report/command/flag override is accepted.

Construct exactly nine fixed case plans: four original definition fixtures at
/input/definition-fixture.rs; four original MIR fixtures at /input/mir-fixture.rs;
the fixed JSON type-error fixture at that same MIR path. Each planned source
identity must equal its owning production fixture descriptor (JSON uses the
fixed refusal source identity), and plan cases must equal the nine closed
allowed cases exactly. Do not turn an extra/missing plan into implicit coverage.
Stage only the retained instrumented driver plus that retained fixture per root,
with the same ordinary runtime tool subset admitted from its build.

Execute nine separate instrumented roots, preserving each production case's
native argv/source/output paths. Existing fixed-case validation still applies,
including the strong JSON root/direct-primary predicate. Require every ordinary
case record, invocation and runtime tool catalog to equal its production peer.
Legacy rendered-text controls retain their weaker status; they are never
reinterpreted as structured evidence. Profiles remain separately retained,
nonempty opaque bytes<=512KiB each; transport/ordinary limits are unchanged.
Total fresh capture:20frames (production10+instrumented build1+runtime9).

Return explicit unmeasured/profile-format-not-validated, unauthenticated and
production/effects/semantics/eligibility unestablished/unevaluated states.
Preserve original production evidence. Actual LLVM merge/export and source
coverage require a later closed nine-profile processing slice; no native parser
runs on the host or in this prerequisite. Earlier source's percentages cannot
be inherited by the changed VER35bw producer source.

Controls: exact closed selector/case admission before tools, original script/
metadata compatibility, source-plan equality and drift, ELF/build-role/context
admission, retained fixture/driver staging, expected ordinary/structured control
specificity, separate profile budgets and transport/tool/output/context/cleanup
refusals. Meaningful coverage, full VER35/registry/Ruff/docs/lessons/changelog
checks, actual20-frame isolated capture and independent exact-head read-only
review before push. Reuse existing lifecycle/receivers, no parallel executor/
store; no executable evasion payload, package source execution, registry/key/
account operation or F13/package qualification.
