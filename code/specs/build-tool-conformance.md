# Build-Tool Conformance Contract

## Status and authority

This document defines the language-neutral behavior required of every supported
implementation of the coding-adventures build tool.

The older build-system specifications describe important pieces of the target,
but they were written at different stages of the build tool's evolution. Where
those documents disagree about observable behavior, this contract is the
conformance authority:

- `12-build-system.md` describes the overall architecture;
- `build-plan-v1.md` defines the build-plan interchange format;
- `build-plan-sharding.md` defines prerequisite-closed CI shards;
- `15-os-aware-build-rules.md` defines structured, OS-aware Starlark commands;
- `B05-build-windows-executor.md` defines the planned Windows executor and
  platform-override corrections.

Implementation-specific internals are not normative. The Go implementation is
the current operational reference used by CI, but a behavior does not become
portable merely because Go implements it. Portable behavior is established by
this contract and the shared fixtures.

## Purpose

Directory presence is not parity. A conforming build tool must make the same
decisions from the same repository-shaped input:

1. discover the same packages;
2. resolve the same local dependency edges;
3. select the same changed, affected, and prerequisite package sets;
4. produce compatible hashes, plans, shards, diagnostics, and status values;
5. apply the same platform BUILD precedence and Starlark semantics;
6. execute or simulate work with the same failure-propagation rules; and
7. expose those decisions as deterministic machine-readable output.

The shared fixture corpus is the behavioral oracle. A Python runner may
orchestrate implementations, but no implementation language is the oracle.

## Implementation scope

The established package-parity denominator currently contains 15
implementation languages:

`csharp`, `dart`, `elixir`, `fsharp`, `go`, `haskell`, `java`, `kotlin`, `lua`,
`perl`, `python`, `ruby`, `rust`, `swift`, and `typescript`.

Build-tool front doors currently exist for C#, Elixir, F#, Go, Haskell, Lua,
Perl, Python, Ruby, Rust, Swift, and TypeScript. Dart, Java, and Kotlin still
need implementations. The F# front door currently delegates to the C# engine;
that is a shared-engine exception candidate, not proof of an independent F#
implementation.

A platform build front MAY exit successfully with a stable skip diagnostic when
its required language toolchain is absent. It MUST decide absence before
launching the native test or build command. Once the toolchain is present, the
front MUST propagate that command's nonzero exit status and MUST NOT relabel a
native failure as toolchain absence. Boolean command chains whose fallback
catches both the tool lookup and the native command violate this boundary.

Every shared-engine front door MUST expose a language-native adapter and
independently consume each required conformance fixture. Transitive coverage
from the shared engine does not count as front-door coverage for that lane.
For toolchain detection, that adapter MUST accept the caller-supplied bounded
snapshot through a language-native symbol and independently consume every
`toolchain-detection-*.json` case. Merely executing a CLI that delegates to the
shared engine is not independent lane evidence.

Independent build-tool engines MUST expose the same process-free snapshot
boundary through their native module surface before toolchain-detection parity
is claimed. The Elixir engine uses
`BuildTool.ToolchainDetection.evaluate_snapshot/5`; its package-local suite
MUST discover and evaluate every `toolchain-detection-*.json` case rather than
relying on the neutral Python oracle or the Go front door.

The Haskell engine uses
`ToolchainDetection.evaluateToolchainSnapshot`; its package-local Hspec suite
MUST discover and evaluate every `toolchain-detection-*.json` case through that
pure native boundary, including exact outcomes, all 16 canonical flags,
diagnostics, platform precedence, CRLF grammar, scheduling, forced toolchains,
and the shared byte, line, and aggregate ceilings.

The Lua engine uses
`require("build_tool.toolchain_detection").evaluate_snapshot`; its
package-local Busted suite MUST discover and evaluate every
`toolchain-detection-*.json` case through that pure native boundary. The
adapter MUST remain process-free and host-state-free, preserve byte-exact CRLF
grammar and platform-front precedence, return all 16 canonical flags, and
enforce the shared per-file and aggregate resource ceilings before evaluation.

The Perl engine uses
`CodingAdventures::BuildTool::ToolchainDetection::evaluate_snapshot`; its
package-local Test2 suite MUST discover and evaluate every
`toolchain-detection-*.json` case through that pure native boundary. The
adapter MUST count UTF-8 bytes independently of Perl's internal string flag,
preserve exact CRLF grammar and empty-front precedence, return fresh complete
16-key maps, and enforce the shared per-file and aggregate ceilings before
evaluation without gaining host or execution authority.

The Python engine uses `build_tool.toolchain_detection.evaluate_snapshot`; its
package-local pytest suite MUST discover and evaluate every
`toolchain-detection-*.json` case through that pure native boundary. The
adapter MUST count encoded UTF-8 bytes, preserve exact CRLF grammar and
empty-front precedence, return fresh complete 16-key maps, and enforce the
shared per-file and aggregate ceilings before evaluation without reading host
state or gaining process authority.

The Ruby engine uses `BuildTool::ToolchainDetection.evaluate_snapshot`; its
package-local Minitest suite MUST discover and evaluate every
`toolchain-detection-*.json` case through that pure native boundary. The
adapter MUST count encoded UTF-8 bytes independently of character count,
preserve exact CRLF grammar and empty-front precedence, return fresh complete
16-key maps from a frozen canonical registry, and enforce the shared per-file
and aggregate ceilings before evaluation without reading host state or gaining
process authority.

The Rust engine uses `toolchain_detection::evaluate_snapshot`; its
package-local native suite MUST discover and evaluate every
`toolchain-detection-*.json` case through that pure native boundary. The
adapter MUST meter UTF-8 bytes and logical lines before splitting, preserve
exact CRLF grammar and empty-front precedence, validate the explicit target
platform before any scheduling or force-full shortcut, return fresh complete
sorted 16-key maps, and enforce the shared per-file and aggregate ceilings
without reading host state or gaining filesystem, process, environment, Git,
or network authority.

The Swift engine uses `ToolchainDetection.evaluateSnapshot`; its package-local
Swift Testing suite MUST discover and evaluate every
`toolchain-detection-*.json` case through that pure native boundary. The
adapter MUST meter UTF-8 bytes and LF-delimited logical lines before splitting,
preserve exact CRLF grammar and presence-aware empty-front precedence, validate
the explicit target platform before any scheduling or force-full shortcut,
return fresh complete results over the canonical sorted 16-key registry, and
enforce the shared per-file and aggregate ceilings without importing
Foundation or reading host state or gaining filesystem, process, environment,
Git, clock, randomness, credential, or network authority.

The TypeScript engine uses `evaluateToolchainSnapshot`; its package-local
Vitest suite MUST discover and evaluate every `toolchain-detection-*.json`
case through that pure native boundary. The adapter MUST meter UTF-8 bytes and
LF-delimited logical lines before splitting, preserve exact CRLF grammar and
presence-aware empty-front precedence, validate the explicit target platform
before any scheduling or force-full shortcut, return fresh complete results
over the canonical sorted 16-key registry, and enforce the shared per-file and
aggregate ceilings without reading host state or gaining filesystem, process,
environment, Git, clock, randomness, credential, or network authority.

### Java, Kotlin, Dart, and OCaml graph/diff core tranche

Java, Kotlin, Dart, and emerging-lane OCaml begin build-tool parity with
independent, process-free native cores rooted at
`code/programs/java/build-tool`, `code/programs/kotlin/build-tool`,
`code/programs/dart/build-tool`, and `code/programs/ocaml/build-tool`. This
tranche is deliberately narrower than a complete build-tool implementation: it
establishes the graph and
`diff_selection` contracts through native module surfaces, but it does not add
a CLI, conformance adapter, package discovery, build-file evaluation, planning,
or execution authority. Until those later tranches are complete, the
implementation manifest MUST continue to report the Java, Kotlin, Dart, and
OCaml front doors and adapters as missing.

Each core MUST expose native operations equivalent to:

```text
evaluateGraph(GraphInput) -> GraphResult
evaluateDiffSelection(DiffSelectionInput) -> DiffSelectionResult
```

The inputs are already-materialized immutable values. Production code in this
tranche MUST NOT read files, environment variables, system properties, Git
state, clocks, randomness, credentials, processes, or the network. JSON and
fixture-path handling belong only to package-local tests.

All four native suites MUST discover and independently evaluate the complete
shared `graph` and `diff_selection` fixture set. They MUST assert the exact case-ID
roster so a newly added case cannot be skipped silently. The required roster
contains eight graph cases and twelve diff-selection cases. In addition to
canonical edge ordering, deterministic levels, cycle rejection, transitive
affected and prerequisite closure, package-prefix and forced-package selection,
repository-boundary reverse selection, both unknown-path policies, and the
exact/over-limit match-work cases, it includes an empty graph, a disconnected
ready node beside a cycle with no partial output, portable strict character
classes, a known-but-unselected near-BUILD path, and exact BUILD-front
recognition.

The graph operations MUST enforce the shared structural limits before graph
evaluation, interpret every edge as `[prerequisite, dependent]`, emit canonical
sorted edges and deterministic prerequisite-first levels, and return an empty
result with `GRAPH_CYCLE` for a cycle. The diff operation MUST validate its
repository-boundary digest before selection, complete the 50,000,000
Unicode-scalar match-work preflight before invoking a glob matcher, count exact
BUILD fronts at zero cost, and return empty selections with
`DIFF_UNKNOWN_PATH` or `DIFF_MATCH_LIMIT_EXCEEDED` as prescribed by the shared
contract. Portable glob behavior and diagnostic precedence MUST not depend on
host path or locale semantics.

The Dart core MUST use the repository's pinned Unicode 17.0.0 snapshot for NFC,
full default folding, and locale-independent full uppercase, while canonical
ordering compares numeric Unicode scalar values directly through Dart runes.
Its generated runtime is process-free and source-embedded. The generator's
runtime self-check may invoke only the exact caller-supplied Dart executable in
an isolated bounded environment; that host authority remains outside the core
and inside the separately reviewed Unicode-generator boundary. Dart MUST NOT
substitute host casing, host normalization, regex backtracking, or a filesystem
glob implementation for the portable contract.

Direct fixture consumption by these native suites is conformance evidence for
this bounded core only. It MUST NOT be represented as a ready front door,
adapter, or complete Java/Kotlin/Dart/OCaml build-tool implementation. The
OCaml-specific packaging, pure dependency, capability, and validation boundary
is defined by [`OCAML08-build-tool-graph-diff-core.md`](OCAML08-build-tool-graph-diff-core.md).

C and C++ remain emerging implementation lanes. OCaml also begins as emerging
and must implement this contract before promotion. WASM is an execution target,
Mosaic and Twig are domain languages, and Starlark is a build language; none is
automatically required to provide a build-tool program.

Final parity requires every established implementation language to have either:

- a native build-tool engine that passes all required fixtures; or
- a narrow, reviewed shared-engine exception recorded in the parity roadmap,
  with a language-native front door and the same fixture results.

## Normative language

The terms **MUST**, **MUST NOT**, **SHOULD**, **SHOULD NOT**, and **MAY** are
normative.

- **Required** fixture domains are completion gates for every supported
  build-tool implementation.
- **Capability-gated** cases apply only when their declared capability is
  implemented, but every established implementation must eventually implement
  all capabilities marked `required_for_final_parity`.
- **Platform-gated** cases run only on listed operating systems.
- **Deferred** behavior is planned and tested by fixtures that may initially be
  expected failures. Deferred cases must not be reported as passing or omitted
  silently.

## Conformance adapter

Every implementation MUST eventually expose this test-only interface:

```text
build-tool --conformance CASE.json --workspace-root ROOT --output RESULT.json
```

The adapter MUST:

1. read one fixture conforming to
   `code/specs/fixtures/build-tool-v1/schema.json`;
2. operate only on the runner-created, already validated `ROOT`;
3. run exactly one requested domain operation;
4. write one canonical result object;
5. write no timestamps, durations, absolute host paths, random identifiers, or
   locale-dependent text into the result;
6. exit `0` only when the adapter itself completed and wrote a result;
7. represent an expected build-tool error inside the result rather than using
   the adapter process exit code; and
8. exit nonzero for malformed fixtures, unsupported schema versions, unsafe
   materialization, adapter crashes, or failure to write the result.

The runner, not the adapter, materializes the fixture into `ROOT`. It then
launches the adapter inside an outer sandbox whose only writable mount is the
runner-owned scratch tree. This keeps containment policy bound to a root chosen
before untrusted implementation code starts. The runner compares the adapter
result with the fixture's `expected` object. Human-readable stdout and stderr
are diagnostic only and are not conformance inputs.

### Bootstrap runner modes

The first runner tranche is deliberately non-executing. It provides two
language-neutral validation modes:

```text
python code/scripts/build_tool_conformance.py validate-corpus
python code/scripts/build_tool_conformance.py validate-result \
  --case CASE.json --result RESULT.json
```

`validate-corpus` strictly parses and validates the implementation manifest,
every case, every expected result, path semantics, corpus-wide identity
uniqueness, canonical ordering, and bounded in-memory decoding of non-execution
workspaces. The bootstrap runner never stages fixture files on disk.

`validate-result` strictly parses one case and one externally produced result,
validates both against their schemas, verifies the echoed case identity and
domain, applies domain-aware canonicalization, and compares the result with the
fixture oracle. This lets each language wire its adapter in its own package
tests before sandboxed process orchestration is enabled.

Neither mode launches an adapter, invokes a shell, reads an executable command
from a manifest, or runs fixture content. The bootstrap runner MUST reject any
case whose domain, operation, or capabilities request execution before it
decodes file content or uses a process API. It MUST NOT create a temporary
workspace or change filesystem permissions. There is no command-line flag that
can weaken this rule.
Trusted execution becomes a separate delivery gate only after the runner can
enforce the complete filesystem, network, environment, and process-tree
boundary in this contract.

The bootstrap implementation manifest is metadata, not an executable registry.
It records every established language, emerging lanes under active review,
front-door presence, shared-engine relationships, advertised capabilities, and
reviewed expected failures. It MUST NOT contain adapter commands, environment
assignments, or arbitrary argument vectors.

## Fixture manifest

Each fixture is a single JSON document. Inline files make a case atomic and
portable across Git checkouts and operating systems.

Required top-level fields:

| Field | Meaning |
|---|---|
| `schema_version` | Integer fixture schema version; v1 is `1`. |
| `id` | Stable lowercase identifier, unique across the corpus. |
| `domain` | One conformance domain from the registry below. |
| `summary` | Short explanation of the behavior under test. |
| `platforms` | Normalized OS names on which the case applies. |
| `capabilities` | Capabilities required to run the case. |
| `workspace.files` | Inline UTF-8 or base64 files materialized under a fresh root. |
| `input` | Domain-specific operation parameters. |
| `expected` | Canonical result expected from every conforming implementation. |
| `limits` | Requested timeout and output-size limits, always capped by runner policy. |

The schema rejects obvious absolute paths, backslashes, empty path components,
and `..` components. The runner MUST additionally perform semantic containment
checks after platform-native normalization. JSON Schema alone cannot detect
drive-relative paths, UNC/device names, Unicode or case-folding collisions,
symlink/reparse escapes, or filesystem-specific aliases. Base64 content is
strictly decoded, and every path must remain unique after platform-native case
folding and Unicode normalization. The fixture `id` is data and is never used
as a filesystem path.

Implementations MAY memoize successful schema-metadata checks for repeated
documents. Such a cache MUST be keyed by an insertion-order-preserving compact
UTF-8 JSON snapshot of a recursively detached exact built-in JSON tree, and
MUST store only successful external-reference scans and Draft 2020-12
`check_schema` results. The bounded cache holds at most 16 snapshots, each no
larger than 128 KiB; errors and per-document validation results are never
cached. Oversized schemas bypass the cache but are still checked using their
detached snapshot. Inputs that cannot be represented by exact JSON built-ins
bypass snapshotting and retain the runner's uncached validation behavior. Each
document MUST get a fresh validator over its own detached schema and MUST run
instance validation independently. Snapshotting MUST preserve mapping order;
sorting schema keys could change which same-path validation diagnostic is
reported first.

## Canonical result

The `expected` object and adapter output share this shape:

```json
{
  "schema_version": 1,
  "case_id": "discovery/platform-precedence",
  "domain": "discovery",
  "outcome": "ok",
  "result": {},
  "diagnostics": []
}
```

Rules:

- adapters may emit ordinary valid JSON; the runner parses, schema-validates,
  normalizes, and serializes object keys lexicographically before comparison;
- package names, paths, dependency edges, diagnostics, language lists, and
  other set-like arrays are sorted as defined by the domain;
- command order, dependency-level order, and other sequence-semantic arrays are
  preserved; packages inside a dependency level are sorted;
- repository-relative paths use `/` on every platform;
- no path may escape the materialized repository root;
- absent optional values are omitted unless the domain assigns meaning to
  `null`;
- `null` and `[]` remain distinct;
- numeric values are signed integers in the interoperable
  `[-9007199254740991, 9007199254740991]` range; floating-point values,
  non-finite values, and negative zero are forbidden, and domain decimals use
  canonical strings;
- diagnostics use stable codes and severities; prose may be present but is not
  used as the sole assertion;
- duplicate set-like values are invalid rather than silently deduplicated;
- outcome is one of `ok`, `error`, `unsupported`, or `skipped`;
- `unsupported` and `skipped` require a stable diagnostic code and never count
  as conformance success.

The adapter reports the operation outcome. Only the outer runner decides
whether a case passes after comparing the normalized output with `expected`.
The result envelope echoes both `case_id` and `domain`; semantic validation
requires them to equal the fixture's `id` and `domain`, respectively.

## Domain registry

### 1. Discovery

Required behavior:

- walk the configured code root recursively;
- require a canonical `BUILD` file to establish package membership, match
  filenames exactly, and stop recursion at a package root;
- skip the canonical generated/dependency directories;
- infer language only from exact path components;
- distinguish packages and programs with the same basename;
- return packages sorted by qualified name;
- reject duplicate qualified names; and
- select platform files in this order:
  - Windows: `BUILD_windows`, then canonical `BUILD`;
  - macOS: `BUILD_mac`, then `BUILD_mac_and_linux`, then canonical `BUILD`;
  - Linux: `BUILD_linux`, then `BUILD_mac_and_linux`, then canonical `BUILD`.

The bucket component immediately below `packages` or `programs` is the sole
language discriminator; canonical words later in a path do not change the
language. A package root has qualified identity `<language>/<basename>`, while
a program root has qualified identity `<language>/programs/<basename>` so a
package and program with the same basename remain distinct. The canonical
discovery registry classifies all established implementation lanes (`csharp`,
`dart`, `elixir`, `fsharp`, `go`, `haskell`, `java`, `kotlin`,
`lua`, `perl`, `python`, `ruby`, `rust`, `swift`, and `typescript`), emerging
implementation lanes (`c`, `cpp`, and `ocaml`), the `wasm` execution target,
the `mosaic` and `twig` domain languages, and the `starlark` build language.
The repository also retains `dotnet` for programs hosted by the shared .NET
engine; it is not a separate package-parity denominator. An unrecognized
component is reported as `unknown` rather than borrowed from a substring.

Cabal's exact, case-sensitive `dist-newstyle` directory component is generated
build output and is therefore excluded before BUILD-file membership is tested.
A similarly named source component such as `dist-newstyle-example` is not
excluded. The shared language-registry fixture makes this exclusion normative
for every discovery implementation.

Dune's exact, case-sensitive `_build` directory component is likewise generated
build output and is excluded before BUILD-file membership is tested. Source
components such as `_Build` and `_build-example` remain discoverable. The shared
`discovery/language-registry` fixture MUST include BUILD files beneath each of
those near-case components as positive expected packages, alongside a BUILD file
beneath exact `_build` that is absent from expected packages. These records make
the exact-component rule normative for every discovery implementation, including
on case-insensitive hosts.

The Perl Dune-discovery adopter MUST independently project the checked OCaml
package and `_build` decoy records from that fixture through its production
Discovery walk. It MUST also prove that `_Build` and `_build-example` remain
discoverable. Its production Hasher MUST consume the shared generated-directory
source cases by projecting those exact path components to Perl-eligible source
files; the projection proves pruning behavior, not OCaml `.ml` recognition or
full source-input registry adoption. The OCaml program identity and complete
multi-lane discovery registry remain governed by the broader discovery
contract and are not evidence furnished by this Perl-specific slice.

The Haskell Dune-discovery adopter MUST independently project the four checked
OCaml package BUILD records from `discovery/language-registry` through its
production `discoverPackages` walk. Exact `_build` is generated output and
MUST be absent; `_Build` and `_build-example` MUST remain discoverable alongside
the ordinary OCaml source package. Assert the three qualified package names
and repository-relative BUILD paths against the shared fixture's expected
records on every supported host. This narrow projection does not claim the
complete registry, program identity, or duplicate-identity behavior; those
remain separate Haskell conformance items. Adding this native fixture consumer
MUST also extend the exact fixture-to-build-tool CI selection map.

