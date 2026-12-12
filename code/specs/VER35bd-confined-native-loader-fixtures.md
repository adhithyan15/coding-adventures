# VER35bd — Native preloaded parser loader and fixed fixtures

Implement the reviewed VER35bc journal contract for #21274 in a new closed
fixed-fixture native mode, with an independent application receiver. Preserve
all earlier native modes, flags, packets, statuses and installed compositions.
No package source executes; the tested trusted native drives only compilation.

## Pinned operations and immutable source map

Rust commit0ef1bc386059596dada8fb65b50425aab2ea637a exposes
rustc_span::source_map::FileLoader with four Send/Sync-compatible operations:
file_exists, read_file, read_binary_file and current_directory.
interface::Config.file_loader takes the explicit owner-controlled implementation.
SourceMap load_file calls text loading; load_binary_file calls binary loading.
Pinned include! uses parser text loading; include_str! and include_bytes! both
use binary loading. Do not classify operations by macro names or prose.

Add one loader-fixture native mode to the shared driver, fixing crate
ver35_source_fixture and the existing two absolute fixture source paths. Use a
separate callback type so old Extractor modes remain unchanged. Factor the old
fixed compiler argument construction into one private helper without changing
any old argument. Loader callbacks select only the explicit preloaded loader
and stop after analysis. No new source/path/flags from caller arguments.

Before compilation, boundedly read only the two owner-staged exact source paths
as UTF-8 (<=8MiB each, checking size before allocation/read). Retain original
strings and raw SHA256 identities before BOM/CRLF normalization; source arrays
use the receiver's fixed order. SourceFileHash::new_in_memory(Sha256,bytes)
provides the pinned hashing implementation. The trusted preload is separate
from parser requests and bound later to independently admitted fixture bytes.
No real-loader fallback or source read during a parser request.

Loader read_file serves cloned retained text only when the exact OsStr bytes
match one of the two source names. Other text reads return a fixed Permission-
Denied error without opening any file. read_binary_file always refuses, even
for an admitted text name. file_exists answers closed-map membership only;
other lookups return false without ambient existence queries. current_directory
returns the supplied fixed / path without querying process/host state. Retain
only fixed target categories root,module,other,none, never arbitrary paths.

## Shared bounded journal and failure visibility

Use one shared synchronized state behind the loader/callback owner, with at
most1024 exact-operation events. Every operation records its fixed target/result
before returning. After exhaustion, retain the full prefix, set budget_exceeded
and refuse further byte/cwd requests (false for existence). Never grow the event
array, silently drop overflow into a success record or acquire broader access.
Poisoned state, unsupported preload, hash/serialization/write failures or an
impossible successful-without-analysis state refuse with fixed native status11
and fixed stderr, without a journal. Existing native refusals stay unchanged.

After catch_with_exit_code, emit canonical <=256KiB journal bytes to the fixed
/out/source-loader.json for ordinary compiler success0 or refusal1, including
failed compilation. Then preserve that compiler status. Other compiler status
or native failure cannot count as an intended denial. Only closed ASCII fields,
bounded numeric/bool/null values and checked hex hashes enter the handwritten
JSON writer. Do not emit source, arbitrary filenames or rendered diagnostics.

## Fixed application and seven controls

New ver35_loader_probe first runs the existing seventeen native inventory/MIR/
source/extern premises. Re-admit the exact passed native artifact and nested
identities/ELF before reuse, and stage each fixed fixture root/module/native/
synthetic-denied-file context through existing trusted runtime assets. Full
tool snapshots, offline/nonroot/read-only/no-host-mount/noexec-output limits,
input budgets, transport bounds, fixed output and scoped cleanup stay intact.
Add only closed runtime profiles mapping to loader-fixture; callers cannot
choose a source/command/profile/backend. Public CLI takes existing trusted
toolchain/metadata/support/driver-source pins and optional injected Docker.

| Case | Fixed source premise | Required frame/journal |
| --- | --- | --- |
| loader-valid | BOM/CRLF/UTF8 root, ordinary module plus known include! | status0, empty streams, full preloaded-read predicate |
| loader-text-denied | include! of an existing staged unadmitted Rust file | status1, stderr present, actual other text denial |
| loader-binary-denied | include_bytes! of that staged unadmitted file | status1, stderr present, actual other binary denial |
| loader-string-denied | include_str! of the admitted module | status1, stderr present, actual module binary denial |
| loader-budget |1025 fixed included modules using known include! | status1, stderr present, full1024-event exhausted prefix |
| loader-type-error | unrelated fixed type mismatch after normal loads | status1, stderr present, no denied read/budget; not a loader-denial control |
| loader-source-budget | root8MiB+1 before compiler startup | native11, fixed stderr, no stdout/artifact |

The unadmitted file contains harmless valid Rust and is actually staged, so
absence cannot substitute for loader denial. Budget source suppresses only
dead-code warnings; no unsafe or capability lint allowance. All roots retain
their own exact input identities. Parser-cache/ordering assumptions must be
checked in actual runs; if requests do not reach the intended count, record the
discovery and amend the committed spec before changing the control. No mocked
or synthetic journal can replace the actual budget control.

For all journal frames, independently re-admit raw retained artifact bytes and
decode against the actual fixed source mapping. Require intended denied
operation/target, no overflow for normal denial cases, and no accidental
preloaded-read pass. Unrelated compiler failure cannot supply a loader-denial
observation. Inspect exact statuses/empty stdout/artifacts and fixed tool context;
never search candidate-influenced rendered error text for refusal proof.

Return versioned partial diagnostic metadata retaining seventeen premises,
passed native identity, fixed source identities, every runtime/script/journal
and finite expected control result. Preserve origin/receipt unauthenticated,
capability/eligibility not-evaluated and all source-loader/dependency/semantic/
native-coverage/effect/owner closure gaps. This fixture proves neither installed
codec confinement nor every compiler filesystem operation. Metadata/sysroot/
native-library and other loader access remains outside FileLoader scope.

Use meaningful inert application controls for source/stream/native/tool drift,
lost/wrong denied operations, accidental success, false budget, wrong statuses,
uncertain cleanup and CLI privacy. Full relevant regressions, coverage, Ruff,
native compile/format and actual24-frame capture, docs/registry/changelog/
lessons, then independent exact-diff security review before push. Detailed raw
evidence stays private. Installed composition follows separately. F13 remains
unavailable; no qualified package or registry/key/enrollment/account action.
