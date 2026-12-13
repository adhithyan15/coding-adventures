# VER35br — Isolated native profile merge and source summary

#21292 continues VER35bo/bq. A candidate-free application-owned native coverage
probe takes only the existing trusted toolchain/compiler pins/source digest,
LLVM pins/root and optional Docker adapter. It accepts no source, profile,
native/report/snapshot input or command/flag override. Read and retain the fixed
producer source through the bounded hardened reader and match its independent
digest before tools. Own a fresh LLVM version/context probe (two frames),
fresh production/instrumented definition fixture capture (ten frames), and
fresh three-role LLVM snapshot. Require the latter's catalog and every later
compiler tool context to equal the version probe's context.

Re-admit owned instrumented ELF bytes/projection/identity and source description;
collect exactly four owned nonempty profile streams, each<=512KiB/total<=2MiB.
The build's LLVM library identity must equal the independently pinned role;
all later stages also compare its actual bytes as VER35bq. No restored report
can enter this application. Retain original production/capture evidence without
upgrading its unqualified states.

Add five closed runtime cases to the existing compiler session. All refuse
Rust compiler generation and definition-coverage capture. Preserve existing
scripts/arguments/results. Merge cases use only the fixed llvm-profdata binary,
`merge --failure-mode=any --sparse --num-threads=1`, explicit file names and
`-o /out/merged.profdata`. Positive merge consumes the four retained paths
/input/profiles/{valid,unsupported,type-error,argument-error}.profraw, requires
status0/empty stdout+stderr and nonempty bounded ordinary artifact. Three
negative cases consume only: malformed.profraw, missing.profraw, or valid.profraw
plus malformed.profraw. Stage the inert one-byte NUL malformed control and never
stage the missing path. Require status1/no stdout or artifact and exact pinned
refusal diagnostics: malformed and mixed produce one warning naming the fixed
malformed path with `unrecognized instrumentation profile encoding format`,
then `error: no profile can be merged`; missing produces the exact fixed-path
`error: ...: No such file or directory`. Require final LF/no extra data. The
pinned LLVM reader/merger source defines these controls; actual mismatch must
refuse and be investigated, never accepted as an unrelated failure.

One immutable merge image runs positive plus three controls in separate
ordinary offline roots. A separate export root stages only the owned merged
profile, instrumented ELF and retained producer source. It invokes fixed
llvm-cov `export --format=lcov --summary-only
--instr-profile=/input/merged.profdata /input/definition-driver.coverage
/input/definition-driver.rs`. Require status0, no stderr/artifact and bounded
nonempty stdout<=1KiB. Independently decode stdout through VER35bl using the
retained exact source bytes. Never parse profiles/ELF coverage on the host;
only the bounded pure reported LCOV summary receiver runs there.

Reuse the LLVM stage helper with private application-owned extra input roles;
reserve every retained input before compiler snapshot, reject collisions and
enforce original final256-file/768MiB budgets. Default two-version staging stays
identical. Every processing command has command-local library context, existing
proxy removal/nonroot/read-only/offline/tmpfs/resources/deadline and confirmed
nonce/container/image teardown. Any admission/tool/context/control/summary or
cleanup failure refuses, with no fallback. Total fresh end-to-end run:17frames.

Only after successful isolated processing report measured instrumented source
fixture function/line counts. Preserve branch/region/compiler-library coverage
as unmeasured, exact scope and missing-coverage gaps. Distinct production ELF
coverage and authenticated origins/receipts, semantics/effects and eligibility
remain unestablished/unevaluated. No passing percentage threshold is invented;
low coverage means more controls, never a lower gate. Log/prioritize gaps before
next work. Native coverage is finite evidence, not universal capability honesty.

Controls: source/admission-before-tools, owned raw ELF/profile identity/budgets,
tool/catalog/context drift, exact fixed commands, malformed/missing/mixed
specificity, summary/output/cleanup failures and retained staging bytes. Update
compiler-only test partitions to exclude exactly all explicitly classified
runtime tool families and independently reject their compiler/capture use.
Meaningful coverage, full VER35/registry/Ruff/docs/lessons/changelog checks,
actual17-frame local run with private retained evidence and independent
exact-head read-only review before push. F13 unavailable; no package source
execution, registry or hardware-key/account action; no release qualification.