The subsequent Haskell language-registry adopter MUST materialize every checked
file in `discovery/language-registry` in an isolated bounded tree and compare
the complete sorted native projection of qualified name, language,
repository-relative package root and selected BUILD path to every expected
record. The leading `packages/<bucket>` or `programs/<bucket>` below the
configured code root is the only language discriminator. Checkout ancestors
and later components cannot change language or package/program identity;
preserve the basename's original case and report an unrecognized bucket as
`unknown`. Exclude the leading specification subtree before BUILD reads.
Prune all exact, case-sensitive generated components from the embedded shared
source-input registry before membership; near-case and suffixed source names
remain discoverable. Retain the independent narrow Dune regression. This
consumer does not qualify canonical BUILD membership, platform precedence,
duplicate-identity rejection, evaluated Starlark output or adapter execution.

The exported Haskell `inferLanguage` compatibility helper accepts code-relative
`packages/...` and `programs/...` paths, or paths containing `code` immediately
followed by one of those origins. For nested structural anchors it uses the
innermost such `code` anchor, with exact bucket spelling. Other paths return
`unknown`. Production discovery uses its explicit canonical code root instead
of this compatibility heuristic. Tests MUST include ancestor language words,
unknown buckets followed by a recognized basename, and package/program pairs.
Validate every materialized path and the complete file-count/UTF-8-byte budget
before writes; never execute fixture BUILD commands.

The Elixir Dune-discovery adopter MUST project those same four OCaml package
BUILD records through its production `discover_packages` walk. It MUST exclude
the exact `_build` component while retaining `_Build` and `_build-example`,
then compare the three qualified names and repository-relative BUILD paths to
the shared fixture's expected records on every supported host. This is a
narrow fixture-consumer obligation, not evidence of complete registry,
program-identity, duplicate-identity, or Windows-override conformance; those
have separate owners. The native Elixir test MUST read the checked fixture
directly, materialize only bounded safe OCaml paths in an isolated directory,
and extend the exact fixture-to-build-tool CI selection map.

The subsequent Elixir language-registry adopter MUST materialize every checked
BUILD record from `discovery/language-registry` in an isolated bounded tree and
compare the complete sorted native discovery projection to the fixture's
expected qualified names, repository-relative paths, BUILD paths, and language
buckets on each supported host. Language inference MUST use only the exact
bucket immediately below `packages` or `programs`; an unknown bucket remains
`unknown` even when a later component spells a known language. Program names
MUST retain the `programs/` identity segment. The production walk MUST exclude
exact generated components, retain near-case source components, and reject
the fixture's specification-tree decoy. This adoption does not establish the
separately owned duplicate-identity rejection, canonical-BUILD-only membership,
or native Windows override-selection contracts.

If two discovered directories still produce one qualified name, discovery
fails with `DUPLICATE_PACKAGE_IDENTITY`. The diagnostic includes the duplicate
package identity and every repository-relative package path in sorted order;
it must not disclose the checkout root.

The Elixir duplicate-identity adopter MUST project the checked
`discovery/duplicate-identity` fixture through its production discovery walk.
It MUST reject before resolution or any build execution, with a narrowly typed
error containing the stable code, qualified identity, and sorted
`code/`-relative roots; the native CLI MUST return exit status 2 and emit no
absolute checkout path. The package-local fixture projection MAY represent
the neutral diagnostic as data for comparison, but it MUST NOT claim to be a
registered conformance adapter while the adapter manifest still marks Elixir
missing. Native symlink/no-follow policy and platform-only BUILD membership
are governed by separate owners.

The Elixir canonical-membership and Windows-selector adopter MUST project the
checked `discovery/windows-override` and
`discovery/variant-without-canonical` cases through production discovery.
Only a regular, exact canonical `BUILD` establishes membership on every host;
`BUILD_windows`, `BUILD_mac`, `BUILD_linux`, and `BUILD_mac_and_linux` may replace
the recipe of an existing package but cannot create one. On a Windows host,
the native OS result `{:win32, _}` MUST select the Windows override before the
canonical file. The projected BUILD path, selected shell commands, and
non-Starlark classification MUST come from the override even when canonical
`BUILD` contains Starlark. macOS and Linux precedence and canonical fallback
MUST remain unchanged. This is a package-local fixture projection, not a
registered neutral adapter or a change to native symlink/no-follow policy.

The selected canonical `BUILD` may contain legacy shell lines or Starlark.
Conformance v1 does not recognize `BUILD.lark` as a package marker; that name in
older migration documents is aspirational. Implementations must not infer
Starlark from arbitrary executable text after a platform-specific shell
override has already won precedence. Platform variants override recipes; they
do not create a host-specific package universe.

### 2. Dependency resolution

Resolvers MUST cover every established implementation language and any emerging
language the implementation advertises. Fixtures use real minimal manifests,
not invented dependency summaries.

The canonical graph edge `[from, to]` means "`to` depends on `from`". Resolution
MUST:

- ignore external dependencies;
- read local dependency candidates only from the ecosystem's authoritative
  dependency fields or sections; package identity, descriptions, source/build
  metadata, comments, and unrelated quoted strings MUST NOT create edges;
- recognize repository-supported legacy and current package-name aliases;
- keep dependency scope within the implementation ecosystem unless metadata
  explicitly names another qualified package;
- preserve the `programs` identity segment when a package and program share a
  language and basename, so a program dependency resolves to the package
  instead of collapsing into a self-edge;
- merge qualified internal dependencies from the selected legacy BUILD file's
  `# build-tool: deps=` comment with ecosystem metadata, preserving canonical
  package/program identities and emitting sorted unique edges;
- reject a resolved self-edge as `DEPENDENCY_SELF_EDGE`, including the
  repository-relative manifest path, package identity, and dependency identity;
- reject ambiguous manifests, ambiguous aliases, and duplicate package
  identities;
- decode `.rockspec` text metadata as strict UTF-8 without replacement or
  locale fallback;
- report invalid rockspec encoding as `METADATA_INVALID_UTF8`, including the
  repository-relative manifest path and package identity;
- surface that failure from a standalone build-tool front door as unsafe or
  malformed input: exit `2`, write the stable diagnostic to standard error,
  write no success output, and never disclose the absolute checkout root;
- emit sorted, unique internal edges; and
- report malformed metadata with stable diagnostics instead of silently
  inventing a partial graph.

For Go `go.mod` manifests, dependency candidates come only from module paths in
single-line `require` directives and entries inside `require ( ... )` blocks.
The module path is matched case-insensitively against known Go module aliases;
the version and an optional `// indirect` annotation do not form part of the
identity. Resolvers ignore the current module declaration, Go/toolchain
versions, comments, `replace`, `exclude`, and `retract` directives, and every
other field or block. In particular, a local `replace` target without a
corresponding `require` entry changes module lookup but does not create a build
graph edge.

For Elixir `mix.exs` manifests, dependency candidates come only from tuples in
the list returned by the root `defp deps` function, in either block or
single-expression shorthand form, when the tuple begins with a dependency atom
and contains a quoted `path:` option. The tuple may span multiple lines, and
options after `path:` do not form part of the identity. The
dependency atom is matched case-insensitively against known Elixir application
and package aliases. Resolvers ignore the project `app:` field, application
configuration, module and function names, source text, strings outside the
dependency list, line comments, `mix.lock`, non-path Hex/Git dependencies, and
every other function or field. The quoted path identifies the declaration as
local metadata; resolvers do not follow or read the referenced path.

For Dart `pubspec.yaml` manifests, dependency candidates come only from the
direct mapping keys of the root `dependencies:` and `dev_dependencies:`
fields. The key is an unquoted Dart package identifier and is matched
case-insensitively against known directory and root `name:` aliases. A direct
entry may use a scalar constraint or a nested source map; nested `path:`,
`git:`, `url:`, `ref:`, `sdk:`, and other source-option keys do not become
dependencies. Resolvers ignore package descriptions, environment constraints,
`dependency_overrides`, Flutter and tool configuration, comments, inline prose,
lockfiles, and every other root field. A local `path:` value identifies source
metadata only; resolvers do not follow or read the referenced path.
If a root `name:` collides with another same-priority Dart package's directory
or declared alias, that alias is ambiguous and contributes no dependency edge.

For TypeScript `package.json` manifests, dependency candidates come only from
the direct property names of the root `dependencies` and `devDependencies`
objects. Each property name is matched case-insensitively against known
directory aliases and the exact string value of another package's root
top-level `name` property. Dependency values, including registry constraints,
`workspace:` ranges, and `file:` paths, do not form part of the identity and
are not followed. Resolvers ignore `peerDependencies`,
`optionalDependencies`, scripts, tool configuration, nested objects whose
property names resemble dependency tables, nested `name` properties, lock
files, descriptions, and every other root field. A dependency field whose
value is not an object contributes no candidates, and malformed JSON must not
produce a partial graph.

For Java and Kotlin Gradle composite builds, dependency candidates come only
from `includeBuild("...")` call expressions in the package root's
`settings.gradle.kts`. The call may span lines, and its sole argument is a
quoted relative path. Resolvers normalize that path lexically against the
declaring package root and create an edge only when the result exactly matches
a discovered package root in the same language scope. They do not follow or
read the referenced path. Resolvers ignore line and block comments, string
literals that merely contain example calls, `include(...)`, project and plugin
metadata, dependency coordinates in `build.gradle` or `build.gradle.kts`,
absolute paths, paths outside the current language scope, undiscovered targets,
and every other settings field or call. `settings.gradle.kts`, Gradle build
files, and Java or Kotlin sources participate in the package hash so a
dependency declaration change invalidates the cache.

For C#, F#, and shared .NET packages, dependency candidates come only from
unqualified `ProjectReference` start elements with a quoted literal `Include`
attribute in `.csproj` or `.fsproj` files directly inside the declaring package
root; project-file extensions are compared ASCII-case-insensitively. A static
include remains a conservative dependency even when the element
has a `Condition`; resolvers do not evaluate MSBuild properties or conditions.
The include must be a relative project-file path with no property expansion,
glob, query, fragment, or XML entity reference. Both `/` and `\` are portable
separators. Resolvers normalize the path lexically against the directory of the
declaring root project and create an edge only when it exactly matches a root
project file belonging to another discovered C#, F#, or shared .NET package in
the current `dotnet` dependency scope. They do not follow or read the referenced
path. Resolvers ignore XML comments, CDATA, processing instructions, escaped
text examples, namespaced elements, `PackageReference`, `ProjectReference`
elements without `Include` (including `Update` and `Remove`), project files in
nested test or tool directories, absolute paths, unknown targets, and every
other XML element or attribute. Duplicate and self references do not create
additional edges.

For Cabal manifests, a package must have exactly one `.cabal` file directly in
its root; zero manifests contribute no dependencies, and multiple manifests
are ambiguous and therefore contribute neither a manifest-declared alias nor
manifest dependencies. Directory-derived aliases still come from discovery.
Dependency candidates come only from each `build-depends:` field and its
indented comma-separated continuation lines. Resolvers match candidates
case-insensitively against a discovered Haskell package's directory name,
legacy `coding-adventures-<directory>` alias, and the sole manifest's declared
top-level `name:` field. Resolvers ignore Cabal comments, package identity and
descriptive metadata, source directories, compiler options, and every other
field. A new stanza may introduce another `build-depends:` field; reaching a
sibling field or stanza ends the current field before scanning continues.

For OCaml packages, directory aliases are the lower-case root basename, its
`coding-adventures-` opam form, and its underscore-normalized
`coding_adventures_` Dune form. Exactly one regular root `.opam` manifest may add its
filename stem and top-level `name:` string as aliases and quoted dependency
candidates from the top-level `depends: [ ... ]` field; multiple manifests are
ambiguous and contribute neither manifest aliases nor manifest dependencies.
Resolvers union those candidates with direct atoms or quoted names from
`(libraries ...)` fields in only the regular files `dune`, `src/dune`, `bin/dune`, and
`test/dune`. They ignore comments, constraints, filters, pins, build commands,
other opam fields, other Dune forms or files, nested expressions, variables,
external names, and self references. Package aliases take priority over a
same-named program, two packages claiming one declared alias make it unusable,
and duplicate candidates collapse to one edge. OCAML04 is the normative
detailed contract for this emerging lane.

For Python `pyproject.toml` manifests, dependency candidates come only from the
PEP 621 `[project]` table's `dependencies = [...]` array. Resolvers ignore
package identity and descriptive metadata, `[build-system]`,
`[project.optional-dependencies]`, tool-specific tables, comments, and every
other field. Distribution names are matched case-insensitively after PEP 503
normalization: each run of hyphens, underscores, or periods becomes one hyphen
before internal-package lookup. Extras, version specifiers, and environment
markers do not form part of the normalized distribution name.

For Rust `Cargo.toml` manifests, dependency candidates come from entries with
a `path` field in the tables that link into, or build, the crate itself:
`[dependencies]`, `[build-dependencies]` and its legacy spelling
`[build_dependencies]`, and the same three tables under `[target.<cfg>.…]` for
every `<cfg>`. A build dependency counts because it is compiled into the
crate's build script, so changing it can change the crate. Target tables
count for every configuration at once, as a union, because CI builds on
several hosts and any of them may compile the entry. Dev dependencies do not
count in any form: they link only into tests, examples and benches, and Cargo
allows a dev-dependency cycle that would fail every build as a graph edge. The
Go reference tool records them in a separate test-trigger relation instead
(`12-build-system.md`). Resolvers read the manifest with the line procedure
below; anything it does not describe contributes nothing.

1. *Lines.* Split the text at LF and drop one trailing CR from each line; a
   leading UTF-8 byte-order mark is ignored. A *string* is a basic string
   `"..."`, in which a backslash makes the next character part of the string
   (so `\"` does not end it), or a literal string `'...'`, which has no
   escapes. Strings never span lines. On each line the comment begins at the
   first `#` outside a string and is removed, and then leading and trailing
   spaces and tabs are trimmed.
2. *Headers.* A trimmed line that begins with `[` and ends with `]` is a
   header. Every header ends the current table, including a header that is
   malformed or that this contract does not read; the end of the file ends it
   too. A header that begins with `[[` is an array of tables and opens no read
   table. Otherwise the text between the outer brackets is split into
   segments at each `.` outside a string. Each segment, trimmed of spaces and
   tabs, must be a bare key (one or more ASCII letters, digits, `_` or `-`)
   or exactly one complete string, whose value is the text between its
   delimiters, verbatim (escapes are not decoded). An empty or otherwise
   malformed segment, or an unterminated string, makes the header malformed.
   With `D` standing for `dependencies`, `build-dependencies` or
   `build_dependencies`, compared exactly and case-sensitively, exactly these
   segment lists open a read table:
   - `[D]` and `[target.C.D]` open an *inline dependency table*;
   - `[D.N]` and `[target.C.D.N]` open a *dependency sub-table* for the
     dependency key `N`.

   Here `target` is the literal segment `target`, `C` is any one segment (a
   quoted cfg such as `'cfg(any(unix, windows))'`, whose dots, commas and
   parentheses lie inside the string, or a bare target triple such as
   `x86_64-unknown-linux-gnu`), and `N` is any one segment. Because segment
   values are compared rather than raw text, `["dependencies"]` and
   `[target."cfg(unix)".build-dependencies]` are read. Every other segment
   list opens no read table: `[package]`, `[features]`,
   `[dev-dependencies]`, `[dev_dependencies]`, `[target.C.dev-dependencies]`,
   `[D.N.features]`, `[target.C]`, `[patch.crates-io]`, `[replace]`,
   `[workspace.dependencies]`, and so on.
3. *Inline entries.* In an inline dependency table, each line that is not a
   header and contains `=` outside strings is an entry. Its key is the
   trimmed text before the first such `=`, and must be a bare key or exactly
   one complete string (taken as its value, as in headers); a dotted key such
   as `foo.path = "../foo"`, or any other key shape, contributes nothing. Its
   value is the trimmed text after that `=`, and must begin with `{`; any
   other value (a version string such as `serde = "1"`, or an array)
   contributes nothing. If a `{` or `[` outside strings in the value is still
   unclosed at the end of the line, the following lines are appended to it,
   each comment-stripped and trimmed as in step 1 and joined with one space,
   until every `{` and `[` the value opened is closed; lines consumed this way
   are never examined as headers or entries. TOML 1.0 allows exactly this for
   an array inside an inline table, and the repository writes
   `name = { path = "...", features = [` with the array on later lines. If
   the file ends first, the entry contributes nothing. The brackets are
   counted over the joined value as one text: a string still open at the end
   of one line continues after the joining space (a backslash ending a basic
   string's line makes that space part of the string), and the count resumes
   where the string closes. Each line's comment was still removed on its
   own, in step 1. A reader should carry its scanning state from one line to
   the next rather than rescan the joined value for every line it appends,
   because rescanning is quadratic in a long entry; either way the result is
   the same. The completed value must end with `}`. The text between the
   outer braces is split into fields at each `,` that is outside strings and
   not nested inside `[...]` or `{...}`. A field's key is the trimmed text
   before its first `=` outside strings, and must be a bare key or exactly
   one complete string, taken as its value verbatim exactly as entry keys
   and header segments are. So `path`, `"path"` and `'path'` are all the key
   `path`, while `Path`, `"Path"`, `"pa\u0074h"` (escapes are not decoded)
   and a dotted key such as `path.x` are not, and a field whose key has any
   other shape contributes nothing. The entry is a candidate only if a field
   has the key `path`, compared exactly and case-sensitively, and its trimmed
   value is exactly one non-empty string. The candidate's name is the value
   of the first field with the key `package` (compared the same way) whose
   trimmed value is exactly one non-empty string, if there is such a field,
   and the entry key otherwise. Fields inside a nested table, such as
   `x = { path = "..." }` as the value of a field, are not fields of the
   entry.
4. *Sub-table entries.* In a dependency sub-table, a line `K = V` whose key
   `K` is a bare key or exactly one complete string (taken as its value, as
   in step 3) equal to `path` or `package`, compared exactly and
   case-sensitively, and whose trimmed value `V` is exactly one non-empty
   string, sets that field. So `"path" = "../a"` and `'path' = "../a"` set
   `path`, and `Path = "../a"` sets nothing. The first such line for a key
   wins and every other line is ignored. When the sub-table ends it is a
   candidate if `path` was set, named by `package` if that was set and by
   `N` otherwise.
5. *Matching.* Each candidate name is ASCII-lowercased and matched against
   the known Cargo package names, which are the package directory alias and
   the `[package]` `name`. A `package` rename is authoritative: the entry key
   of a renamed entry is not looked up. Candidates from every read table are
   united, and duplicates collapse to one edge. A registry-only entry (one
   without `path`), `git`, `version`, `workspace = true`, `optional`,
   `default-features` and `features` fields (a feature list that names a
   package included), comments, and every other key, field or table
   contribute nothing. A candidate that resolves to the package itself is
   rejected as `DEPENDENCY_SELF_EDGE`, as in every ecosystem: it is neither
   dropped nor drawn.

These shapes are out of scope: a conforming reader need not handle them, the
shared fixtures do not use them, and the repository's manifests avoid them.
They are multi-line strings (`"""` or `'''`) and everything inside them,
including a line inside one that looks like a header (this procedure would
end the table there); dotted keys that spell a dependency or a dependency
table (`foo.path = "..."` in an inline dependency table, `x.y = "..."` in a
dependency sub-table, `dependencies.foo.path = "..."` at the root, or
`dependencies.foo = { ... }` under `[target.<cfg>]`); inline tables that
spell a dependency table (`build-dependencies = { foo = { path = "..." } }`
under `[target.<cfg>]`, `target = { ... }` at the root); a multi-line value
with a continuation line that begins with `[` and ends with `]` (which this
procedure reads as a header) when that value is not the continuation of an
inline dependency entry; and escape sequences in keys and header segments,
which are compared verbatim. Out of scope means that a lenient reader
following this procedure may drop, or invent, an edge for such a manifest.
CI does not depend on that: the Go reference tool, which is the tool CI
plans with, also reads every Rust and WASM package manifest with a strict,
fail-closed reader (`12-build-system.md`). That reader refuses a manifest
that uses a multi-line string anywhere, and one that writes into
`[dependencies]`, `[build-dependencies]`, `[build_dependencies]` or a
`[target.<cfg>.…]` form of them in any shape this procedure does not model
(including every dotted-key and inline-table shape above), so such a
manifest stops the plan instead of silently losing an edge. It also refuses
workspace inheritance in those tables (`name = { workspace = true }`, or a
`workspace` key in a `[D.N]` sub-table, quoted or not): Cargo takes such an
entry's path from the workspace root's `[workspace.dependencies]`, which
this procedure never reads, so under step 5 it would contribute nothing
while Cargo links it. Shared fixtures also avoid
`[dev-dependencies.<name>]` and `[target.<cfg>.dev-dependencies.<name>]`
sub-tables: they contribute no edge under this contract, but the Go reference
tool's separate fail-closed test-trigger reader refuses them, so such a case
would fail there instead of proving an absent edge.

For Ruby `.gemspec` manifests, dependency candidates come only from the first
quoted gem-name argument of `add_dependency` and `add_runtime_dependency`
calls on the `Gem::Specification.new` block receiver. The two methods are
runtime-dependency synonyms for graph purposes. Resolvers ignore gem identity,
summary and description text, file and require-path lists, metadata, comments,
`add_development_dependency` calls, and every other field or method. Both Ruby
quote forms and optional call parentheses are accepted; the gem name is matched
case-insensitively against known Ruby package aliases.

For Swift `Package.swift` manifests, dependency candidates come only from the
quoted relative path in local `.package(path: "...")` declarations. The final
path component is matched case-insensitively against known Swift package
directory aliases. Resolvers ignore package and product identity, target and
product dependency names, external `.package(url: ...)` declarations, source
text, string literals, line and block comments, and every other initializer or
field. Absolute paths and paths whose final component is empty, `.` or `..` do
not create internal graph edges.

For Perl manifests, dependency candidates come only from top-level `requires`
statements in the root `cpanfile`. A statement is top-level only when it begins
outside every Perl block; `requires` calls inside `on ... => sub { ... }` phase
blocks are not runtime graph edges. Resolvers ignore root `Makefile.PL`
dependency tables, package identity, abstracts and other metadata, comments,
test/develop/configure/build phase requirements, and every other statement.
Both Perl quote forms are accepted and an optional version argument is ignored.
The dependency name is matched case-insensitively against the package
directory's exact, kebab-case, and snake-case aliases; the corresponding
`coding-adventures-` and `coding_adventures_` distribution aliases; and the
exact module name declared by the root `Makefile.PL` `NAME` field. The
`Makefile.PL` `NAME` field contributes an alias only and never contributes an
edge.

### 3. Graph and scheduling

Required cases cover the empty graph, isolated nodes, chains, diamonds,
multiple components, cycles including a disconnected ready component that
still yields no partial output, affected dependents, prerequisite closure,
independent levels, and failure propagation.

Each graph edge is the ordered pair `[prerequisite, dependent]`. Successful
graph results reproduce the canonical edge set in ordinal qualified-name order,
first by prerequisite and then by dependent, independent of input edge order,
and contain every declared package exactly once across prerequisite-first
levels. All currently ready packages form one level, packages inside a level
are sorted by qualified name, and a package may enter the next level only after
every prerequisite has entered an earlier level. This deterministic Kahn
traversal handles isolated nodes and disconnected components without inventing
edges.

A cycle is a build-plan error with empty result object and exactly one stable
error diagnostic `GRAPH_CYCLE`; adapters must not return a partial order even
when an acyclic component or initially ready package could otherwise be
scheduled. An empty package and edge set succeeds with empty edges and levels.
Graph input
is process-free and bounded to 4,096 unique package names and 16,384 unique
edges. Result edges are bounded to 16,384; levels and every level are each
bounded to 4,096 package names. If package `A` fails during later execution,
every transitive dependent of `A` is `dep-skipped`; unrelated packages may
continue. Failure propagation remains an execution-domain contract and is not
modeled as a graph operation.

### 4. Diff selection

Git-diff fixtures provide changed repository-relative paths rather than invoking
the host Git binary. Implementations MUST map:

- package-local changes to that package;
- shared workflow/toolchain changes to the declared toolchain set;
- strict Starlark `srcs` globs only to matching packages;
- package changes to all transitive dependents; and
- changes outside known packages according to the explicit conservative
  fixture policy: select all declared packages or return an error.

For `source_mode: "package_prefix"`, a changed path selects the package when
the path equals `rel_path` or is a descendant of `rel_path`; no glob match is
required. For `source_mode: "strict_globs"`, only an exact recursive BUILD
front or a package-relative source-glob match selects the package.

A changed path equal to or below a declared strict-glob package root is known
even when it matches neither a source glob nor an exact BUILD front. Such a
path remains unselected and MUST NOT trigger unknown-path policy. BUILD-front
recognition is limited to the exact basenames `BUILD`, `BUILD_windows`,
`BUILD_mac`, `BUILD_linux`, and `BUILD_mac_and_linux`; names such as
`BUILD_debug`, `BUILD.bak`, or `BUILD_windows.old` are ordinary known package
paths and do not select the package unless a declared source glob matches.

Every `forced_packages` entry seeds `changed_packages` before changed-path
classification. Package-local and repository-boundary matches add to the same
seed set. `affected_packages` is the seed set plus every transitive dependent.
`prerequisite_packages` is the transitive prerequisite closure of the affected
set, excluding packages already affected. All three lists are sorted by
qualified name. Structural, boundary, match-limit, and unknown-path errors
still return an empty result rather than a partial forced selection.

Cargo test-trigger selection is a second, narrower `diff_selection` operation
over already materialized package names, ordinary graph edges, test-trigger
relations, and changed-package seeds. It does not parse `Cargo.toml`; manifest
reading and repository discovery remain separate resolution concerns. The
operation computes the ordinary dependent closure of the changed seeds, adds
the direct test-trigger targets of packages in that closure exactly once, then
computes ordinary prerequisites of the union. A trigger target does not gain
its graph dependents, a trigger relation is not followed transitively, and
prerequisites added in the last step do not fire triggers. Trigger relations
therefore remain outside the dependency graph and may contain cycles. The
three result lists are sorted `changed_packages`, `affected_packages`
(dependent closure plus one-hop trigger targets), and
`prerequisite_packages` (ordinary prerequisite closure excluding affected
packages).

This operation is bounded to 4,096 packages, 16,384 graph edges, 16,384
test-trigger relations, and 4,096 changed seeds. Cardinality ceilings are
checked in that order before element validation. Package and graph validation
then precede graph-cycle detection; relation endpoint, self-edge, and duplicate
validation precede changed-seed duplicate and endpoint validation. Every
failure returns no partial selection and one stable `TEST_TRIGGER_*`
diagnostic. The checked fixture tranche pins one-hop selection, prerequisite
closure after the hop, a trigger cycle outside an acyclic graph, the empty
request, an unknown relation endpoint, and an ordinary graph cycle. The
operation accepts inert values only and gains no filesystem, Git, process,
environment, network, clock, randomness, or credential authority.

Package-local metadata selection is a third `diff_selection` variant. Its
options are exactly the path-selection options above plus the required
constant `metadata_policy: "package_local"`; the original path-selection
options never carry the field. Under the policy, a changed path inside a
`package_prefix` package whose package-relative path is exactly
`CHANGELOG.md`, `required_capabilities.json`, `effect_certificate.json` or
`assurance_report.json`, exactly one of the root BUILD-front names `BUILD`,
`BUILD_linux`, `BUILD_mac`, `BUILD_mac_and_linux` or `BUILD_windows`, a direct
child of `CHANGELOG.d/` ending in `.md`, or a descendant of `evidence/` ending
in `.json`, `.cnf` or `.drat` (every segment non-empty and neither `.` nor
`..`), marks that package *local*. Matching is
case-sensitive, root-only and closed by type, so `README.md`,
`docs/CHANGELOG.md`, `x/evidence/y.json`, `changelog.md`, `evidence.bindings`,
`evidence/run.sh`, `CHANGELOG.d/nested/x.md`, a file named `CHANGELOG.d`,
`nested/BUILD`, `BUILD.bak`, `BUILD_debug`, `BUILD_Windows` and `build` are
ordinary paths. Every other selection rule is unchanged: strict-glob
packages (including their BUILD fronts at any depth), nested or misspelled
front names, forced seeds, repository-boundary consumers and the unknown-path policy all
seed ordinary changed packages. A local package that is also an ordinary seed
is ordinary. Then:

- `changed_packages` is the ordinary seeds plus the local packages;
- `affected_packages` is the dependent closure of the ordinary seeds plus the
  local packages, so a local package reaches none of its dependents; and
- `prerequisite_packages` is the prerequisite closure of the affected set,
  excluding affected packages, as before.

Every changed path in the contract is an addition or modification. A host
that knows a path was deleted, renamed away or changed type (for example from
`git diff --name-status`) MUST treat it as an ordinary path, because packaging
that lists a file needs it to exist in a dependent's build; a host that
cannot tell MUST also treat it as ordinary. Platform BUILD-front selection is
likewise a host concern outside this pure operation: a host MUST classify
local packages from the same platform-filtered path list as ordinary ones, so
that a package is never dropped from both. A host MUST treat a root BUILD front
as an ordinary path unless it knows the front was modified in place, is the
front its platform selects, is a shell (non-declarative) BUILD, is not executed
or read by another package's BUILD, neither carries nor gains/loses the
platform-unsupported protocol, and belongs to an ecosystem in which dependents
build prerequisites from source. A host that cannot establish all of these
MUST treat it as ordinary. Backslash spellings are not
portable fixture paths and are rejected by the schema; hosts treat them as
ordinary paths.

The listed files are those the package's own BUILD may check but no
dependent's build or test can read; `code/specs/12-build-system.md`
("Package-local metadata") records the repository evidence for each. The
fixtures use the distinct `package-metadata-selection-*.json` filename prefix
and `diff-selection/package-metadata-` id prefix and pin a metadata-only
change of every listed class, a source change beside metadata, README and
nested, misspelled, case-varied and file-shaped lookalikes, disallowed
extensions and nesting under `evidence/` and `CHANGELOG.d/`, root BUILD
fronts alone and beside metadata, nested, backup, unknown-suffix and
case-varied BUILD-front lookalikes, strict-glob and forced packages, and a
repository-boundary consumer of a capability manifest. Implementations that
dispatch every flat case by domain and do not implement the policy must skip
cases whose options carry `metadata_policy`, as they skip
`trigger_relations`.

The adapter must not read the caller's real checkout, Git config, hooks, or
credentials.

When at least one changed path is outside every declared package and repository
source boundary, `unknown_path_policy: "all"` selects every declared package.
With `unknown_path_policy: "error"`, the operation returns an empty result
object and stable error diagnostic `DIFF_UNKNOWN_PATH`; it must not return a
partial selection.

Diff selection applies one fixed operation-wide ceiling of 50,000,000 declared
match-work units. After structural, schema, path, package-root, glob, edge,
reference, and optional repository-boundary digest validation, but before any
glob matcher call or unknown-path policy, implementations MUST complete one
conservative preflight. For every `strict_globs` package, cache the sum of
`pattern Unicode-scalar count + 1` across every declared source glob. For every
changed path equal to or below that package root, multiply that cached factor
by `package-relative path Unicode-scalar count + 1` and add it with checked
arithmetic. Recursively located exact BUILD-front basenames `BUILD`,
`BUILD_windows`, `BUILD_mac`, `BUILD_linux`, and `BUILD_mac_and_linux` are
known package inputs but contribute zero match work. The preflight charges all
applicable patterns even when an early pattern would match. Exactly
50,000,000 units proceeds; overflow or a total above the ceiling returns an
empty result and exactly one stable error diagnostic
`DIFF_MATCH_LIMIT_EXCEEDED`, without calling the matcher. Consequently,
structural and repository-boundary errors precede the match ceiling, while the
match ceiling precedes unknown-path handling. A successful oracle expectation
MUST reject an adapter error rather than accepting it as an alternative
outcome.

The Go operational reference MUST expose this graph and diff-selection domain
through one typed, process-free module boundary. Its package-local suite MUST
discover the exact eight `graph-*.json` and twelve `diff-selection-*.json`
cases in the checked v1 corpus and evaluate every case through that production
boundary. The boundary accepts only caller-owned immutable values: fixture
decoding, checkout discovery, Git invocation, filesystem reads, environment
inspection, network access, and process launch remain outside it. Go MUST
return the same canonical graph levels, closure sets, stable error codes,
repository-boundary digest behavior, Unicode-scalar match-work accounting, and
structural validation precedence specified above. This native core does not by
itself claim a neutral adapter or additional host authority.

The C# build-tool engine shared with the F# front door MUST expose equally
process-free, typed graph and diff-selection operations. Both native test suites
MUST discover and evaluate the exact eight `graph-*.json` and twelve
`diff-selection-*.json` cases through production operations, pinning the case-ID
roster so additions cannot be silently ignored. The F# suite MUST enter through
explicit F# facade functions, not call the C# operations directly. The shared
engine MUST retain the exact structural, boundary-digest, Unicode-scalar
match-work, strict portable glob, cycle no-partial-output, and diagnostic
precedence rules above; legacy repository traversal and Git diff methods do
not satisfy this pure-domain contract. Native fixture loading may read the
checked-in corpus, but the operations MUST accept only already-materialized
values and gain no filesystem, process, environment, Git, network, clock,
randomness, or credential authority. This adoption alone does not make either
neutral execution adapter ready.

The Ruby build-tool engine MUST likewise expose process-free graph and
diff-selection operations that dynamically consume the exact eight graph and
twelve diff-selection cases through production code. Its native test suite
MUST pin the case-ID roster and reject any missing or extra case. Ruby MUST
return canonical prerequisite-first levels, stable empty-result failures,
sorted dependent and prerequisite closures, strict portable glob selection,
exact shared repository-input fanout, boundary-digest verification, and the
operation-wide 50,000,000-unit Unicode-scalar match-work preflight with the
same validation and diagnostic precedence. The existing checkout-coupled
`GitDiff.map_files_to_packages` and resolver graph may delegate to this core,
but cannot substitute for fixture exercise of the pure operations. Fixture
JSON loading stays in tests; the core MUST NOT read a checkout or invoke Git,
the filesystem, environment, processes, network, clock, randomness, or
credentials. Passing these cases does not claim a ready neutral execution
adapter.

The Swift build-tool engine MUST expose an equally process-free, typed graph
and diff-selection core. Its native test suite MUST discover and evaluate the
exact eight `graph-*.json` and twelve `diff-selection-*.json` cases through
production operations, pinning the case-ID roster. The core MUST enforce the
same declared-node and edge bounds, canonical prerequisite-first levels,
no-partial-output cycle failure, exact BUILD-front recognition, strict portable
globs, repository-boundary digest and exact shared-input fanout, sorted
dependent/prerequisite closures, and one operation-wide 50,000,000-unit
Unicode-scalar match-work preflight before matching. Structural and boundary
diagnostics precede the ceiling; the ceiling precedes unknown-path handling.
Fixture decoding and any host Git or checkout access remain outside this
core. Existing Swift front-door code may delegate to it but MUST NOT cause the
pure operations to gain filesystem, process, environment, network, clock,
randomness, or credential authority. Native case coverage alone does not
claim a ready neutral execution adapter.

The Haskell build-tool engine MUST expose a typed, process-free graph and
diff-selection core with the same input limits, prerequisite-first levels,
cycle no-partial-output, exact BUILD fronts, strict portable globs,
repository-boundary digest and shared-input fanout, sorted closure sets, and
50,000,000-unit Unicode-scalar match-work preflight. Its native Hspec suite
MUST discover and evaluate the exact eight `graph-*.json` and twelve
`diff-selection-*.json` cases through those production operations and pin the
case-ID roster. Structural and boundary failures precede match-work failures;
match-work failures precede unknown-path policy. Fixture decoding and all
checkout, Git, filesystem, process, environment, network, clock, randomness,
and credential access remain outside the pure core. Native package tests are
not a neutral adapter and do not change Haskell adapter readiness.

### 5. Hashing and cache

Required behavior:

- sort normalized relative paths before hashing;
- exclude generated, dependency, VCS, cache, and temporary directories;
- include applicable BUILD and manifest files;
- include OCaml `.ml`, `.mli`, and `.opam` sources plus exact `dune`,
  `dune-project`, and `.ocamlformat` metadata names;
- hash source and manifest contents as raw bytes without decoding them through
  the host locale, and encode normalized relative paths explicitly as UTF-8;
- when a subprocess supplies the digest primitive, write its standard input in
  binary mode so NUL, non-ASCII, and malformed text bytes are preserved;
- preserve file boundaries unambiguously;
- combine dependency hashes in deterministic graph order;
- invalidate dependents when a prerequisite hash changes; and
- recover from a missing or corrupt cache with a stable diagnostic.

Before extension or declared-source filtering, every source collector prunes a
directory when any exact case-sensitive path component is one of `.git`,
`.hg`, `.svn`, `.venv`, `.tox`, `.mypy_cache`, `.pytest_cache`, `.ruff_cache`,
`.stack-work`, `__pycache__`, `node_modules`, `vendor`, `dist`,
`dist-newstyle`, `_build`, `blib`, `build`, `target`, `.claude`, `Pods`, `.gradle`,
`.dart_tool`, `gradle-build`, `deps`, `.build`, `.cargo`, or `cover`.
Similarly named source components, including `_Build`, `Blib`, `blib-example`,
`_build-example`, `Dist-newstyle`, and `dist-newstyle-example`, remain eligible. Collectors do
not traverse symlink or reparse-point components. The rule is lexical over
bounded normalized candidate records and does not grant filesystem authority.

Fixtures provide file bytes. Implementations MUST NOT include host metadata,
absolute paths, mtimes, ownership, locale, or directory enumeration order.

#### Language source-input registry v1

> **Frozen and superseded.** Under
> [`build-tool-package-inputs.md`](build-tool-package-inputs.md), the v1
> registry and its cases are frozen at that document's phase 1. Its generic
> rules continue as the v2 language profile (§11 there). Its
> `package_exact_inputs` rows move into package-owned, append-only input
> logs (§4 there).

Source-collection cases do not choose their own extension or metadata
allowlists. The versioned
`code/specs/fixtures/build-tool-v1/language-source-input-registry.json` file is
the only language-to-input authority. A case supplies a canonical `language`,
the registry digest, its collection mode, and inert candidates. Unknown
language identifiers fail closed. Every native adoption test MUST load this
exact registry, prove complete equality with its production lookup, reject
missing and undeclared-extra selectors, and exercise the production lookup
rather than a test-only copy.

##### ADJ rulebook packages

`adj` is the bucket for ADJ rulebook packages (design: `ADJ-PACKAGES.md`,
section 7.1). Its rules differ from every other bucket, and all of them fail
closed.

- **Identity is the whole path below `code/packages/adj`.**
  `code/packages/adj/facts/physics` is `adj/facts/physics`. Basename identity
  would give `adj/physics` to both `facts/physics` and `formulas/physics` and
  stop discovery with `DUPLICATE_PACKAGE_IDENTITY`. A namespace or name that
  spells another language does not change the bucket. `code/programs/adj`
  keeps the ordinary program identity.
- **Every `adj-package.json` must belong to a package that is built.**
  Discovery reports nothing about a directory it never reaches, so the manifests
  are searched for separately: `code/packages/adj` in full (skipped and ignored
  directories included), and the rest of the repository through version
  control's list of tracked and non-ignored files (a full walk when there is no
  such list). The run stops with `ADJ_PACKAGE_UNBUILDABLE`, exit 2, naming each
  path, when a manifest is outside `code/packages/adj/<...>/`; has a segment
  below `adj` that discovery skips (such as `build`, `dist`, `target`, `vendor`
  or `specs`) or that is literally `packages` or `programs`; is below a
  directory that has a BUILD file; has no BUILD file beside it that each of Linux, macOS and Windows would run;
  or is spelled in another letter case. A symbolic link inside
  `code/packages/adj` is refused the same way. This check does not depend on
  `-validate-build-files`.
- **Dependencies are checked, not filtered.** The run stops with
  `ADJ_DEPENDENCY_INVALID`, exit 2, naming the package and the entry, when a
  `# build-tool: deps=` entry of an ADJ package names no discovered package,
  when `rust/adj-lang-cli` is not among the entries, or when a key of
  `adj-package.json` `dependencies` has no matching `adj/<key>` entry. A
  manifest that is not one JSON object, or repeats a key, is an error too.
  So are a `# build-tool:` line that is not a readable `deps=` line and a
  Starlark BUILD, whose declared `srcs` would narrow change detection.
- **Its inputs are every regular file of the package**, golden files of any
  suffix included, except the root `README.md`, `CHANGELOG.md` and
  `CHANGELOG.d/`, and except generated-artifact directories such as `target/`.
  A file named in the manifest's `files` is always an input, documentation and
  generated-directory names included; a listed file that is missing, linked or
  outside the package fails the hash. The registry row (`*.adj`,
  `adj-package.json`, `adj-lock.json`, the universal BUILD fronts and root
  `required_capabilities.json`) still defines source evidence.

The location, dependency and input rules above are implemented by the Go tool,
which CI runs. The ports still hash only the registry row and do not perform
either check.

`adj` is also a canonical CLI language (`-language adj`), because the registry
must cover every canonical CLI language exactly once.

An ADJ package is data. Its toolchain is `rust`, because its BUILD runs the
Rust ADJ tooling. Its BUILD declares that in the usual way for a
cross-language BUILD: `# needs-toolchain: rust` and
`# build-tool: deps=rust/adj-lang-cli`, followed by any `adj/<ns>/<name>` it
imports. The build tool does not turn `adj-package.json` `dependencies` into
graph edges itself; it requires `deps=` to list them.

The registry has seven non-overlapping input roles:

- `recursive_suffixes` are primary-language suffixes accepted below any
  retained directory;
- `recursive_exact_basenames` are reviewed exact metadata names accepted below
  any retained directory;
- `root_exact_basenames` apply only to a file directly in the package root;
- `root_variable_suffixes` are variable-name manifests accepted only in the
  package root;
- `root_exact_relative_paths` are reviewed fixed package-relative inputs that
  apply to every package in the language lane;
- `package_exact_inputs` bind a closed set of fixed package-relative paths to
  one exact repository-relative package root; and
- `scoped_inputs` are bounded `native_companion` or `resource` selectors made
  from one exact relative directory prefix plus closed suffix and exact-name
  sets. They never behave as regular expressions or arbitrary globs.

Every fixed-path entry names one complete package-relative path and matches
only that spelling. Language-wide `root_exact_relative_paths` are appropriate
only when every same-lane package with that exact path consumes the same role.
`package_exact_inputs` require an exact canonical package root, a durable owner
and reason, a tracked-file projection, and a concrete source or BUILD consumer.
Near names, renamed paths, sibling files, the same relative path in another
package, and other files sharing the registered suffix remain excluded. Both
fixed-path roles apply in extension and declared-source modes because an
explicit declared-source glob cannot safely erase an independently consumed
BUILD input.

The two repository site packages are TypeScript build surfaces even though
their legacy build-graph identities remain `unknown/blog` and
`unknown/landing-page`. Their authored inputs are therefore admitted only by
two TypeScript `package_exact_inputs` rules bound to the canonical roots
`code/sites/blog` and `code/sites/landing-page`. The blog rule contains exactly
the checked Markdown posts under `data/`, their persisted-identity JSON
sidecars, the checked SVG asset, and its sidecar. The rule lists every post
spelling explicitly (it is not a glob); the blog verifier and product test
derive their expected routes from `data/*.md`, and the corpus test derives the
expected registered post set from the same directory, so a post added without
registration fails closed. The landing-page rule contains
exactly `data/index.landing`, its persisted-identity sidecar, the checked JPEG
asset and sidecar, and root `landing.css`. The sidecars are inputs because both
pipelines enable persisted identities; the stylesheet is an input because the
landing renderer reads it directly. No language-wide `.md`, `.landing`, image,
sidecar, `data`-directory, or root-CSS selector is implied. A new or renamed
authored site file must receive an explicit tracked registration before it can
affect the package digest, and the neutral corpus must prove that same-shaped
files in ordinary TypeScript packages remain excluded.

Every scoped rule is inclusion-only. A registry rule MUST NOT mask a primary
source or metadata input. Exact generated-component pruning is the only v1
exclusion mechanism and always runs before selector matching.

Test-resource selectors MUST cover every extension that a package's test
sources read or embed below the selected test subtree. A fixture-only edit must
change the owning package digest, and the normal changed-path selector must
still choose that package. This includes language-neutral formats such as
Mermaid `.mmd` files when tests consume them: the TypeScript
`mermaid-diagram-image` tests read `.mmd` fixtures, and Rust
`mermaid-diagram-ir-json` tests embed `.mmd` golden inputs. A registry's test
resource suffix list is a cache-input contract, not a list limited to the
language's source-code suffixes.

This registry is deliberately package-root relative. It MUST NOT widen a
package digest to ambient ancestor directories or use a broad selector to
recover files hidden by generated-component pruning. Exact consumed workspace
inputs above a package root and exact tracked pruning exceptions require a
separate repository-relative boundary contract with explicit ownership,
containment, collision, and secret-exclusion rules. Native registry adoption
is incomplete until that dependent contract is implemented; untracked local
configuration, SDK paths, signing material, credentials, and secrets remain
ineligible.

The universal root-only `required_capabilities.json` input is included for
every language because changing a package capability profile changes the
security policy of its generated artifact. The five exact BUILD fronts remain
universal inputs. They and root-only inputs are included in both extension and
declared-source modes. Recursive and scoped language selectors apply in
extension mode; declared-source mode instead uses the target's explicit
portable globs. Generated-component pruning and inert link/reparse boundaries
run before either mode and cannot be undone by any selector.

Portable character classes retain Python `fnmatchcase` literals, negation by
leading `!`, ascending `x-y` ranges, literal leading or trailing `-`, literal
leading `]`, and unmatched `[` as a literal. They reject descending ranges and
the ambiguous class operators `--`, `&&`, `~~`, and `||`; implementations MUST
reject such a glob before matching rather than inherit host-regex behavior.
Callers that receive a list of declared globs MUST compile and validate the
complete list before enumerating or matching any candidate. An invalid later
pattern therefore cannot be hidden by an earlier match. Implementations SHOULD
retain the compiled form for the complete operation so parser work is linear in
the declared patterns rather than repeated for every candidate. The host API
MUST expose invalid-pattern failure as a stable typed error or exception rather
than silently treating the rejected syntax as a non-match.

Registry selectors are exact, case-sensitive, NFC strings sorted by raw UTF-8
bytes. The closed schema rejects unknown fields, unsupported versions,
unbounded arrays, unsafe suffixes, basenames with separators, unsafe relative
paths, and arbitrary matching syntax. Semantic validation rejects controls and
format/bidirectional controls, absolute/drive/UNC/device/extended paths,
alternate-data-stream syntax, dot or empty components, trailing dot/space,
Windows-reserved basenames, path-prefix conflicts, generated-component scope
prefixes, scoped/global and fixed-path/suffix match-set overlap, and duplicate
selectors within or across roles. NFC and full-casefold aliases also collide
unless one same-role alias group declares the intentional case-sensitive
alternatives. Alias groups cannot authorize a cross-role collision. Candidate
paths additionally reject control/format text, NFC/full-casefold platform
identity aliases, and impossible file-prefix pairs. Descendants may appear
below an explicitly inert link or reparse candidate only to prove that the
collector prunes that boundary.

The registry is bounded to 32 languages, 256 selectors per role, 64 scoped
rules per language, 256 selectors per scoped rule, 4,096 selectors in total,
and the runner's normal strict-JSON byte/depth ceilings. Candidate count,
decoded bytes, and result count retain the closed source-collection limits.
Registry identity is lowercase SHA-256 over the ASCII domain separator
`coding-adventures/build-tool-language-source-input-registry/v1`, one NUL,
the unsigned 64-bit big-endian canonical-byte length, and canonical compact
UTF-8 JSON bytes with lexicographically sorted object keys and arrays already
in their required semantic order. The digest is identity, not authority; it
cannot enable execution or host access.

Neutral candidate snapshots may prove selector, precedence, pruning, digest,
unknown-language, and collision behavior in memory. Symlink, junction,
reparse, hardlink, handle-race, and real filesystem enforcement remain required
in each native engine-adoption child and are not inferred from the neutral
snapshot.

The Swift build-tool package-registry adoption keeps one immutable native
projection of this registry beside the production collector. Its tests decode
the checked JSON registry itself and compare every universal selector,
language entry, scoped rule, package-exact rule, case-alias group, owner, and
reason with that production projection. The collector then resolves all seven
input roles from the same projection: universal BUILD names remain recursive;
universal and language root basenames plus variable manifest suffixes remain
root-only; fixed relative and exact-package paths apply in both modes; and
recursive plus scoped selectors apply only in extension mode. Unknown
languages fail before enumeration. This equality test is adoption evidence,
not runtime authority: the Swift executable does not locate or decode a
repository fixture when it hashes a package.

The adoption evidence also recomputes the domain-separated canonical JSON
digest, checks every consumed case pin, binds conventional
`code/packages|programs/<lane>` roots to the selected language, requires a
package-name component, and applies the candidate ceiling during incremental
immediate-child enumeration before bounded sorting. A TypeScript root below
`code/sites` is valid only when it is an exact three-component
`code/sites/<site>` root named by that TypeScript registry entry's
`package_exact_inputs`; unregistered, nested, differently cased, or non-
TypeScript site roots fail closed.

The Go build tool keeps its own generated, typed, immutable projection beside
the production hasher. The generator consumes the checked neutral JSON and
emits both the complete registry value and its pinned domain-separated digest;
production source collection never locates or decodes the repository fixture.
Tests decode the checked registry and compare every universal selector,
language entry, scoped rule, package-exact rule, case-alias group, owner, and
reason with the generated projection. They also rerun the generator and require
byte-for-byte equality with the checked Go source, so an edited fixture cannot
leave a stale production selector behind.

The Go collector resolves all seven roles from that projection. Universal
BUILD names remain recursive; universal and language root basenames plus
variable manifest suffixes remain root-only; fixed relative and exact-package
paths apply in both modes; recursive and scoped selectors apply only in
extension mode. Exact-package selection derives and validates either a
canonical `code/packages|programs/<lane>/<name...>` root whose encoded lane
equals the requested language, or one of the exact TypeScript
`code/sites/<site>` roots registered by a TypeScript package-exact rule. It
must not infer that arbitrary `code/sites` packages are TypeScript. Unknown
languages fail before the package root is inspected or walked. Generated-tree
pruning remains exact and case-sensitive, and neither a declared glob nor a
package-specific selector can reopen a pruned directory or inert link boundary.

The Python build tool packages a byte-for-byte snapshot of the checked
language source-input registry as package data. A deterministic sync command
refreshes that snapshot from the checked neutral JSON; tests require complete
structural equality and the same domain-separated digest, and exercise the
production selector through every package-local neutral case. Runtime hashing
loads only its installed package data, never searches for a repository fixture.
Its lookup uses all seven roles with the same extension-versus-declared
precedence, exact generated-component pruning, and inert link boundaries.
Unknown languages fail before enumeration. Exact-package selection requires a
canonical `code/packages|programs/<lane>/<name...>` root agreeing with the
language, or one of the two exact registered TypeScript site roots; unrelated
`code/sites` roots do not acquire TypeScript authority. This package-local
adoption does not include the separate repository-boundary source registry,
Git-index proof, or boundary reverse-diff selection.

The Ruby build tool likewise packages a byte-for-byte snapshot of the checked
language registry beside its production hasher. A deterministic sync command
copies the checked neutral JSON; the native suite compares the whole snapshot,
recomputes its domain-separated digest, and drives every package-local neutral
case through the production collector. Runtime collection loads only installed
package data, never a repository fixture. Its exact lookup implements all seven
roles, universal BUILD and root-only capability inputs, extension/declared
precedence, and generated-component pruning. Unknown languages fail before
enumeration. Package-exact inputs require a canonical language-matched
`code/packages|programs/<lane>/<name...>` root, except that TypeScript may use
only the two registered exact `code/sites/<site>` roots. This adoption does not
claim the separately owned repository-boundary or atomic native-snapshot work.

The TypeScript build tool packages a byte-for-byte JSON snapshot of the same
checked language registry beside its production hasher. A deterministic sync
command refreshes only this package-data snapshot from the neutral fixture;
the native suite compares complete structural equality, recomputes the
domain-separated canonical digest, and drives every package-local neutral
source-collection case through the production selector. Runtime collection
loads installed package data only, never searches for the repository fixture.
It resolves all seven roles with universal BUILD names, root-only capability
and language metadata, exact package-root inputs, extension/declared
precedence, and exact generated-component pruning. Unknown languages fail
before enumeration. Exact package paths require a canonical
`code/packages|programs/<lane>/<name...>` root matching the declared
language; only the two registered TypeScript `code/sites/<site>` roots are
also valid. This package-local adoption does not claim the separately owned
repository-boundary reverse diff, tracked-index snapshot, or digest work.

The Perl build tool packages a byte-for-byte JSON snapshot of the checked
language source-input registry alongside its production hasher. A deterministic
sync command refreshes that package data; tests compare the complete decoded
projection and domain-separated digest with the neutral registry, then drive
each package-local source-collection case through the production selector.
Runtime collection must never search for the repository fixture. Universal
BUILD and root-only capability inputs, all seven registry roles, exact
generated-component pruning, and extension-versus-declared precedence apply.
Unknown languages fail before enumeration. Package-exact inputs require an
anchored canonical lane-matched package root, except the two registered
TypeScript site roots; isolated unit packages may use global selectors but
never acquire package-exact authority. This package-local adoption does not
claim repository-boundary inputs, stable native snapshots, dependency digests,
cache persistence, or front-door hash-mode activation.

The Elixir build tool keeps the same complete immutable package-local registry
projection as generated Elixir source in its own build-tool package. This shape
ensures that changing the projection itself changes the build tool's own source
digest without broadening the global language selector. A deterministic sync
command and native tests compare its embedded JSON bytes and decoded structure
with the checked neutral registry, recompute the domain-separated digest, and
exercise every package-local neutral source-collection case through the
production selector.
The runtime hasher never locates a repository fixture. Its pure selector applies
all seven roles, universal BUILD fronts, root-only capability inputs, exact
generated-component and inert-link pruning, and extension-versus-declared
precedence; unknown languages fail before any native directory walk. Its
package-root binding follows the canonical lane-matched roots and only the two
registered TypeScript site exceptions. Native package hashing then sorts
normalized relative UTF-8 paths by raw bytes and hashes path-length, path,
content-length, and raw-content frames under Hashing v1. Dependency digest
framing, repository-boundary inputs, cache persistence, and stable retained-
handle native snapshots remain separate owners and are not claimed here.

Swift and the shared C#/F# engine complete this package-local projection with
the repository-relative boundary registry, tracked-regular-file evidence, and
an exact reverse diff index. Their native readers remain responsible for
proving stable tracked bytes; the process-free oracle below receives only the
validated boundary and caller-supplied bytes. Other engines must not claim
shared or generated-pruning-exception inputs until their dependent adoption
owners implement the same boundary.

For the exact Rust `code/packages/rust/engram-wasm` package root, one
`package_exact_inputs` rule includes the BUILD-executed `js/smoke.mjs`, its
exact `js/engram-mosaic-host-wasm.mjs` import, and the exact
`pkg/engram_engine.wasm` bytes that the smoke host loads. This registration
does not authorize JavaScript, module, WebAssembly, generated-output, `js/`, or
`pkg/` suffix/directory families. A conforming projection includes those three
tracked paths and rejects case variants, renamed modules, sibling scripts, the
same relative path under another Rust package, and other `.wasm` files.

#### Repository source-input boundary v1

> **Frozen and superseded.** Under
> [`build-tool-package-inputs.md`](build-tool-package-inputs.md), this
> boundary is frozen at phase 1. Its rows become consumer-declared `reads` /
> `test-reads` or toolchain derivations (§4 and §6 there), and the file is
> retired at phase 4.

The package-relative language registry cannot authorize files above a package
root, and its generated-component rule intentionally prunes `.cargo` and
`vendor`. The closed
`code/specs/fixtures/build-tool-v1/repository-source-input-boundary.json`
registry is the only v1 authority for exact repository-relative inputs that
cross either boundary. It pins the language-registry digest it extends; a
consumer MUST validate both registries and reject a mismatched digest before
selecting any file.

Each boundary has one canonical id, one `input_origin`, one Cartesian
applicability record, one or more exact input paths, a durable owner, and a
reason. `input_origin` is either a registered implementation lane or the
special `repository` class for language-neutral material outside an
implementation lane. It classifies the input, never the consumer. A case's
`language` MUST instead equal the lane encoded by its `package_root`.

Applicability contains three canonical arrays:

- `exact_roots` names exact package or program roots below a registered
  consumer lane;
- `descendant_roots` names canonical three-component lane roots and applies
  only to package roots strictly below them; and
- `excluded_roots` removes reviewed exact descendants from those broad roots.

For `typescript-workspace-configuration`, `exact_roots` MUST contain every
TypeScript package root with a `BUILD` front whose `tsconfig.json` extends
`../tsconfig.base.json`. The repository test derives that set from the tracked
package roots and compares it to the boundary, so adding such a package also
requires refreshing this registry, the generated C# and Swift projections, and
every fixture and language digest pin that derives from it.

The Haskell shared `cabal.project` boundary applies only to packages that
actually inherit that file. A package-local `cabal.project` replaces the shared
project for that package, so its root MUST be removed from the shared boundary
when the local project is introduced. The checked-in boundary, its digest users,
and the canonical-root test MUST be updated together.

At least one exact or descendant root is required. Every listed input applies
to every selected root in that boundary, so inputs with different consumer
sets MUST be split into separate boundaries. An exact root already covered by
an unexcluded descendant root is redundant and invalid. There is no ancestor
fallback, glob, suffix, regular expression, environment lookup, or implicit
directory permission. Matching additionally requires the candidate to be
declared Git-tracked and a regular file. A symlink or reparse record, an
untracked record, or an exact file outside all applicable roots does not
select.

Three input roles are closed in v1:

- `shared_ancestor` names a direct tracked child of an implementation
  workspace root and applies only to exact or descendant consumers inside
  that same workspace;
- `generated_pruning_exception` names one tracked input contained by every
  consumer root whose path contains exactly the declared component from the
  language registry's generated-directory set; and
- `cross_package_exact` names one tracked `code/` input outside every exact
  consumer root. It has exact consumers only and may cross implementation
  lanes or point to reviewed language-neutral repository data.

A shared input MUST NOT enter any generated component. A pruning exception
MUST remain contained by every consumer, contain its declared generated
component, and keep that component present in the pinned language registry.
Removing a generated component from the language contract therefore
invalidates a stale exception instead of silently widening collection. A
cross-package input cannot be paired with a descendant scope or placed inside
any consumer root.

Input and applicability paths are exact, case-sensitive, NFC repository-
relative paths. Boundary ids, roots, and input records are unique and sorted
by raw UTF-8 bytes. Full-casefold aliases, unsafe or reserved paths, redundant
roots, exact/descendant overlap, input-file path prefixes, and duplicate
authorization of the same input to overlapping consumers fail closed. The
registry permits the same exact input in disjoint boundaries when different
consumer sets require different roles. It is bounded to 256 boundaries, 64
inputs per boundary, 8,192 aggregate consumer scopes, and 32,768 aggregate
input-to-scope authorizations.

The reviewed v1 projection has 27 boundaries, 42 input registrations, 33
unique tracked paths, 513 consumer scopes, and 534 authorizations. It covers
only real consumers of the Haskell Cabal project, Lua lint config, Python uv
workspace manifest, Rust workspace manifest, Cargo target config, and Windows
launcher; exact cross-language Rust-workspace consumers; all direct TypeScript
base-config consumers; five shared Starlark rule files loaded by 86 BUILD
roots; exact human-language verifier/data, neural-learning fixture, and
required-capabilities compiler inputs; and VisiCalc sibling inputs consumed by
real BUILD fronts. The projection deliberately excludes unconsumed Ruby
workspace files, Lua `DIRS`, ordinary package dependency inputs, broad
ambient directories, lockfiles not explicitly listed, user or SDK config,
machine-local files, signing material, credentials, tokens, environment
files, and secrets. Every registered path MUST remain a Git-tracked regular
file with mode `100644` or `100755` in the checked-in projection.

Repository source collection is a process-free `source_collection` operation.
Its input supplies one language, one package root, the boundary digest, and a
bounded inert candidate snapshot. Its output is the UTF-8 path-sorted list of
selected exact repository paths and lowercase SHA-256 content digests. The
digest uses the same length-framed canonical-JSON construction as the language
registry with domain separator
`coding-adventures/build-tool-repository-source-input-boundary/v1`. The
registry and digest are identity, not filesystem, Git, execution, credential,
or host authority. Native engine-adoption children still own no-follow file
opening, repository-root handle retention, regular-file and tracked-state
proof, race defense, bounded reads, and redacted failures.

Several `exact_roots` lists are derived from the repository rather than curated:
every package whose BUILD loads a language's Starlark library rule, every
TypeScript package whose `tsconfig.json` extends `../tsconfig.base.json`, and the
Haskell, Lua, Python-uv and Rust-cargo consumer sets.
`build_tool_conformance.expected_repository_source_exact_roots` is the single
definition of those sets; the corpus test compares the fixture with it. The
fixture, both native projections, the boundary digest pinned in the Go, C#,
Swift and Python tests and in every case fixture carrying `boundary_sha256`, and
the Python test's `scope_count`/`authorization_count` are all functions of that
discovery. They MUST NOT be edited by hand. The maintenance command is:

```
python3 code/scripts/build_tool_conformance.py sync-boundary          # rewrite
python3 code/scripts/build_tool_conformance.py sync-boundary --check  # verify
```

The command is deterministic and idempotent. It locates every rewritten region
by an exact anchored pattern and fails closed (exit 2, nothing written) on an
unrecognised pin or projection format, an emptied boundary, or an old digest
pinned in a file it does not know. `--check` writes nothing and exits 1 with
the added and dropped roots, the digest change and the fix command. The
repo-wide contracts CI job runs `--check` on every pull request, ungated, so
the pull request that adds or removes a package is the one that fails.

The Swift v1 adopter embeds a typed projection equal to the complete checked
boundary registry and verifies its pinned language-registry and boundary
digests. One bounded stage-zero Git-index snapshot proves that each applicable
input is tracked with regular mode `100644` or `100755`; a second identical
snapshot after batch hashing rejects index mutation. Package-local and exact
repository-boundary inputs are deduplicated and raw-UTF-8 sorted by canonical
repository path before the existing length-framed path/content hash. The same
projection supplies an exact boundary-input reverse index for Git diffs, so a
boundary-only modification, deletion, or rename selects every registered
consumer before ordinary dependent and prerequisite closure. Swift never
widens traversal into a generated directory to reach an exception.

The shared C#/F# v1 adopter keeps one immutable typed projection of both
registries in the C# engine used by both front doors. Native adoption tests for
each front door decode the checked registries, compare the complete projections
field for field, recompute both domain-separated digests, and exercise the same
production selectors against every package-local and repository-boundary
`source_collection` case. The F# front door exposes explicit process-free
source-selection and package-digest facade symbols rather than treating a C#
test as sufficient evidence for the delegated lane. Neither executable locates
or decodes the repository fixtures at runtime.

The shared engine applies the language registry's exact generated-component
pruning before extension or declared-source selection, rejects unknown
languages before enumeration, and retains the repository root while collecting
and hashing. Repository-boundary inputs require a pinned-registry match and a
stable bounded Git-index projection proving tracked regular mode before and
after the batch read. Package-local and boundary inputs are deduplicated by
canonical repository-relative path, checked for NFC and portable-identity
aliases, sorted by raw UTF-8 path bytes, and hashed as exact raw bytes with the
Hashing v1 length frames. Collection is bounded to 100,000 candidates, 50,000
selected inputs, 64 MiB per file, and 1 GiB per package. Declared-source
matching is additionally bounded to 50,000,000 work units per package. Before
each attempted glob match, implementations add
`(pattern Unicode-scalar count + 1) * (candidate-path Unicode-scalar count + 1)`
to one checked unsigned counter, fail with `SOURCE_HASH_LIMIT_EXCEEDED` on
overflow or when the total exceeds the ceiling, and stop charging later
patterns for a candidate after its first match. Symbolic links,
reparse points, non-regular files, containment escapes, directory or file
mutation, index mutation, and limit overflow fail closed with one stable
redacted package-hash diagnostic.

This adoption owner covers source selection, boundary integration, reverse
boundary-diff selection, and `package_digest` only. Dependency-name framing,
decoded dependency digests, `dependencies_digest`, `combined_digest`, cache
hit/miss/recovery classification, corrupt-cache diagnostics, and dependent
invalidation remain the separate portable dependency-hashing contract.

The Haskell package-local v1 adopter keeps one immutable native projection of
the complete language registry beside the production collector. Its package-
local tests decode the checked JSON registry, compare every field with that
production projection, recompute the domain-separated digest, and exercise the
same production selector against every package-local `source_collection` case.
The executable does not locate or decode a repository fixture at runtime. It
rejects unknown languages before enumeration, prunes exact generated components
before applying selectors, and resolves all seven language-registry roles with
their declared root, recursive, package, or scoped precedence.

The Haskell collector retains one canonical package root, includes only stable
regular descendants, and verifies link, containment, file, and directory state
around bounded reads. Selected inputs are deduplicated by canonical repository-
relative path, checked for portable NFC and platform-identity collisions,
sorted by raw UTF-8 bytes, and fed in 8-KiB chunks to the repository SHA-256
package using the Hashing v1 unsigned 64-bit big-endian path/content frames.
Selection retains the shared candidate, selected-input, file-byte, package-byte,
and declared-match-work ceilings and reports one stable redacted package-hash
diagnostic on failure. Repository-boundary union, tracked-index proof, and exact
reverse diff selection remain owned by the separate Haskell repository-boundary
adoption child. Dependency hashing and cache classification remain owned by the
separate Haskell dependency-hashing child.

The Lua portable source-hashing core consumes the checked language source-input
registry as package data and accepts only caller-supplied inert candidate and
byte snapshots. It rejects unknown lanes and malformed candidate identities,
prunes exact generated components before every selector, applies all seven
registry roles with their package-root and mode scopes, deduplicates selected
paths, sorts normalized repository-relative UTF-8 path bytes, and computes only
the Hashing v1 `package_digest` from unsigned 64-bit big-endian path/content
frames. Its neutral conformance tests must compare the complete packaged
registry projection and domain-separated digest against the checked corpus,
then exercise the production selector on every package-local case. The pure
module neither walks the host filesystem nor invokes Git, shell tools, or
environment probes. Repository-boundary union/reverse diff, native no-follow
and stable-identity reads, dependency digests, cache persistence, and cache
classification are separate owners; this portable core cannot claim their
authority or completion.

### 6. Starlark

Final parity requires:

- deterministic BUILD evaluation with repository-contained `load()` paths;
- `_ctx` propagation through nested loads using the v1 context schema;
- normalized `os`, `arch`, `cpu_count`, `ci`, and `repo_root` fields;
- filtering of platform-inapplicable `None` commands;
- structured command objects with separate `program` and `args`;
- platform-correct rendering without executing text during evaluation; and
- a declared fallback for legacy targets that do not yet expose structured
  commands.

Once a selected canonical `BUILD` is identified as Starlark, parse, load,
evaluation, target-shape, and structured-command errors are fatal. An
implementation MUST NOT reinterpret that source as legacy shell commands or
retain raw `BUILD` lines after an evaluation error. The declared legacy
fallback applies only after successful evaluation of a valid target that has no
`commands` key. A `commands` value that is not a list, that is empty once `None`
entries are removed, or that holds an invalid entry is a structured-command
error, never a reason to fall back. An invalid command reports
`STARLARK_COMMAND_INVALID`; `program` must match `[A-Za-z0-9._+-]+` in full, so
a trailing or embedded newline is invalid. A target's `deps` produces no command and
installs nothing. Execution rendering follows the quoting algorithm in
`15-os-aware-build-rules.md`.

Starlark evaluation MUST NOT read undeclared host files, environment variables,
network resources, clocks, random sources, or process APIs.

An executable front door that delegates evaluation to repository packages MUST
declare its complete repository-local runtime closure through its supported
dependency or bootstrap manifest. A clean source-tree test MUST remove ambient
language search-path injection, load the evaluator without skipping, and prove
that build execution does not need network resolution.

### 7. Build-plan v1

`build-plan-v1.md` remains the interchange schema. Fixtures require:

- stable round-trip serialization;
- forward-slash relative paths;
- preservation of `affected_packages: null` versus `[]`;
- rejection and fallback for unsupported future versions;
- tolerance of unknown optional fields;
- sorted packages and edges;
- validation that every edge and affected name references a declared package;
- rejection of paths outside the repository root; and
- atomic replacement of an existing plan destination with no partial plan or
  retained writer temporary file;
- no execution of `build_commands` during plan parsing.

Only Go, Python, Ruby, and Swift currently expose an end-to-end v1 plan
consumption path. Other front doors emit divergent plans, expose library-only
readers, parse and discard the plan, or have no plan support. Those are tracked
gaps, not alternate valid formats.

The logical package set, dependency graph, and change selection are
platform-independent. A v1 plan's concrete `build_commands` are a
producer-platform recipe. Before execution, a consumer on another platform
MUST re-resolve the selected platform override or re-evaluate the canonical
Starlark BUILD with the target context. It MUST NOT execute producer commands
blindly. A future plan version should separate the portable logical plan from
platform recipes explicitly.

Cross-language compatibility is proven only when one implementation's emitted
plan is consumed by another implementation under the fixture matrix.

Fixture-only CI selection for the five checked flat
`code/specs/fixtures/build-tool-v1/cases/plan-*.json` cases MUST keep the
neutral fixture gate and schedule only direct native plan readers: Python
for `plan-replace-existing` and TypeScript for
`plan-portable-package-path`. `plan-affected-empty`, `plan-affected-null`,
and `plan-future-version` are currently neutral-only. A new valid flat plan
case MUST fail closed until its native-reader relation is classified. Raw
Git paths, including both sides of renames, MUST be matched without OS
normalization or Git quote-path decoding. The change detector MUST preserve
raw path bytes through an unambiguous delimiter, including non-ASCII names;
nested, backslash-spelled, case-varied, and backup lookalikes
do not belong to this family. Ordinary changed roots remain selected, and
explicit language filtering, missing applicable BUILD roots, and Linux,
macOS, and Windows plan/toolchain checks follow the exact-reader relation.
This scheduling contract neither changes plan semantics nor promotes a
library-only reader to a complete cross-language front door.

### 8. Sharding

Final parity requires the behavior in `build-plan-sharding.md`:

- deterministic balancing for a fixed input and shard count;
- stable zero-based shard indexes and names;
- exactly one direct assignment for every scheduled package;
- prerequisite-closed `package_names`;
- toolchains computed from each closed shard;
- no unknown packages or cross-shard artifact assumptions; and
- explicit errors for invalid shard counts or indexes.

Duplicate prerequisites across shards are permitted.

### 9. Execution

Execution fixtures are separate from pure planning fixtures and are
`trusted_execution` capability cases. They use only commands supplied by the
repository-owned corpus and run inside an isolated temporary root.

Required behavior:

- each legacy BUILD line is a separate shell invocation in package order;
- independent packages respect the job limit;
- dependent packages never start before prerequisites finish;
- first command failure stops that package;
- failed prerequisites produce `dep-skipped` dependents;
- dry-run executes no commands;
- declared shared-resource locks serialize conflicting package operations;
- cancellation, timeout, and output limits terminate the full child process
  tree; and
- platform shell selection follows the resolved Windows-executor contract.

The current Go `cmd /C` behavior and lack of process limits are known gaps, not
portable semantics.

Execution results use one closed state machine:

- `succeeded` commands have exit code `0`;
- `failed` commands have a nonzero exit code;
- `not-run` commands have a null exit code;
- `built` packages have return code `0` and every command is `succeeded`;
- `failed` packages have exactly one `failed` command, use that command's
  nonzero exit code as the package return code, have only `succeeded` commands
  before the failure, and only `not-run` commands after it;
- `dep-skipped` and `would-build` packages have a null return code and every
  command is `not-run`;
- a `failed` or `dep-skipped` prerequisite makes each direct dependent
  `dep-skipped`; conversely, every `dep-skipped` package has at least one direct
  `failed` or `dep-skipped` prerequisite;
- dry-run cases have outcome `ok` and every package is `would-build`;
- non-dry-run outcome `ok` means every package is `built`; and
- outcome `error` is non-dry-run, contains at least one `failed` package, and
  otherwise contains only `built` or `dep-skipped` packages.

The schemas enforce every local state/return-code constraint and the
input/outcome status sets. The process-free execution contract validator also
enforces command fail-stop order, failed-command/package return-code equality,
complete package classification, and dependency-graph propagation. No adapter
or execution case may enter the corpus with a contradictory record.

### 10. Validation

Perl BUILD validation MAY admit local source references declared only inside a
root `cpanfile` test block, plus their authoritative runtime prerequisites,
without promoting those test-only references into the runtime dependency
graph. This allowlist is validation-only: undeclared references and references
from any other ignored metadata block still fail closed.

For a Lua package whose canonical `BUILD` bootstraps repository-local sibling
rocks, the canonical recipe itself MUST install the complete transitive local
rock closure in dependency order before its final self-install; listing only
direct siblings is not standalone on a clean LuaRocks tree. Validation MUST
also require a `BUILD_windows` standalone recipe. That recipe MUST preserve
every canonical sibling install and the same complete closure using Windows
path and redirect syntax. If a canonical sibling install uses
`--deps-mode=none` or
`--no-manifest`, the Windows install MUST retain equivalent hardening. Once a
recipe bootstraps sibling rocks, its final self-install MUST also disable
dependency resolution. Each BUILD line is a separate shell invocation, so a
recipe MUST NOT depend on working-directory state from an earlier line.

Validation fixtures report stable diagnostic codes for:

- missing or empty BUILD files;
- missing platform coverage;
- undeclared local dependency references;
- metadata dependencies missing from standalone BUILD prerequisites;
- invalid Starlark source/dependency declarations;
- ambiguous identities or manifests;
- unsupported languages/toolchains; and
- unsafe paths or commands in plans and fixtures.

Diagnostics are sorted by `(code, path, package, detail_key)`. Human prose is
informational.

### 11. Toolchain detection

Toolchain detection operates on the scheduled package set after affected and
shard filtering. It MUST:

- use normalized implementation-language keys;
- collapse only explicitly shared toolchains, such as C#/F# to `dotnet` and
  C/C++ to `cpp`;
- include forced CI toolchains from workflow changes;
- distinguish `null` all-package selection from an empty selection; and
- return a complete, sorted boolean map for the supported registry.

OCaml enters this registry before its build-tool implementation is promoted.
Its process-free registry key and CI output are `ocaml`; its execution setup
remains owned by the separate OCAML03 workflow until the execution-coupled
substrate is reviewed.

### 12. CLI and reporting

Required stable process semantics:

| Condition | Exit code |
|---|---:|
| successful build, validation, dry-run, or plan emission | `0` |
| invalid CLI usage or unsafe/malformed input | `2` |
| package build or validation failure | `1` |
| internal adapter failure | nonzero, with no forged result |

Machine output is JSON. Human progress output may vary and is not compared by
the conformance runner.

### 13. Closed pure-domain fixture model

The process-free bootstrap closes the remaining non-execution domains with the
following v1 input and result records. All lists named below are bounded by the
fixture schema. Package names, paths, toolchain keys, diagnostic codes, and
structured command fields use the shared definitions in the corpus schema.

| Domain | `input.options` | Successful `result` |
|---|---|---|
| `cargo_manifest_snapshot` | an explicit `rust_root`, `mosaic_root`, or `crate_closure` profile and inert `manifest_utf8` text | immutable dependency records in source order, retaining alias, table role, optional target/patch source, and every modeled source field |
| `ci_gate_selection` | a validated closed registry, nullable affected-package and changed-file snapshots, and `force` | every gate sorted by id with its required verdict and deterministic `run_` output name |
| `graph` | up to 4,096 unique package names and 16,384 unique `[prerequisite, dependent]` edges | edges sorted by prerequisite then dependent and prerequisite-first deterministic levels containing every package exactly once |
| `diff_selection` | packages with repository-relative roots and an explicit `package_prefix` or `strict_globs` source mode, dependency edges, forced changed-set seeds, an `all` or `error` unknown-path policy, and an optional pinned repository source-input boundary digest | sorted `changed_packages`, dependent-closed `affected_packages`, and prerequisite-only `prerequisite_packages` |
| `source_collection` | an `extension` or `declared_sources` mode, exact extensions, special filenames, portable globs, and bounded inert file/symlink/reparse candidate records | sorted normalized included file paths with lowercase SHA-256 content digests |
| `hashing_cache` | SHA-256 mode, package, included paths, dependency digests, dependents, and a closed missing, corrupt, or typed prior-cache record | lowercase `package_digest`, `dependencies_digest`, `combined_digest`, cache status, and sorted invalidated packages |
| `starlark` | repository-contained entrypoint, v1 `_ctx`, and declared legacy fallback policy | sorted targets containing rule metadata, structured commands, deterministic display rendering, and the per-target command source |
| `sharding` | package languages and build-command counts, dependency edges, scheduled packages, shard count, and optional shard index | stable prerequisite-closed shard records with assignments, package closure, toolchains, and estimated cost |
| `validation` | platform, selected checks, normalized package declarations, dependency edges, and optional orphan-crate/ledger snapshots | `valid` plus sorted stable diagnostic codes |
| `toolchain_detection` | target platform, package-language records with closed inline BUILD-front snapshots, `null`/empty/explicit package selection, explicit forced-full mode, and forced toolchains | the complete canonical toolchain registry as a sorted boolean map |
| `cli` | a portable action, decision condition, and whether the action would require later execution | exit code only |

The Cargo test-trigger variant also uses `diff_selection`, but its closed
`options` record is `packages`, ordinary `edges`, `trigger_relations`, and
`changed_packages`; its result has the same three sorted selection lists. Its
fixtures use the distinct `test-trigger-selection-*.json` filename prefix so
the existing package-root `diff-selection-*.json` roster remains unchanged.
The package-local metadata variant also uses `diff_selection`; its closed
`options` record is the path-selection record plus the required constant
`metadata_policy: "package_local"`, its result has the same three sorted
lists, and its fixtures use the `package-metadata-selection-*.json` prefix for
the same reason.

`cargo_manifest_snapshot` is the authority-free boundary before Cargo path
resolution. It MUST NOT read files, resolve paths or symlinks, inspect Cargo
configuration, traverse crate closure, consult environment variables, run a
process, or use the network. The `rust_root` profile emits development,
target-development, and root patch triggers while strictly screening normal and
build link tables without emitting them; `mosaic_root` emits all of those roles
because its smoke crate's Cargo tables are test inputs; and
`crate_closure` snapshots only normal, build, and target forms. Legacy
underscore spellings normalize to their hyphenated table role. Output remains
in manifest source order and retains local paths, package renames, options, and
features. Registry/version/reference presence and the Git scheme are retained
without copying raw registry names, versions, refs, or URLs into results.
Workspace inheritance and deprecated replacement are refused because their
sources are outside this snapshot. This tranche deliberately does not decide
whether a retained path resolves to a repository package.

The strict reader accepts at most 1 MiB of UTF-8 manifest bytes, strips exactly
one leading BOM, accepts LF or CRLF but no bare CR or NUL, and rejects multiline
strings. TOML array/inline-table structural nesting is capped at 128 levels.
Headers are exact plain or unescaped quoted TOML segments. Dependency
aliases are bare keys; values are a version string or an inline table whose
lowercase fields contain only strings, booleans, or a string array. Only that
array may continue. A continued entry is limited to 256 normalized
nonblank/comment-stripped logical lines and 64 KiB for the complete normalized
`alias = value`, inclusive; single-line entries instead remain bounded by the
manifest and closed result-field ceilings. Rust screen-only link tables also
accept the established one-level dependency subtable with one-line plain or
quoted fields, but never emit it. Duplicate modeled tables or aliases, deeper
relevant subtables or array tables, dotted/root-inline writes, nested inline
tables, malformed keys, empty or portable-absolute/backslash paths,
workspace/replace redirection, and non-HTTPS/non-SSH Git sources fail atomically
with an empty result and one stable bounded error. Diagnostics and successful
results MUST NOT echo raw Git URLs, registry names, versions, or refs.

#### Full-resolver admission and per-call Cargo snapshots

The authority-free `cargo_manifest_snapshot` operation above remains a pure
transformation of supplied bytes. The full resolver has a separate host
boundary: after its existing `checkMosaicNameCollisions(packages)` guard, and
before normal graph expansion, language package-name lookup, or traversal of
unrelated test-trigger paths, it MUST admit each selected Rust/WASM manifest
that supplies test-trigger data. The Mosaic-name collision guard retains its
current precedence over Cargo errors. Admission uses the existing bounded file
reader: reject non-regular files, open and verify that the opened object is the
same file checked by the metadata guard, and read at most the 1 MiB limit plus
one detection byte. A symlink or a file that grows past the cap is refused
before its content is used for identity or dependency discovery.

One resolver invocation reads each admitted Cargo path at most once. It
derives the package-name identity, normal/build link projection, and strict
test-trigger projection from the same captured bytes; parsers for different
roles apply their existing role-specific rules to that immutable snapshot.
If multiple selected package records refer to the same Cargo file under
different language roles, the resolver MUST derive each demanded role from
the same snapshot without collapsing their role-specific trigger results or
refusals. It MUST preserve caller-order refusal attribution across those
records. Resolve a package directory's physical identity before capturing its
manifest and associate the snapshot only with that resolved directory; read
the manifest through that physical path so a later alias retarget cannot bind
one directory's bytes to another directory's closure. Report errors against
the logical manifest path of the selected record whose role refused. This
identity binding is local to one resolver call and does not claim race-free
protection from concurrent filesystem mutation.
Before later using a selected manifest's captured role facts, the resolver
MUST verify that the selected logical package path still resolves to the
captured physical directory. A changed identity is an observed directory-drift
refusal attributed to that logical manifest; captured facts MUST NOT be used
to derive graph edges or trigger results under the new directory. Apply the
same rule before walking closure facts: if the logical closure target no
longer resolves to the physical directory whose manifest was captured, refuse
that edge before using its entries. This is a bounded observed-change check,
not a claim that concurrent filesystem mutation is race-free. Static aliases
whose identity remains stable during the resolver call keep their existing
behavior.
The resolver may retain compact parsed facts for the duration of the call, but
MUST NOT retain a full large manifest for every package when only leaf values
are needed, key reusable facts by package name alone, or reuse them across
top-level resolver calls. A later call observes the current file contents.
The selected roots are processed in caller order, so the first selected-root
refusal is deterministic and does not depend on Go map iteration. Known-only
dependencies remain distinct from selected roots: invalid development or
patch trigger data on a known-only package MUST NOT veto a filtered run that
does not select that package. A selected Mosaic package uses its existing
Mosaic trigger-table roles, not the Rust/WASM role. Following a closure-only
crate never causes its development dependencies to become graph edges or
causes its own test triggers to be followed.

The root-screening and closure readers intentionally have different accepted
shapes. For example, the `rust_root` screen accepts an established one-level
`[dependencies.<name>]` link sub-table that the `crate_closure` profile
refuses. Sharing one captured byte snapshot MUST preserve that distinction:
the root's screen/link facts can be accepted while a closure-specific error is
retained for later. Such an error is raised only if traversal actually reaches
the crate whose closure projection is invalid. Closure facts may be parsed
lazily when traversal needs them, or represented by a compact projection or
deferred error derived earlier from the snapshot. The resolver MUST NOT
eagerly apply closure-mode refusal to every selected root or reopen the
manifest when a closure reaches it. Likewise, a missing selected-root
manifest keeps the existing `found=false` result, while a missing manifest
reached as a required linked crate remains an error.

If strict admission refuses a selected manifest, the resolver returns the
existing stable, bounded, source-attributed refusal for that manifest without
partially publishing graph or trigger relations. This refusal may precede
work on unrelated packages; it MUST NOT be hidden by an earlier unbounded name
probe or a lenient whole-file parse. For accepted manifests, edge order,
package-name precedence, path validation, cycle and configuration refusals,
known-only filtering, and the one-hop trigger rule remain unchanged. The
snapshot is local to one resolution; it is not a cross-run cache or an
execution attestation.

The strict trigger parser MUST count its existing byte and logical-line
ceilings while iterating lines lazily. It MUST NOT allocate a vector containing
every line of a bounded manifest merely to stop after the 256-line refusal.
The lenient link parser SHOULD likewise avoid materializing all lines where
its continuation and header semantics permit. These changes preserve the
current LF/CRLF, blank/comment line, final unterminated line, continuation,
and exact 1 MiB, 256-line, and 64 KiB boundary behavior; they do not broaden
the admitted TOML dialect or restore repeated string concatenation.

The resolver regression MUST exercise the reported full entry point, not only
the strict reader in isolation. It verifies that the long-continuation input
is refused with the existing line/byte-cap reason before the lenient parser or
package-name probe consumes it, and that the same captured bytes supply all
accepted projections. It also keeps the existing one-second test limit and
setup exclusion, covers the exact accepted boundaries and their first
refusals, valid link-only and trigger-only dependencies, Mosaic and known-only
selection, the accepted-root/refused-reached-closure shape above, ignored
invalid trigger data on a filtered known-only package, Mosaic-collision before
bad-Cargo precedence, and missing-selected (`found=false`) versus
missing-linked refusal. It also covers file/path guards, cycle/configuration
refusals, and observes a fresh read on a later call. A bounded injected reader
or equivalent structural
test may establish read count and ordering; a timing-only substitute is not
sufficient. Linux allocation profiles are diagnostic comparisons under the
same source, input, and toolchain, not replacements for the unchanged native
Windows gate. No Windows failure phase is inferred from Linux timings.

The native snapshot tests use a bounded injected reader to observe the exact
Cargo paths the resolver opens. Their ordinary fixture packages and expected
read keys MUST be rooted beneath the canonical physical spelling of one trusted
top-level test temporary directory. On Windows, a temporary directory can be
returned through a short-name alias such as `RUNNER~1` while the production
reader opens its `EvalSymlinks` spelling; a callback keyed by the uncanonical
fixture path can then miss every intended mutation or retarget without the test
noticing. Resolve the trusted test root once before constructing packages and
reader expectations, and make every injected mutation/retarget assert that its
callback fired exactly once before checking the resolver result. Keep deliberate
package aliases, retargeted directory aliases, missing roots, and logical
diagnostic paths explicit in their tests: do not canonicalize the attack path
or add path normalization to the production reader to make the fixture pass.
Retain a positive selected-manifest control that proves its guarded read occurs
exactly once. This fixture setup rule does not change the resolver's identity,
no-follow, caller-order, error-attribution, or timing contract.
The Go resolver's continued-entry refusal regression runs the complete
`ResolveWithTestTriggers` path and checks the exact subject manifest and stable
cap diagnostic for both the byte ceiling and the logical-line ceiling. Its
one-second hang guard measures resolution only; fixture construction is timed
and reported separately. This remains a strict test limit, not a performance
benchmark or a timeout waiver.

The Rust Cargo-trigger crate-closure adopter is a second authority-free step
over already captured snapshots. Its input contains at most 4,096 packages,
16,384 crate records, 16,384 total trigger/link path references, and 4,096
exact orphan exemptions. A package record carries its canonical
repository-relative root plus the development/root-patch paths emitted by the
manifest snapshot. A crate record carries its canonical repository-relative
directory plus normal/build paths emitted by the `crate_closure` profile. A
closed Cargo-configuration snapshot separately states whether any captured
ancestor redirects `paths`, `patch`, or `source`; any redirect fails the whole
operation before resolution.

Canonical package roots, crate directories, and exemption identities contain
only nonempty forward-slash-separated segments and no `.`, `..`, backslash,
leading slash, drive prefix, NUL, or empty segment. Dependency paths are
lexically joined to the referring crate directory, may use `.` and `..`, and
must remain inside the repository. Identity remains byte-exact after that
lexical reduction: the pure resolver performs no case folding, Unicode
normalization, filesystem lookup, or symlink resolution.

Every trigger target must name a captured crate. An exact package root selects
that package; a nested crate selects the deepest containing package; and an
otherwise unowned crate is permitted only when its exact canonical identity is
present in the immutable exemption snapshot. Normal/build links are followed
transitively through every target crate. Closure expansion is memoized per
crate, rejects a normal/build cycle atomically, and allows at most 16 crate
records on one root-to-leaf expansion path. Shared diamonds reuse the same
complete memoized closure. The output is the sorted unique
`[trigger_package, dependent_package]` relation, with self-relations removed
and an inclusive 16,384-relation ceiling. The implementation must intern
package identities in closure state and bound retained membership independently
of package-name length; a path-by-package ownership cross product is forbidden.

Duplicate package names, package roots, crate directories, or exemptions;
missing or unowned crates; unsafe identities; input or relation ceiling excess;
redirects;
cycles; and excessive depth each return one stable error code and no partial
relation. This pure step MUST NOT read a manifest, Cargo configuration, or
exemption ledger; resolve a host path, symlink, junction, or reparse point;
inspect the environment; run a process; access the network; execute a package;
or integrate the build-tool CLI. Exact native capture and final CLI selection
remain separate adapters.

`ci_gate_selection` applies one fixed operation-wide ceiling of 50,000,000
path-selection work units whenever `force` is false, both snapshots are
non-null, and no changed path is a fixed gating-machinery sentinel. After
structural registry and glob validation, but before package intersection or any
matcher call, the implementation MUST deduplicate identical globs and charge a
literal-segment filter for every distinct pattern/file pair. The filter compares
the literal leading and trailing path segments outside the first-to-last
wildcard segment and costs each literal segment's Unicode-scalar count plus one.
Only a pair whose bounds can match additionally costs
`(pattern Unicode-scalar count + 1) * (changed-file Unicode-scalar count + 1)`.
Exactly 50,000,000 units proceeds; checked-arithmetic overflow or a larger total
returns an empty result and exactly one `CI_GATE_MATCH_LIMIT_EXCEEDED` error
diagnostic without calling the matcher. Preflight includes candidate work hidden
by package intersection and early matches. Force, either null snapshot, and
fixed machinery sentinels return all gates as true without enforcing the
ceiling. Successful expectations MUST reject arbitrary adapter errors.

These records intentionally model decisions, not host operations:

- CI gate selection receives a validated registry and inert change snapshots;
  it never reads the registry, invokes Git, constructs the graph, writes
  `$GITHUB_OUTPUT`, or schedules a workflow;
- diff selection receives `changed_paths` and, when boundary selection is
  requested, the already validated repository source-input boundary; it never
  invokes Git or reads the checkout;
- source collection receives inert candidate records; it never enumerates or
  opens a checkout and never follows a linked component;
- hashing receives inline bytes; it never reads host metadata;
- Starlark receives inline source and context; it never executes a command;
- validation inspects inline repository data only;
- toolchain detection never probes installed programs or reads a checkout; and
- CLI fixtures parse a bounded, language-neutral `argv` grammar into a closed
  typed record and then classify an explicitly supplied post-parse outcome.
  They never invoke a front door or launch a build.

The process-free graph oracle independently derives levels from the input edge
set and declared packages. It rejects an edge whose endpoint is undeclared,
requires the expected successful result to contain exactly the declared
package set, sorts the canonical edge list first by prerequisite and then by
dependent, and derives cycle failure from the absence of any ready package
before all packages are emitted. Checked-in output is evidence, not the oracle.

When `diff_selection.options.boundary_sha256` is present, it MUST equal the
digest of the validated repository source-input boundary before any package is
selected. Each changed path is matched exactly against that boundary's input
paths. An exact match selects every declared package whose `rel_path` is in the
input's applicability projection before dependent and prerequisite closure.
There is no case folding, prefix, ancestor, basename, glob, or near-path match.
A boundary path with no applicable declared consumer remains unknown and follows
`unknown_path_policy`. The boundary object is inert validated input; this pure
operation does not inspect Git modes, object ids, stages, links, or host files.
The complete match-work preflight described by section 4 runs only after that
optional boundary and digest have validated and before package-local matching
or unknown-path policy. Python `len`-style Unicode scalar accounting is the
fixture oracle; UTF-16 code-unit counts are not conforming.

Hashing v1 uses SHA-256 over an unambiguous byte stream. The caller supplies the
deduplicated union of package-local and applicable repository-boundary paths in
`include_paths`; the oracle sorts that union by raw UTF-8 bytes of each
normalized forward-slash path, independent of input-array order. For each file,
append the unsigned
64-bit big-endian path-byte length, UTF-8 path bytes, unsigned 64-bit
big-endian content length, and exact content bytes. Dependency digests are
sorted by package name and encoded the same way, using the package name as the
first byte string and the 32 decoded digest bytes as the second. The package
stream and dependency stream are hashed separately; `combined_digest` is
SHA-256 over the 32 package-digest bytes followed by the 32 dependency-digest
bytes. An empty stream therefore has the standard SHA-256 empty digest.
Prior cache records are data, not nested executable or parser input:
`missing` and `corrupt` carry no payload; `record` carries exactly a combined
digest and `success` or `failed` status. A matching successful record is a
`hit` with no invalidations. Missing, failed, or stale records are a `miss`;
corrupt records are `recovered`. Every non-hit invalidates the package and its
declared dependent closure.

The neutral `hashing_cache` corpus MUST include a paired dependency-only
change with the same package-local file bytes and `include_paths` in both
snapshots. Each snapshot supplies at least two distinct dependency package
identities in deliberately reverse lexical input order; the oracle sorts by
package name before length-framing the decoded 32-byte digests. The first
snapshot has a matching successful prior combined digest and is a hit. The
second changes only one dependency digest, retains the first snapshot's prior
combined digest, and is a miss that invalidates the package and every declared
dependent. A separate case with identical current package and dependency
bytes but a matching `failed` prior record is also a miss. These are pure
fixture records, not evidence of native cache persistence or filesystem
authority.

The shared-input multi-consumer digest fixture MUST pair two exact Swift
consumers of `code/packages/rust/Cargo.toml` with before/after snapshots of
that one registered input. For each consumer, process-free repository-boundary
`source_collection` MUST select the same exact path and produce the SHA-256 of
the corresponding bytes; it MUST exclude unregistered same-shaped candidates.
Separate `hashing_cache` cases MUST hash the package-local input together with
that shared path. Between snapshots, each consumer's local input and dependency
digest remain unchanged, while its `package_digest` and `combined_digest`
change. The two consumers MUST be asserted independently; diff selection of
both consumers alone is not digest evidence. These cases add no Git,
filesystem, process, credential, or execution authority.

The Lua build-tool dependency-hashing adoption is a process-free child of its
existing package-source digest. It MUST expose separate dependency and combined
digests and a pure `hashing_cache` operation over caller-supplied file bytes,
dependency records, dependent identities, and a prior-cache record. It MUST
consume all eleven checked `hashing-cache-*` cases through those production
functions, including reverse-ordered two-dependency framing, the paired
dependency-only invalidation, failed-record miss, and shared-input consumers.
The prior record remains inert data; this child does not read a cache file,
activate CLI hashing, or claim native snapshot authority.

Fixture-only CI selection is a separate obligation from hashing behavior. A
changed flat `code/specs/fixtures/build-tool-v1/cases/hashing-cache-*.json`
path MUST schedule every existing native build-tool test front that directly
reads that exact case, as well as the neutral fixture gate. The selector MUST
not infer that all readers consume all cases: C#, F#, and Lua read all eleven;
Python reads `missing`, `hit`, and `corrupt`; Go, Perl, Ruby, and Swift read
`missing`; TypeScript reads `corrupt`. Other case/front pairs MUST not be
selected by this fixture rule. A new flat hashing-cache case without an
explicitly classified native reader relation MUST fail before producing a
partial build plan. Nested paths, backslash spellings, case variants, and
non-JSON lookalikes are not the checked flat family. Language filtering and
platform planning MUST preserve this exact relation; a missing applicable
native BUILD root is an error, not an omission. This scheduling evidence does
not imply each front asserts the complete neutral cache-decision oracle: some
native tests intentionally exercise only digest slices.

Validation fixture-only CI selection has the same closed-world requirement.
For each changed flat `code/specs/fixtures/build-tool-v1/cases/validation-*.json`
case, the plan MUST include the neutral fixture gate and exactly its direct
native validator readers before ordinary affected/prerequisite closure. The
orphan-crate and tracked-artifact cases have non-Go validator readers; the
orphan-package-root and Lua Windows sibling cases have Go readers. The other
checked validation cases are neutral-only. New valid flat cases MUST fail
closed until their reader relation is classified. Raw Git paths, including
both sides of renames, MUST be used without path normalization: nested,
backslash-spelled, case-varied, and backup lookalikes do not match. Explicit
language filters, Linux/macOS/Windows plans, existing changed package roots,
and missing applicable BUILD roots follow the same exact-reader rules as the
hashing-cache selector. Selecting a validator test front is scheduling
evidence, not a claim that the front executes every neutral oracle.

Toolchain detection v1 treats extra-CI declarations as inert BUILD metadata.
Each package supplies a required generic `BUILD` string plus optional
`BUILD_windows`, `BUILD_mac`, `BUILD_linux`, and `BUILD_mac_and_linux` strings.
The target platform selects exactly one front: the platform-specific string,
then `BUILD_mac_and_linux` for Darwin or Linux, then generic `BUILD`. No
declaration in an unselected front has any effect. Each string is at most
65,536 UTF-8 bytes and 4,096 logical lines; all BUILD strings in one input are
at most 1 MiB. Exceeding a ceiling makes the case invalid before an adapter can
run.

Split BUILD content on LF bytes. For each LF-terminated logical line, remove
the immediately preceding CR byte if and only if that CR and LF form the line
terminator. A CR anywhere else is content: in particular, a final lone CR and
a CR followed only by trailing ASCII spaces or tabs are never whitespace.
After that line-ending step, remove only leading and trailing ASCII space and
tab. A declaration line has the exact form
`# needs-toolchain: NAME`. At least one ASCII space or tab separates the colon
from `NAME`; `NAME` must be one lowercase key in the canonical toolchain
registry, and nothing except trailing ASCII space or tab may follow it. Empty,
unknown, wrong-case, fused, suffixed, and otherwise malformed lookalikes are
inert comments. Valid declarations are retained in first-occurrence file order
and stably deduplicated.

Only explicitly scheduled packages contribute their inferred language and
selected-front declarations. An empty selection contributes neither; `null`
selects every supplied package. Forced toolchains union into either result.
When `force_full` is true, `scheduled_packages` must be `null` and every
canonical toolchain is enabled, matching a CI full-rebuild decision without
parsing host state. Unsupported selected package languages and unsupported
forced-toolchain values remain the stable `TOOLCHAIN_UNSUPPORTED` error;
unknown declaration values are ignored. Every successful result contains all
canonical keys, including false values, in deterministic key order.

Sharding v1 normalizes package languages to the canonical toolchain registry
before computing cost. Each package costs `1 + build_command_count` plus the
following toolchain weight:

| Toolchain | Weight |
|---|---:|
| `rust` | 6 |
| `dotnet`, `haskell`, `swift`, `typescript` | 4 |
| `java`, `kotlin` | 3 |
| `elixir`, `python`, `ruby` | 2 |
| every other registered toolchain | 0 |

Scheduled roots sort by descending package cost and then qualified package
name. Each root is assigned to the shard with the lowest current direct-root
cost, breaking ties by lowest shard index. A positive shard count larger than
the number of scheduled roots is clamped to that number. An empty selection
produces one stable empty shard. Zero or negative counts are
`SHARD_COUNT_INVALID`; an index outside the produced shard range is
`SHARD_INDEX_INVALID`. `package_names` is the transitive prerequisite closure
of each shard's direct assignments, and `estimated_cost` is the sum of every
closed package's cost. Every declared edge endpoint and scheduled name MUST
reference a declared package.

The Go build tool also implements an opt-in sharding v2 (`-shard-weights`,
closure-aware assignment on measured durations; see `build-plan-sharding.md`).
It is outside these fixtures: without the flag every port, Go included, must
produce exactly the v1 result above.

Starlark v1 injects `repo_root` into `_ctx` from the runner-owned workspace; it
is never accepted from fixture input. Repository `load()` labels are resolved
only against the immutable inline file table and cannot escape the root.
`//` labels and normalized labels without a `./` or `../` prefix are
repository-root-relative; explicit dot-prefixed labels are relative to the
loading module. Missing inline modules never fall back to the host filesystem.
Each fixture declares bounded step, recursion, load-depth, module-count,
aggregate-value, and diagnostic-output requests, all capped by stricter
runner policy. A target with structured commands reports
`command_source: "structured"`; a target that uses the declared generator
reports `"legacy_fallback"`. For process-free comparison,
`rendered_commands` is a deterministic display form, not executable authority:
tokens containing only ASCII letters, digits, `_`, `@`, `%`, `+`, `=`, `:`,
`,`, `.`, `/`, and `-` are emitted unchanged; every other token is emitted as a
JSON string; tokens are joined by one ASCII space. Trusted execution MUST use
the structured `program` and `args` through the platform executor rather than
executing this display string.

Starlark metering is deterministic behavior, not an implementation-specific
timeout. The `evaluation_limits` record has these meanings:

- `step_count` is a shared fuel budget. Entering a statement, evaluating an
  expression, attempting a function or built-in call, and producing one loop
  or comprehension iteration each consumes one step. Load evaluation consumes
  from the same budget. Exhaustion reports `STARLARK_STEP_LIMIT` before the
  next event and produces no target result.
- `recursion_depth` counts active user-function calls, including the first
  call. Crossing the limit reports `STARLARK_RECURSION_LIMIT`. Implementations
  that reject every recursive cycle earlier may report the same code; they
  MUST NOT overflow a native stack first.
- `load_depth` counts load edges from the entrypoint, whose depth is zero.
  Crossing it reports `STARLARK_LOAD_DEPTH_LIMIT`. `module_count` counts unique
  modules including the entrypoint and reports `STARLARK_MODULE_LIMIT` before
  evaluating the first module beyond the limit. A cycle in the active load
  chain reports `STARLARK_LOAD_CYCLE`, even when every member was already
  observed; completed-module caching is not permission to hide a cycle.
- `value_items` is a cumulative allocation budget. Each item materialized into
  a list, tuple, or dictionary consumes one unit; replacing a dictionary value
  does not refund or duplicate the key unit. Exhaustion reports
  `STARLARK_AGGREGATE_LIMIT` before the item becomes visible.
- optional `range_items` bounds the logical cardinality of any one `range`
  before iteration or allocation and reports `STARLARK_RANGE_LIMIT`. Optional
  `value_bytes` bounds the UTF-8 byte length of one string or the exact length
  of one bytes value and reports `STARLARK_VALUE_LIMIT`. For backward-compatible
  v1 inputs that omit either field, `value_items` supplies that ceiling.
- `output_bytes` bounds the combined UTF-8 bytes of `print` and evaluator trace
  events, including one line-feed byte per event. The implementation measures
  the complete event before emission; an event that would cross the ceiling is
  not partially emitted and reports `STARLARK_OUTPUT_LIMIT`.

All limit failures use `outcome: "error"`, an empty result, severity `error`,
and the repository-relative module path at which the next charged event was
rejected. No limit failure may fall back to legacy shell interpretation. Fuel,
allocation, and diagnostic budgets are independent: exhausting one cannot be
masked by unused capacity in another. The adversarial corpus includes one
positive case that reaches, but does not cross, every requested ceiling plus
negative cases for steps, recursion, aggregate allocation, range size, scalar
value size, load depth, module count, load cycles, and combined print/trace
output.

Validation v1 uses the stable diagnostic registry
`BUILD_FILE_MISSING`, `BUILD_FILE_EMPTY`, `LOCAL_DEPENDENCY_UNDECLARED`,
`STANDALONE_PREREQUISITE_MISSING`, `STARLARK_SOURCE_INVALID`,
`STARLARK_DEPENDENCY_INVALID`, `IDENTITY_AMBIGUOUS`, `MANIFEST_AMBIGUOUS`,
`TOOLCHAIN_UNSUPPORTED`, `PATH_UNSAFE`, `ORPHAN_CRATE_UNLISTED`,
`ORPHAN_CRATE_EMPTY_BUILD`, `ORPHAN_PACKAGE_ROOT_UNLISTED`,
`ORPHAN_PACKAGE_ROOT_EMPTY_BUILD`, `ORPHAN_EXEMPTION_INVALID`,
`ORPHAN_EXEMPTION_STALE`, `TRACKED_ARTIFACT_FORBIDDEN`, and
`TRACKED_ARTIFACT_PATH_INVALID`. The closed check registry is
`build_file_presence`, `local_dependency_declarations`,
`standalone_prerequisites`, `starlark_declarations`, `identity_uniqueness`,
`manifest_uniqueness`, `toolchain_support`, `path_safety`, and
`lua_windows_sibling_parity`, plus `orphan_crate_coverage` and
`orphan_package_root_coverage`, plus `tracked_artifact_absence`.

Every validation package carries one normalized snapshot: canonical package
identity and root, implementation language, selected BUILD state and local
references, Starlark source/dependency declarations, canonical identity-root
candidates, manifest candidates, and raw path candidates. Dependency edges are
ordered `[prerequisite, dependent]`; both endpoints MUST be declared, duplicate
edges are rejected by the closed schema, and cycles are invalid case input.
These records are data, never instructions:

- `local_dependency_declarations` reports every BUILD reference other than the
  package itself that is not in the package's transitive prerequisite closure;
- `standalone_prerequisites` applies to the fixed isolated-environment registry
  `python`, `typescript`, and `perl`, and reports transitive prerequisites that
  the selected BUILD does not reference;
- `starlark_declarations` reports source patterns that fail the portable-glob
  grammar and declared dependency names that are unknown or outside the
  package's transitive prerequisite closure;
- `identity_uniqueness` requires exactly one candidate root equal to the
  package's normalized root, while `manifest_uniqueness` permits at most one
  canonical manifest candidate;
- `toolchain_support` derives support only from the canonical v1 toolchain
  registry below; fixtures cannot assert support with a boolean; and
- `path_safety` applies the shared atomic repository-relative path validator to
  each raw candidate and reports unsafe strings in diagnostic details while
  retaining the package's safe normalized root as the diagnostic path.

Every produced diagnostic includes a stable code and severity plus the safe
package root or selected BUILD path. Package-scoped diagnostics include the
qualified package name and sorted machine-readable detail lists. The complete
diagnostic array is sorted by `(code, path, package, canonical details)`.
`outcome: "ok"` requires `valid: true` with no diagnostic codes. `outcome:
"error"` requires `valid: false`, one or more codes, and matching
diagnostic-envelope codes. A fixture's expected result is never evidence for a
check: the runner independently derives the diagnostic array from the input
snapshot and rejects a self-consistent but dishonest result.

Platform BUILD precedence is a discovery decision; validation does not invent
a missing-platform error when canonical `BUILD` fallback is available.
Validation input is the sole normalized repository-data snapshot for this
domain. It does not carry a second inline BUILD-file source of truth, and the
adapter MUST NOT consult the workspace or host checkout, Git, a process API, or
the network.

The Lua sibling-parity check additionally consumes
`canonical_lua_sibling_installs`, `windows_build_file_state`, and
`windows_lua_sibling_installs`. Every referenced sibling is a declared package
identity. A canonical sibling missing from the Windows set produces
`STANDALONE_PREREQUISITE_MISSING` at the package's `BUILD_windows` path,
including when `windows_build_file_state` is `missing`; Windows may contain
additional transitive siblings.

The process-free `orphan_crate_coverage` check consumes one closed
`orphan_snapshot`. Its sorted `directories` set is the bounded union of every
supplied Cargo-manifest directory and every existing exemption-target
directory; it is not an inventory of the full tree. Sorted `manifests` records
carry a normalized directory path and `package` or `virtual_workspace` kind.
Sorted `build_files` records carry the path and independently normalized
`runnable` or `empty` state of every relevant recognized BUILD. A BUILD path
must name one of `BUILD`, `BUILD_windows`, `BUILD_mac`, `BUILD_linux`, or
`BUILD_mac_and_linux`, and its directory must be beneath `code/`. Sorted
`exemptions` retain the bounded raw kind, path, and reason plus a unique,
strictly increasing source line so invalid policy data remains testable.

Every established front door that shares an engine MUST still expose a
language-native orphan-snapshot adapter and independently consume every
registered `orphan_crate_coverage` fixture through that adapter. Exercising the
shared engine only through a sibling language's test target is not front-door
coverage. The native adapter remains an inert type-and-result boundary: it MUST
NOT enumerate a checkout, inspect the filesystem, consult Git, launch a
process, read the environment, or access the network.

A package or virtual-workspace manifest is covered only by a runnable BUILD in
its own directory or a component-wise ancestor through `code/`. The closest
runnable ancestor wins using the fixed filename order above; a nearer empty
BUILD does not mask a runnable ancestor. When no runnable ancestor exists, the
closest empty BUILD identifies the empty-build diagnostic. Empty, blank, and
comment-only BUILD files are `empty`, never coverage. Manifest records below `.git`, `target`,
`node_modules`, `vendor`, `.venv`, `_build`, `deps`, `.build`,
`dist-newstyle`, or `.cargo` are build artifacts and are ignored. This skip
registry is exact, case-sensitive path-component matching; a similarly named
source directory is not ignored.

Each exemption is bounded data with a source line, raw kind, raw path, and
reason. `EXCLUDED` and `PENDING` are the only valid kinds and both suppress an
otherwise uncovered manifest. The reason must be non-empty. The path must be a
portable NFC repository-relative directory beneath `code/`, outside the
artifact skip registry, and occur at most once. Absolute, drive, UNC,
backslash, traversal, non-NFC, outside-scan, artifact, missing-reason,
unknown-kind, and normalized duplicate aliases produce
`ORPHAN_EXEMPTION_INVALID` at the fixed redacted ledger path
`code/BUILD-EXEMPTIONS`. Its details contain the source line and stable problem
only; a raw invalid path is never emitted. Invalid entries never suppress an
orphan.

A valid exemption is stale when its directory is absent from `directories`,
the directory no longer contains a supplied Cargo manifest, or the manifest is
now covered by a runnable BUILD. These
states produce `ORPHAN_EXEMPTION_STALE` and force ledger cleanup. An uncovered
manifest without a valid exemption produces `ORPHAN_CRATE_UNLISTED`; an empty
BUILD produces `ORPHAN_CRATE_EMPTY_BUILD`, including when the file contains
only blanks or comments. The result's required `pending_exemption_count` is the
number of structurally valid, non-stale `PENDING` entries and remains visible
even when there are no diagnostics. Diagnostics are independently derived,
retain only safe paths, and sort by the normal validation ordering. The snapshot and
expected result provide no filesystem, Git, process, environment, or network
authority.

The separate process-free `orphan_package_root_coverage` check consumes one
closed `orphan_package_root_snapshot`; it does not enlarge or reinterpret the
Cargo-specific snapshot above. `roots` contains at most 8,192 direct children
of `code/packages/<language>/` where `<language>` is one of the fifteen
established implementation lanes. Each record carries the root, its exact
lane, `package` or `virtual` kind, and one compact governed source witness.
The witness must be a descendant matched by the pinned
`language-source-input-registry.json`; a BUILD filename is never sufficient
evidence. Exact generated-directory components from that registry and all
`virtual` roots are retained as auditable data but excluded from enforcement.
OCaml remains emerging and is not inferred into this denominator.

The snapshot pins the validated source-input-registry digest, contains at most
16,384 recognized BUILD-front records and 8,192 ledger records, and its
canonical compact sorted-key JSON encoding is at most 2,000,000 UTF-8 bytes.
Roots and BUILD paths are bytewise sorted. Root, BUILD, and exemption
identities use NFC plus full default case folding for collision rejection;
raw unsafe values remain redacted. The exact five BUILD names, component-wise
ancestor coverage, runnable-versus-empty precedence, exemption grammar, stale
entry behavior, diagnostic ordering, and fixed redacted ledger path are the
same as the Cargo check. An uncovered root reports
`ORPHAN_PACKAGE_ROOT_UNLISTED`; when only an empty front covers it, the result
is `ORPHAN_PACKAGE_ROOT_EMPTY_BUILD`. Exemption diagnostics remain shared.

When both orphan checks run, `pending_exemption_count` is the path-deduplicated
union of their active PENDING entries and is bounded by 12,288. Native
discovery must stream the direct established-lane
roots and enforce all count and byte ceilings before retaining unbounded input.
It may inspect only the caller-selected repository tree under the build
tool's existing filesystem authority; it must not invoke Git or another
process, consult the environment or network, follow generated trees, or treat
the expected result as evidence. Every engine/front-door adoption consumes the
neutral snapshot through a language-native inert adapter before claiming this
check.

The process-free `tracked_artifact_absence` check consumes one closed
`tracked_artifact_snapshot`. Its required `unicode_version` is exactly
`17.0.0`. NFC, NFKC, full default case folding, and locale-independent full
uppercase must all use that one reviewed Unicode data snapshot; adapters must
not inherit normalization or casing tables from the host runtime. Its `entries`
are bounded inert records with a
strictly increasing positive `ordinal`, a raw `path` of zero through 513
Unicode scalar values, and an
`entry_kind` of `regular`, `symlink`, or `reparse`. Entry kind is metadata, not
authority: every kind follows the same policy, and no path is opened or
followed. Native adapters may populate this snapshot from a retained Git index
or another reviewed source, but Git discovery, repository-root selection,
filesystem inspection, symlink resolution, and reparse-point inspection all
remain outside this oracle.

For each entry, the validator first replaces backslash separators with `/`.
The resulting path must be NFC, repository-relative, at most 512 Unicode
scalar values,
and satisfy the shared portable-path rules: no absolute, drive-qualified, UNC,
empty, dot, traversal, trailing-dot/space, control, reserved-character, or
Windows-reserved segments. Every empty component is invalid, including one
created by a trailing slash or backslash after separator normalization. Invalid
records produce
`TRACKED_ARTIFACT_PATH_INVALID` at the fixed redacted path `repository`; details
contain only `ordinal`, `entry_kind`, and one stable problem from `EMPTY`,
`TOO_LONG`, `NON_NFC`, `ABSOLUTE`, `DRIVE_QUALIFIED`, `EMPTY_SEGMENT`,
`DOT_SEGMENT`, `TRAILING_DOT_OR_SPACE`, `UNSAFE_CHARACTER`, or
`RESERVED_BASENAME`. Windows-reserved basenames are compared with the closed
ASCII reserved-name set after full Unicode uppercase mapping; this includes
the U+0131 DOTLESS I mapping needed to recognize `CONIN$`. The raw invalid path
is never emitted.

A valid normalized path is forbidden when any component has NFKC-casefolded
identity `node_modules`. This rejects the exact component, nested components,
case aliases, and Unicode compatibility aliases while allowing similarly
named components such as `node_modules-cache`. The diagnostic is
`TRACKED_ARTIFACT_FORBIDDEN` at the safe slash-normalized path with only the
entry ordinal and kind in details. Multiple diagnostics use the normal
`(code, path, package, canonical details)` ordering, where path comparison is
lexicographic by Unicode scalar value rather than UTF-8, UTF-16, or locale
order, so snapshot enumeration and runtime string representation cannot change
the result. Expected results are not evidence for either
classification, and the neutral validator has no filesystem, Git, process,
environment, or network authority.

Canonical result ordering is domain-aware:

- every package, path, toolchain, diagnostic-code, and invalidation set is
  lexicographically sorted;
- diff-selection sets are disjoint where
  `prerequisite_packages` excludes already affected packages;
- targets sort by `(rule, name)` and commands retain execution order;
- shards sort by index while their assignment, closure, and toolchain sets
  sort lexicographically; and
- toolchain maps contain every registry key even when all values are false.

The canonical v1 toolchain registry is:

`cpp`, `dart`, `dotnet`, `elixir`, `go`, `haskell`, `java`, `kotlin`, `lua`,
`ocaml`, `perl`, `python`, `ruby`, `rust`, `swift`, and `typescript`.

`c` and `cpp` packages map to `cpp`; C#, F#, and .NET map to `dotnet`; WASM
maps to `rust`. OCaml is present in this decision registry before its build-tool
implementation is promoted. Unknown package languages and unknown forced
toolchains are stable validation errors rather than new result-map keys.
`scheduled_packages: null` selects every supplied package, while `[]` selects
none. Forced toolchains are unioned into the derived set.

The process-free CLI record standardizes a canonical parser surface. Its input
contains `argv`, `dispatch_outcome`, and `requires_execution: false`. `argv`
accepts at most 64 non-empty UTF-8 tokens, each at most 256 Unicode scalar
values and at most 4,096 encoded bytes in aggregate. The fixture envelope
admits only the exact one-over boundaries of 65 tokens and 257 scalar values so
portable cases can prove their rejection without admitting unbounded input.
Only the following long-form spellings are accepted; a value flag accepts
either `--name value` or `--name=value`:

| Kind | Flags |
|---|---|
| Boolean | `--force`, `--dry-run`, `--validate-build-files`, `--no-validate-build-files`, `--detect-languages`, `--emit-shard-matrix`, `--clippy` |
| Integer | `--jobs`, `--shard-count`, `--shard-index` |
| Language | `--language` |
| Portable repository-relative path | `--root`, `--cache-file`, `--emit-plan`, `--plan-file` |
| Git ref data | `--diff-base` |

Every logical flag may occur at most once. Boolean flags do not accept values.
`jobs` and `shard-count` are in `1..256`; `shard-index` is in `0..255`.
`emit-plan` and `plan-file` are mutually exclusive. `shard-count` requires
`emit-plan`; `shard-index` requires `plan-file`; and `emit-shard-matrix`
requires both `emit-plan` and `shard-count`. The language value is `all` or a
closed discovery identifier: `c`, `cpp`, `csharp`, `dart`, `dotnet`, `elixir`,
`fsharp`, `go`, `haskell`, `java`, `kotlin`, `lua`, `mosaic`, `ocaml`, `perl`,
`python`, `ruby`, `rust`, `starlark`, `swift`, `twig`, `typescript`, or `wasm`.

The typed result always supplies deterministic normalized defaults after a
successful parse: absent `root`, `jobs`, plan paths, and shard values are
`null`; `language` is `all`; `diff_base` is `origin/main`; `cache_file` is
`.build-cache.json`; `validate_build_files` is true; and other booleans are
false. A literal `.` is accepted only for `root`; every other path is checked
lexically by the shared portable-path rules. No default may inspect the current
directory, CPU count, environment, platform, clock, or filesystem.

Argument-count, token-length, and aggregate-byte overflow is
`CLI_ARGUMENT_LIMIT`. The adapter-reserved flags `--conformance`,
`--workspace-root`, and `--output`
(including `--name=value`) are `CLI_ARGUMENT_RESERVED`. Response-file tokens
beginning with `@`, environment-assignment positionals, environment expansions,
shell metacharacters, redirection, and command substitution are
`CLI_ARGUMENT_UNSAFE`. Shell syntax includes grouping parentheses and the
Windows command escape `^`. Unsafe path values, including non-NFC and trailing-
slash forms, are `CLI_PATH_UNSAFE`. Git refs are slash-separated ASCII ref data;
no component may be empty, a dot form, begin with `.`, or end with `.` or
`.lock`, and range or trailing-slash forms are forbidden. One optional `~`
suffix must contain a canonical non-negative integer. Unknown,
duplicate, incomplete, out-of-range, positional, or inconsistent arguments are
`CLI_USAGE_INVALID`. Every parser rejection has exit code 2, omits the typed
parse record, emits exactly one stable error diagnostic, and does not echo the
rejected token. Overlapping failures use this precedence: argument limit,
reserved adapter flag, shell/environment/response-file syntax, path safety,
then ordinary usage. Once parsing succeeds, the supplied decision table
remains:

| Condition | Exit code |
|---|---:|
| `success` | `0` |
| `package_failure`, `validation_failure` | `1` |
| parser rejection | `2` |

Every process-free CLI case requires `requires_execution: false`; a true value
is rejected before workspace decoding. The reference runner independently
re-parses `argv` and rejects dishonest typed results. Native front-door
invocation and machine-output compatibility become conformance claims only
when a later sandbox executes each language front door.

## Security and trust boundary

A fixture is data supplied to a program that can execute commands. Therefore:

1. The runner MUST treat every fixture and adapter binary as untrusted by
   default. A fixture cannot
   grant itself trust with `trusted_execution`. Execution trust comes only from
   out-of-band runner policy: an explicit operator/CI flag plus one reviewed,
   domain-separated authority-bundle digest. Each closed authorization profile
   binds only the exact source revision and components it actually consumes.
   The initial capability-preflight profile binds no corpus, adapter, launcher,
   or executable case. A corpus digest alone is not authorization.
   Pull-request changes are untrusted until reviewed and approved out of band.
2. Every adapter run, including a pure domain, MUST be enclosed by the outer
   runner sandbox. Pure domains MUST NOT execute fixture commands, spawn child
   processes, use the network, or consult the host checkout.
3. Every adapter receives a fixed runner-owned sanitized environment. Fixture
   environment values remain inert JSON input and are never applied to the
   adapter process. A trusted execution adapter may pass only explicitly
   allowlisted `CONFORMANCE_*` keys to its sandboxed children. Execution
   fixtures MUST run with no inherited secrets, filesystem containment, and
   network disabled. If the
   runner cannot enforce both filesystem and network containment on the current
   platform, it MUST fail closed or report a non-passing `skipped` result; it
   MUST NOT execute the adapter or commands.
4. Materialization MUST reject absolute, parent, drive-relative, UNC, device,
   alternate-data-stream, NUL-containing, reserved-name, case-folding, Unicode
   normalization, symlink, and reparse-point escapes.
5. The runner MUST reject non-regular files and use handle-relative, no-follow
   operations (or an equivalent atomic "beneath root" primitive) for every
   materialization, read, write, copy, and output operation. A separate
   check-then-use containment check is insufficient because a link or reparse
   point can be swapped between the check and operation.
6. Fixture-controlled output paths MUST remain below a runner-owned temporary
   directory and use atomic replacement.
7. Plan `rel_path`, declared sources, load paths, and build commands are
   untrusted inputs. Parsing a plan MUST NOT execute commands.
8. Fixture limits are requests, not authority. The effective limit is the
   smaller of the fixture request and a runner-controlled hard ceiling. Hard
   ceilings cover input JSON bytes/depth, decoded file bytes/count, process
   count, CPU time, memory, wall time, combined stdout/stderr/result bytes, and
   workspace size for the adapter and its entire process tree. Output limits are
   enforced while streaming, not after capture. Limit exhaustion produces a
   stable diagnostic.
9. Results MUST redact the temporary root and MUST NOT contain environment
   values, credentials, usernames, or host-specific absolute paths.
10. Schema validation is necessary but not sufficient; semantic safety checks
    are mandatory in the runner and every adapter.
11. The runner resolves each trusted adapter executable and launches it with
    the fixed sanitized runner environment and a direct argument vector, never
    through a fixture-controlled shell command. The executable, case,
    workspace-root, and result paths are separate arguments even when they
    contain shell metacharacters.
12. Domain/capability consistency is semantic: only execution-domain cases may
    request `trusted_execution`, every execution case must request it, and the
    capability request never confers trust by itself. The runner also requires
    exact equality between top-level `domain` and `input.operation`.
13. Security invariants are runner-enforced and non-oracular. Fixture-controlled
    `expected`, `platforms`, `capabilities`, and `limits` values can never
    authorize host or network access, weaken hard ceilings, or turn a sandbox
    escape into a passing result.
14. The runner requires exact equality between fixture `id` and
    `expected.case_id`, and between fixture `domain` and `expected.domain`.
15. `input.arguments` remains inert JSON data. It MUST NOT be appended to the
    adapter invocation or alter the runner-owned case, workspace-root, or output
    arguments. Per-domain adapters interpret only registered options, and every
    path-valued option receives the same atomic beneath-root validation.
16. Before schema validation, the runner performs bounded strict UTF-8 RFC 8259
    parsing. It rejects a BOM, duplicate object keys at any depth, non-finite
    numbers, floating-point values, integers outside the interoperable range,
    invalid or unpaired Unicode, excessive nesting, and oversized raw input.
    Different language runtimes MUST NOT apply first-key/last-key or permissive
    numeric behavior to security decisions.

### 14. Trusted-execution delivery profile

Trusted execution is delivered in independently reviewable layers. A policy or
schema layer MUST NOT be treated as an execution sandbox:

1. The process-free policy layer closes the execution input and result records,
   captures one immutable exact-byte execution-corpus snapshot, computes its
   framed SHA-256 digest, validates runner-owned adapter and backend identities,
   and returns stable non-passing results for unavailable backends. It imports
   no process API and never materializes a workspace.
2. The Linux layer may execute only through a pinned, already-present OCI image
   identity. The runner MUST NOT pull, build, tag, or resolve a mutable image
   name during a conformance run. The container uses private mount, user, PID,
   and network namespaces; a read-only root filesystem; no new privileges; no
   capabilities; no host devices; a non-root identity; only explicit
   read-only inputs; a size-bounded writable tmpfs; cgroup-backed aggregate
   limits; streaming output accounting; and whole-container termination.
   The supported v1 runtime is local, rootless Podman at the fixed absolute
   path `/usr/bin/podman`, using local `crun`, cgroup v2, delegated `cpu`,
   `memory`, and `pids` controllers, and seccomp. Remote Podman, rootful
   Podman, Docker, mutable image references, PATH lookup, and best-effort
   fallback are not conforming backends.
3. The Windows layer requires a capability-less AppContainer or LPAC and
   private filesystem ACLs. The child is created suspended, assigned to a Job
   Object with kill-on-close, no-breakaway, process, CPU, and memory limits,
   and only then resumed. Every filesystem operation is root-handle-relative
   and rejects reparse points.
4. The macOS layer remains unavailable until a signed helper or isolated VM
   backend can prove filesystem and network containment, aggregate resource
   ceilings, bounded writable storage, and full descendant termination.
   `sandbox-exec`, a copied working directory, process groups, or `rlimit`
   alone do not satisfy this contract.
5. Execution semantics enter the reviewed corpus only after an enforcing
   backend exists. Command ordering, fail-stop, dependency skips, dry-run,
   jobs, resource locks, legacy shell behavior, and structured direct argv are
   fixture oracles. Filesystem escape, network denial, environment leakage,
   link races, cancellation, descendant termination, and every hard ceiling
   remain runner-owned invariant probes; fixtures cannot define them away.

The execution policy is separate from `implementations.json`. It contains an
exact conformance revision, exact execution-corpus SHA-256, runner-controlled
hard ceilings, backend identities, and adapter executable digests. A backend
or adapter marked ready requires an immutable SHA-256 identity. The policy does
not contain operator authorization: `run-case` additionally requires an
explicit `--allow-trusted-execution` invocation flag, an exact reviewed source
revision, and the corresponding out-of-band approved authority-bundle SHA-256.
The old corpus-only approval is deliberately insufficient.

The process-free authority bundle is an external, post-review artifact
described by `execution-authority.schema.json`. It is generated only after the
reviewed commit and required backend artifacts exist; a production bundle is
not checked into the commit whose identity it carries. The v1 preflight
profile's closed record binds:

- one exact authorization scope, repository, Linux platform/architecture, and
  full Git commit and tree object identities;
- the policy, authority, and Linux OCI identity schemas;
- the checked-in execution policy;
- the process-free bootstrap runner;
- the process-free authority verifier;
- the process-free Linux OCI result validator and the separately authorized
  process-owning capability broker;
- the exact raw Linux backend identity document stored beside the external
  bundle.

The Linux backend identity document transitively binds the reviewed Podman,
`crun`, and Conmon binaries, exact OCI manifest/config identities, seccomp profile,
in-image shim, and invariant probe. The bundle binds the exact raw identity
document; the verifier validates its typed fields and cross-field identities.
A future seccomp artifact or host execution launcher becomes authority only
after its exact raw bytes are a separate role. The current preflight
implementation MUST NOT be mislabeled as an enforcing execution launcher.

Bundle components are a closed object with eight fixed roles. Seven paths are
fixed repository-relative constants; the Linux identity is the sole
bundle-relative artifact and has a fixed filename. Missing, unknown, extra, or
role-swapped components fail schema validation. The verifier rejects a linked,
reparse, non-regular, or multiply linked final file, unsafe paths, exact
byte-length/digest mismatches, and source-identity mismatches. Component
identity is the retained approved bytes, not pathname topology. The protected
orchestrator proves the checkout tree; the later process handoff additionally
requires atomic beneath-root traversal and an exact-byte loader. These reads
remain process-free and never enumerate or decode an execution case.

Authorization scopes are cryptographically and semantically distinct. Schema
v1 admits only `linux_capability_preflight_v1`: it approves the exact
components intended for a future host/image capability inspection and binds an
empty execution corpus and no adapters. Its process-free verifier cannot
import a process backend, create a container, or decode a case. The exact-byte
loader, invariant-probe profile, and trusted-execution profile use distinct
domain-separated scopes and closed contracts after their corresponding
components exist; a digest for one scope is therefore structurally unusable
for another.

The authority SHA-256 uses this exact framing:

1. append the ASCII domain separator
   `coding-adventures/build-tool-authority/linux-capability-preflight/v1`
   followed by one NUL;
2. append the unsigned 64-bit big-endian exact raw-bundle byte length; and
3. append the exact bounded raw UTF-8 JSON bytes.

The bundle MUST NOT contain its own digest. Exact-byte identity is deliberate:
whitespace, key order, or a trailing newline changes the approval. The runner
checks the syntactically valid out-of-band digest with a constant-time
comparison before following any component path named by the bundle. It then
strictly parses the already-approved bytes, rejects duplicate keys and invalid
Unicode, validates the closed schema, and proves every component and semantic
cross-equality.

The protected orchestrator supplies the expected full commit and tree
identities from immutable runner metadata and proves the checkout is exactly
that revision before invoking repository code. The approved authority digest
is the sole out-of-band content approval. Recomputing a candidate digest inside
an untrusted pull request does not approve it.

For `linux_oci`, `identity_sha256` is the SHA-256 of the exact raw bytes of a
closed Linux OCI backend identity document validated by
`linux-oci-backend.schema.json`. That document binds the statically linked
Podman runtime, `crun`, and Conmon binaries, their fixed absolute paths, the
exact OCI manifest and local config image identities, the reviewed seccomp
profile, and the in-image shim and runner-owned invariant probe. The runtime
identity MUST declare `linkage` as `static`. The image `reference` contains the manifest
digest and MUST agree with `manifest_sha256`; a run addresses only the already
present `sha256:<config_sha256>` image with pull disabled. The runner verifies
both image identities, operating system, architecture, and absence of
image-declared volumes before it creates a container.

Linux capability validation is implemented in a separate backend module. Its
direct CLI is authority-disabled, and the process-free authority verifier MUST
NOT import it. The backend is a pure consumer of brokered command results: it
has no process import, pathname binary reopen, state-root construction, or
default command/digest implementation. The authority-gated broker proves a
non-root Linux amd64 process, a real cgroup-v2 delegated root with enabled
`cpu`, `memory`, and `pids` controllers, required kernel seccomp actions, exact
runtime binary hashes, and the exact prepopulated local image. It forces local
Podman mode and rejects a malformed, non-amd64, or dynamically linked Podman
ELF before command rendering. Before Podman starts, the broker closes every
descriptor outside its exact command allowlist, installs a Landlock ABI-v1
execute ruleset whose sole allow-rule is the already-retained Podman inode, and
installs an amd64 classic-seccomp filter. Podman starts through
`/proc/self/fd/<retained-fd>` pathname `execve`, while pre-exec hooks,
`catatonit`, every other pathname-backed helper, `execveat`, anonymous
executable memfds, executable mappings, and descriptor receipt or acquisition
through `recvmsg`, `recvmmsg`, `pidfd_getfd`, or `open_by_handle_at` are denied
by the inherited kernel policy regardless of `PATH`. This closes
post-transition executable creation and descriptor replenishment in
broker-command descendants; it does not remove the already-loaded
protected Python, standard-library, native-extension, libc, or loader
runner-image TCB.
The broker uses the closed `version --format json` request instead of
`podman info`, whose host inspection executes configured helpers and package
managers outside this authority. The process-free backend validates only the
bounded local version and image results. Missing or mismatched capabilities
produce a stable non-passing result before any fixture is decoded or
materialized.

The exact loader is a separate loadability-only prerequisite, not yet the
capability-command handoff. Its authority record is described by
`execution-preflight-loader-authority.schema.json`, uses authorization scope
`linux_capability_preflight_loader_v1`, and is approved with this distinct
framing:

1. append the ASCII domain separator
   `coding-adventures/build-tool-authority/linux-capability-preflight-loader/v1`
   followed by one NUL;
2. append the unsigned 64-bit big-endian exact raw-bundle byte length; and
3. append the exact bounded raw UTF-8 JSON bytes.

The loader profile binds exactly ten roles: its own authority schema, the
execution policy and schema, the Linux identity schema, the process-free
bootstrap and authority verifier, the exact loader, the stdlib-only Linux
preflight backend, the closed backend import manifest, and the external Linux
identity. The protected source commit/tree remains mandatory. The older
eight-role `linux_capability_preflight_v1` bundle cannot be upgraded or reused.

The loader profile and implementation have these requirements:

1. Authority validation opens repository and bundle roots once, traverses
   every fixed component path one segment at a time relative to retained
   directory handles, and applies no-follow, directory, close-on-exec,
   bounded-read, stable-file, and singly-linked regular-file checks. Absolute,
   empty, dot, linked, and separator-containing path segments fail closed.
2. The stage copies the exact retained loader, backend, import-manifest, and
   identity bytes into anonymous Linux memory files and applies write, grow,
   shrink, and seal seals before a worker sees them. If handle-relative
   traversal, anonymous files, or sealing are unavailable, it fails closed.
3. One fresh worker starts with the protected interpreter using `-I -S -B`, a
   fixed scrubbed environment, no checkout directory on `sys.path`, no bytecode
   cache, no caller modules, and only the sealed component descriptors. The
   interpreter, standard library, native extensions, libc, and dynamic loader
   are explicitly part of the protected runner-image TCB.
4. The worker strictly parses the closed import manifest, rejects invalid
   UTF-8, a BOM, NUL, relative or wildcard imports, and any import not listed
   exactly. It rejects executable module/class statements, decorators,
   defaults, comprehensions, or dynamic imports outside the closed static
   profile, then compiles the sealed backend bytes without executing them.
   Every declared import root must be reviewed standard library. The backend
   has no repository or third-party dependency.
5. The worker verifies the exact loader/backend/manifest/identity digests and
   the backend's structural `preflight_brokered`, unavailable-error, and
   command-result declarations. It does not execute
   backend module code, invoke
   preflight, inspect Podman, open an execution case, construct a container
   argv, or retain a reusable worker.
6. The parent bounds the worker protocol, timeout, output, descriptor set, and
   exit status. Success is only a loadability receipt binding the authority
   digest, protected source IDs, and exact component digests. It is not
   capability, containment, or readiness evidence.

The protected capability-command broker has a third, non-reusable authority
record described by
`execution-capability-broker-authority.schema.json`. It uses authorization
scope `linux_capability_preflight_broker_v1` and this distinct exact-byte
framing:

1. append the ASCII domain separator
   `coding-adventures/build-tool-authority/linux-capability-preflight-broker/v1`
   followed by one NUL;
2. append the unsigned 64-bit big-endian exact raw-bundle byte length; and
3. append the exact bounded raw UTF-8 JSON bytes.

The broker profile binds exactly thirteen roles: its authority schema; the
execution policy and schema; the Linux identity schema; the process-free
bootstrap and authority verifier; the exact loader; the process-free Linux
preflight backend; the broker-specific closed backend import manifest; the
capability broker; the language-neutral broker behavior manifest and its exact
schema; and the external Linux identity. The protected source commit/tree
remains mandatory. The eight-role preflight and ten-role loader authorities
cannot be upgraded or reused.

The broker behavior is closed by
`linux-capability-preflight-broker.schema.json` and
`linux-capability-preflight-broker.json`:

1. The protected parent verifies the bundle first, retains the repository and
   bundle roots, and passes only sealed approved source/configuration
   descriptors to a fresh isolated worker. The protected interpreter, standard
   library, native extensions, libc, and dynamic loader remain the immutable
   runner-image TCB.
2. The worker opens `/usr/bin/podman`, `/usr/bin/crun`, and `/usr/bin/conmon`
   once with no-follow
   and close-on-exec controls, then requires each to be a root-owned,
   group/world-non-writable, executable, regular file without set-user-ID or
   set-group-ID bits. It hashes retained bytes and compares stable pre/post
   `fstat` identities including ctime. It also parses Podman's bounded ELF64
   program-header table and rejects any `PT_INTERP`, malformed layout, or
   architecture other than amd64. This static-linkage requirement keeps the
   dynamic loader from becoming an allowed execution trampoline. Podman is
   executed from the retained descriptor. The exact command supplies the reviewed absolute
   `/usr/bin/crun` and `/usr/bin/conmon` paths, whose bytes are independently
   retained and verified. This preflight does not claim that Podman reports
   those paths or executes either binary. Later container execution still
   requires the immutable runner-image TCB receipt to bind their absolute
   pathnames and all remaining ambient dependencies.
3. The protected orchestrator supplies an already-open private state-root
   descriptor containing only a private `storage` child prepopulated with the
   reviewed image. The broker retains that child and creates exactly `config`,
   `home`, `runtime`, and `runroot` relative to the root, with mode `0700`,
   no-follow semantics, same-owner checks, and no path-based reopen. Command
   arguments and environment locate retained state children only through
   `/proc/self/fd/<fd>`. The broker never pulls or imports an image.
4. The broker renders exactly two direct Podman requests in order:
   `--remote=false version --format json` and `--remote=false image inspect
   --format json sha256:<approved-config>`. Only the image request carries the
   exact retained root, runroot, reviewed `crun` and Conmon paths, and `vfs`
   global options from the manifest. `PATH=/nonexistent` makes unexpected
   ambient lookup fail closed. Before the final sandbox transition, the child
   closes every descriptor outside the manifest's allowlist. A Landlock
   execute-only filesystem ruleset permits pathname-backed execution only of
   the retained static Podman inode, and Podman starts via pathname `execve` of
   `/proc/self/fd/<retained-fd>`. An amd64 classic-seccomp filter kills
   architecture mismatch and the x32 syscall space; denies `execveat`,
   `memfd_create`, `memfd_secret`, `recvmsg`, `recvmmsg`, `pidfd_getfd`,
   `open_by_handle_at`, `uselib`, and `io_uring_*`; and returns `EPERM` for
   `mmap(PROT_EXEC)`, `mprotect(PROT_EXEC)`, `pkey_mprotect(PROT_EXEC)`, and
   `shmat(SHM_EXEC)`. Both restrictions are inherited by every fork, namespace
   transition, and re-exec. The broker refuses to run if either transition
   cannot be installed. This prevents broker-command descendants from creating
   new anonymous executable mappings or executing unapproved pathname- or
   FD-backed code after the transition; it does not claim total host-code
   provenance or remove the protected interpreter/stdlib/libc/loader from the
   runner-image TCB. No fixture, caller argument, shell, host environment,
   network request, image pull, container operation, adapter, or invariant
   probe can alter this grammar.
5. Each command has null stdin, a retained `home` cwd, an exact scrubbed
   environment, and the manifest's closed descriptor set. Standard output and
   standard error are read concurrently in nonblocking mode under one
   262144-byte aggregate streaming ceiling. The command deadline is 15000
   milliseconds. Partial output after a limit, timeout, or cleanup failure is
   rejected.
6. Before releasing the child to execute, the broker puts it in a fresh
   delegated cgroup-v2 child, creates a private session, installs parent-death
   termination, and acts as a subreaper. Absence of delegation or `cgroup.kill`
   fails before spawn. On every failure and after normal exit, the broker uses
   `cgroup.kill`, verifies `cgroup.events` reports `populated 0`, supplements
   with process-group termination, reaps adopted descendants, and completes
   cleanup within 5000 milliseconds.
7. The internal worker protocol contains only the two bounded command results
   or one closed error. It accepts no loader/backend source and carries no
   authority digest, source identity, conformance status, or readiness claim.
   The authority-gated parent alone loads the exact approved process-free
   backend, strictly validates the internal protocol, and adds authority/source
   bindings to both passing and non-passing receipts.
8. Successful command results are handed to the process-free backend's
   `preflight_brokered` interface. JSON depth exhaustion and every malformed
   runtime response produce the stable
   `LINUX_OCI_RUNTIME_RESPONSE_INVALID` diagnostic. A successful result proves
   only capability preflight; it creates no execution case and does not mark
   Linux containment or trusted execution ready.

The broker parent CLI is authority-gated. Worker mode is an internal,
non-authoritative process boundary intrinsically unable to accept executable
Python components or emit an authority/readiness receipt. The bare Linux backend
CLI remains disabled. Pull-request CI exercises schemas plus Linux retained-FD,
pathname/FD-exec, executable-mapping, stream, limit, timeout, and
descendant-cleanup helpers. Real Podman
inspection belongs to a protected no-secrets, read-only reviewed-revision
workflow supplied with the approved broker-authority digest and immutable
runner-image TCB.

The first Linux delivery tranche contains identity validation, capability
preflight logic, and construction of the runner-owned invariant-probe
container argv. It does not invoke that argv and MUST NOT decode or execute
fixture commands. The candidate argv specifies an exact config image identity
and `--pull=never`, a private unmapped rootless user namespace, private
PID/IPC/UTS/cgroup namespaces, network disabled, a read-only root with
implicit writable tmpfs mounts disabled, all capabilities dropped,
`no_new_privileges`, no devices or bind mounts, a fixed non-root identity and
environment, and one bounded runner-owned tmpfs. A zero-byte workspace is
rejected rather than expressed as `tmpfs size=0`, which can mean unlimited.
Swap is disabled with the cgroup v2 `memory.swap.max=0` control;
`--memory-swap=<memory>` is not used. CPU quota limits rate only, so later
execution MUST also meter aggregate `cpu.stat usage_usec` and kill the entire
container cgroup at the effective CPU-time ceiling.

The checked-in execution policy remains disabled and Linux remains
`unavailable` until the exact identity document and image have passed every
runner-owned filesystem, network, environment, namespace, resource, output,
cancellation, and descendant-termination probe in a protected Linux
workflow. Preflight success alone never marks the backend ready.

The execution-corpus snapshot is a closed, process-free exact-byte boundary:

1. Capture opens the absolute `execution-cases/` directory without following a
   link or reparse point and retains that root while it enumerates and reads
   members. POSIX capture traverses and opens members relative to retained
   directory descriptors. Windows capture requires a fixed local drive whose
   DOS target is one non-remappable hard-disk volume, retains a non-reparse
   directory chain, enumerates the final root by handle, matches each member's
   volume serial and file identity to that enumeration, and prevents pathname
   mutation while each no-follow member handle is opened. An implementation
   that cannot provide these guarantees fails closed.
2. The corpus contains only direct, lowercase-`.json` members. Names are
   portable relative paths in exact NFC form, contain no separator, and are
   unique under NFC plus Unicode case folding. Non-regular, linked, reparse,
   multiply linked, oversized, or identity-aliased members fail closed.
   Enumeration stops after 4096 directory entries, the corpus contains at most
   256 cases, each case is at most 2000000 raw bytes, and the complete retained
   snapshot is at most 16777216 raw bytes.
3. Each member is opened once, read under the runner byte ceiling, and checked
   for a stable device/file identity, link count, size, and modification/change
   identity before and after the read. The directory membership is checked
   again before capture completes. The snapshot retains the sorted names and
   immutable raw `bytes`; later validation or selection does not reopen a
   pathname.
4. A typed selector accepts exactly one canonical direct member name. An unsafe
   name, a case- or normalization-alias of a retained member, and a missing
   member are distinct stable failures. A successful selection binds the
   requested name, the snapshot's corpus digest, and the already-retained exact
   bytes. Renaming, replacing, linking, or mutating the pathname after capture
   cannot change the selected bytes. Member, snapshot, and selection records
   have factory-only constructors; the snapshot factory revalidates every
   member and computes the digest rather than accepting one from a caller.
5. Snapshot capture, digesting, and selection do not parse a case, import a
   process API, confer authority, mark an adapter or backend ready, or execute
   fixture content.

The execution-corpus digest is SHA-256 over the snapshot's members sorted by
their direct portable name relative to `execution-cases/`. For each case,
append the unsigned 64-bit big-endian path-byte length, UTF-8 path bytes,
unsigned 64-bit big-endian raw-content length, and exact retained bytes. The
empty corpus therefore has the standard SHA-256 empty digest. Any byte,
filename, addition, or removal changes the internal corpus identity; it does
not grant authority.

The process-free `validate-corpus` and `validate-result` bootstrap commands
remain unchanged and MUST reject execution intent. A separate execution
contract validator may validate schemas, semantic invariants, policy, and
digests without decoding executable file payloads, setting permissions,
creating a workspace, probing a toolchain, importing a process API, or
launching anything.

Pull-request workflows may run only these process-free checks and fake-backend
unit tests. They MAY print an unapproved candidate bundle for review. Real
execution requires a protected reviewed revision, read-only repository
permissions, no repository secrets, and the approved authority-bundle digest
supplied out of band. `pull_request_target` MUST NOT execute changed fixtures
or runner code.

## Capability registry

V1 capabilities are:

| Capability | Final parity |
|---|---:|
| `ci_gate_selection` | required |
| `discovery` | required |
| `resolution` | required |
| `graph` | required |
| `diff_selection` | required |
| `hashing_cache` | required |
| `starlark` | required |
| `plan_v1_read` | required |
| `plan_v1_write` | required |
| `sharding` | required |
| `execution` | required |
| `validation` | required |
| `toolchain_detection` | required |
| `cli` | required |
| `trusted_execution` | required, platform-gated |

An implementation manifest added by the fixture-runner work records supported
capabilities and reviewed temporary expected failures. A missing capability
never becomes an implicit pass.

## Delivery and completion gates

The conformance program proceeds in dependency order:

1. land this contract, the v1 fixture schema, and schema self-tests;
2. add the cross-implementation runner and representative fixtures;
3. make the Go operational reference pass, including structured Starlark and
   B05 behavior;
4. remediate existing implementations in fixture-failure order;
5. add Java, Kotlin, and Dart build tools;
6. add the OCaml build tool after the OCaml lane substrate is stable;
7. decide the C/C++ graduation and native build-tool requirement; and
8. run every supported implementation against the same corpus in CI.

The project is not at build-tool parity until:

- every required domain has positive and adversarial cases;
- all established implementations pass all applicable required cases or have a
  reviewed shared-engine exception;
- Go-emitted plans are consumed by every implementation and every
  implementation emits plans consumed by Go;
- Linux, macOS, and Windows execution cases pass where applicable;
- zero unreviewed expected failures remain; and
- the parity roadmap records the conformance revision for every front door.
