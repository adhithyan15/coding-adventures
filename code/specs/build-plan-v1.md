# Build Plan Specification — v1

## Overview

The **build plan** is a versioned JSON manifest that serializes the build tool's
discovery, dependency resolution, and change detection results. It enables
cross-job communication in CI: the `detect` job computes the plan once, and all
`build` jobs on different platforms consume it — eliminating redundant computation.

## Motivation

This is the interchange schema, not a claim that every build-tool front door
already implements it. Cross-language behavior and fixtures are governed by
[`build-tool-conformance.md`](build-tool-conformance.md).

The CI pipeline has two jobs:

1. **detect** — compiles the build tool, discovers packages, resolves
   dependencies, runs git diff, and determines which languages need toolchains.
2. **build** — installs toolchains, compiles the build tool again, and repeats
   all of the above before actually running builds.

Steps 1–5 of the 11-step build flow are deterministic metadata computation,
including platform-specific BUILD selection, dependency graphs, and affected
closures; they do not execute package builds. By serializing the host state and
the platform overrides as a JSON artifact, each build job skips discovery,
resolution, and diff analysis while selecting the state for its own runner.

## JSON Schema

The machine-readable schema is checked in at
[`schemas/build-plan-v1.schema.json`](schemas/build-plan-v1.schema.json). The
embedded copy below remains explanatory; conformance runners validate against
the checked-in schema.

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "title": "Build Plan v1",
  "description": "Serialized build plan for cross-job/cross-platform build orchestration.",
  "type": "object",
  "required": ["schema_version", "packages", "dependency_edges", "languages_needed"],
  "additionalProperties": true,
  "properties": {
    "schema_version": {
      "type": "integer",
      "const": 1,
      "description": "Schema version number. Readers MUST reject plans with a schema_version higher than what they support, falling back to the normal discovery flow."
    },
    "diff_base": {
      "type": "string",
      "description": "Git ref used for change detection (e.g., 'origin/main', 'HEAD~1'). Informational — the build job does not re-run git diff."
    },
    "force": {
      "type": "boolean",
      "default": false,
      "description": "When true, all packages should be rebuilt regardless of change detection or cache."
    },
    "affected_packages": {
      "type": ["array", "null"],
      "items": { "type": "string" },
      "description": "Qualified names of packages that need building. Semantics: null means 'all packages' (force mode or git diff unavailable). An empty array [] means 'nothing changed — build nothing'. A non-empty array lists specific affected packages."
    },
    "packages": {
      "type": "array",
      "description": "ALL discovered packages, not just affected ones. The executor needs the full list to compute 'dep-skipped' status and the complete dependency graph.",
      "items": {
        "$ref": "#/$defs/package_entry"
      }
    },
    "dependency_edges": {
      "type": "array",
      "description": "Directed edges representing the dependency graph. Each edge is [from, to] where from→to means 'to depends on from' (i.e., from must be built before to).",
      "items": {
        "type": "array",
        "items": { "type": "string" },
        "minItems": 2,
        "maxItems": 2
      }
    },
    "languages_needed": {
      "type": "object",
      "description": "Map of language name to boolean indicating whether that language's toolchain is needed for this build.",
      "additionalProperties": { "type": "boolean" }
    },
    "platform_overrides": {
      "type": "object",
      "description": "Optional dependency graph and affected closure selected by runner OS.",
      "additionalProperties": {
        "$ref": "#/$defs/platform_state"
      }
    },
    "shards": {
      "type": "array",
      "description": "Optional prerequisite-closed build shards for multi-runner CI execution. See build-plan-sharding.md.",
      "items": {
        "$ref": "#/$defs/shard_entry"
      }
    },
    "pr_sharding_selected": {
      "type": "boolean",
      "description": "Optional marker that the bounded adaptive incremental Linux PR policy selected a split. When true, pr_shards contains the strict partition consumed by PR shard workers."
    },
    "pr_shards": {
      "type": "array",
      "description": "Optional prerequisite-closed Linux-only partition for an incremental pull request. It does not replace the platform-union shards field used by forced full builds. See build-plan-sharding.md.",
      "items": {
        "$ref": "#/$defs/shard_entry"
      }
    },
    "windows_pr_sharding_selected": {
      "type": "boolean",
      "description": "Optional marker that the bounded adaptive incremental Windows PR policy selected a split. When true, windows_pr_shards contains the strict partition consumed by Windows PR shard workers."
    },
    "windows_pr_shards": {
      "type": "array",
      "description": "Optional prerequisite-closed partition of the Windows affected set (platform_overrides.windows) for an incremental pull request. Independent of the Linux pr_shards partition. See build-plan-sharding.md.",
      "items": {
        "$ref": "#/$defs/shard_entry"
      }
    },
    "ci_jobs": {
      "type": "object",
      "description": "Optional. Maps each gate id in code/specs/data/ci-gates.json to whether this change requires that CI job. Absent when no gate registry was consulted. See ci-gate-registry.md.",
      "additionalProperties": { "type": "boolean" },
      "propertyNames": { "pattern": "^[a-z0-9][a-z0-9_-]*$" }
    }
  },
  "$defs": {
    "package_entry": {
      "type": "object",
      "required": ["name", "rel_path", "language", "build_commands"],
      "additionalProperties": true,
      "properties": {
        "name": {
          "type": "string",
          "description": "Qualified package name: a lowercase language plus a case-preserving package identity (for example 'python/starlark-vm' or 'swift/Code128')."
        },
        "rel_path": {
          "type": "string",
          "description": "Path relative to the repository root. MUST use forward slashes (/) as separator on all platforms. Consumers convert to platform-native separators on read."
        },
        "language": {
          "type": "string",
          "pattern": "^[a-z][a-z0-9-]*$",
          "description": "Open language identifier inferred from the package path. The registry is maintained by the conformance contract; additive language identifiers do not require a plan schema bump."
        },
        "build_commands": {
          "type": "array",
          "items": { "type": "string" },
          "description": "Shell commands to execute for building/testing. For Starlark BUILD files, these are generated from the declared rule. For shell BUILD files, these are the raw lines."
        },
        "is_starlark": {
          "type": "boolean",
          "default": false,
          "description": "Whether the BUILD file uses Starlark syntax (as opposed to raw shell commands)."
        },
        "declared_srcs": {
          "type": "array",
          "items": { "type": "string" },
          "default": [],
          "description": "Glob patterns declaring which source files are inputs to this package. From the Starlark srcs field. Used for strict input hashing and git diff filtering."
        },
        "declared_deps": {
          "type": "array",
          "items": { "type": "string" },
          "default": [],
          "description": "Source-level dependency declarations from the Starlark deps field. These may be qualified package names, same-language shorthand names, or repository labels. Consumers use dependency_edges for resolved package identities."
        }
      }
    },
    "platform_state": {
      "type": "object",
      "required": ["dependency_edges", "affected_packages"],
      "additionalProperties": true,
      "properties": {
        "dependency_edges": {
          "type": "array",
          "items": {
            "type": "array",
            "items": { "type": "string" },
            "minItems": 2,
            "maxItems": 2
          }
        },
        "affected_packages": {
          "type": ["array", "null"],
          "items": { "type": "string" }
        }
      }
    },
    "shard_entry": {
      "type": "object",
      "required": ["index", "name", "assigned_packages", "package_names"],
      "additionalProperties": true,
      "properties": {
        "index": {
          "type": "integer",
          "description": "Stable shard index used by CI matrix jobs."
        },
        "name": {
          "type": "string",
          "description": "Human-readable shard label, e.g. shard-1-of-5."
        },
        "assigned_packages": {
          "type": "array",
          "items": { "type": "string" },
          "description": "Packages directly assigned to this shard."
        },
        "package_names": {
          "type": "array",
          "items": { "type": "string" },
          "description": "Assigned packages plus transitive prerequisites; this is the package set the shard builds."
        },
        "languages_needed": {
          "type": "object",
          "additionalProperties": { "type": "boolean" },
          "description": "Toolchains needed by this shard."
        },
        "estimated_cost": {
          "type": "integer",
          "description": "Heuristic cost used for balancing shards."
        }
      }
    }
  }
}
```

## Versioning Strategy

### Rules

1. **`schema_version`** is a required integer field. It starts at `1` and
   increments monotonically. It is NOT semver — just an integer.

2. **Readers MUST** check `schema_version` before parsing. If the version is
   higher than what the reader supports, it MUST reject the plan gracefully
   (log a warning, fall back to the normal discovery flow). It MUST NOT crash.

3. **Writers MUST** set `schema_version` to the version they implement. The
   `Write()` function enforces this — callers do not set it manually.

4. **Forward compatibility**: Both the top-level object and `package_entry`
   have `additionalProperties: true`. New optional fields can be added in
   future versions without breaking v1 readers (they simply ignore unknown
   fields).

5. **Breaking changes** require incrementing `schema_version`. A change is
   breaking if a v1 reader would misinterpret the plan or fail silently:
   - Removing or renaming a required field
   - Changing the type or semantics of an existing field
   - Restructuring arrays/objects (e.g., changing edge format)

6. **Additive changes** do NOT require a version bump:
   - Adding new optional fields
   - Adding new enum values to `language`
   - Adding new fields to `package_entry`

### Evolution Examples

| Change | Version Bump? | Rationale |
|--------|:---:|-----------|
| Add optional `build_timeout` to package_entry | No | Additive — v1 readers ignore it |
| Add optional `platform_overrides` top-level field | No | Additive |
| Add optional `shards` top-level field | No | Additive |
| Add optional `pr_sharding_selected` and `pr_shards` top-level fields | No | Additive Linux-only incremental PR partition |
| Add optional `windows_pr_sharding_selected` and `windows_pr_shards` top-level fields | No | Additive Windows-only incremental PR partition |
| Add optional `ci_jobs` top-level field | No | Additive |
| Add `"zig"` to the language enum | No | Additive |
| Rename `rel_path` → `path` | **Yes → v2** | Breaking — v1 readers expect `rel_path` |
| Change edges from `[[a,b]]` to `[{from:a, to:b}]` | **Yes → v2** | Breaking — structural change |
| Make `declared_srcs` required (currently optional) | **Yes → v2** | Breaking — v1 writers may omit it |
| Add optional `hashes` field | No | Additive |

## Path Conventions

- All paths in the plan use **forward slashes** (`/`) regardless of the
  platform that produced the plan.
- On write: `filepath.ToSlash(rel)` (Go), `path.replace("\\", "/")` (others).
- On read: `filepath.FromSlash(relPath)` (Go), `os.path.join()` (Python),
  `File.join()` (Ruby), `path.join()` (Node), etc.
- Paths are relative to the repository root. The consumer joins them with its
  own `repoRoot` to produce absolute paths.

## Semantics of `affected_packages`

| Value | Meaning |
|-------|---------|
| `null` | Rebuild all packages. Used when `force` is true or git diff is unavailable. |
| `[]` (empty array) | Nothing changed — build nothing. The build job skips execution entirely. |
| `["python/foo", "go/bar"]` | Only these packages (and their dependents, already computed) need building. |

The distinction between `null` and `[]` is critical. JSON serialization
preserves this: `null` serializes as `null`, `[]` serializes as `[]`.

The same distinction must hold one step earlier, in change detection. "Git
diff is unavailable" means Git **failed** (unknown base ref, missing merge
base and tips, not a repository, undecodable output). A diff that **succeeds
with no paths** (the branch's tree equals its base, for example after the same
change landed on main through another pull request) is not unavailable: it is
an empty change and yields `[]`, on the top level and in every
`platform_overrides` entry. A change source must therefore report failure
separately from its list of paths (the Go tool's
`gitdiff.GetChangedFilesWithStatus` returns an `error`); a source that returns
an empty list for both cannot tell `[]` from `null`, and turns every empty
pull request into a full rebuild. A real failure keeps the `null` fallback and
must be reported loudly (the Go tool prints an `ERROR:` line to stderr and,
under GitHub Actions, a `::warning::` annotation), because a full rebuild on a
fresh runner can take hours.

## Platform-specific graph state

The detect job resolves Linux, Darwin, and Windows BUILD metadata
into separate dependency graphs. The optional `platform_overrides` map stores
the dependency edges and prerequisite-closed affected set for `linux`,
`darwin`, and `windows`. Plan consumers select the entry for their runner OS;
plans without the optional map retain the top-level v1 graph and affected set.

This prevents a Windows-only native prerequisite from being scheduled on Unix
while still including its toolchain and package in the Windows build. The
top-level fields remain the detecting host's state for compatibility with v1
readers that do not know about platform overrides. Shared shards are assigned
from the union of every platform graph and affected set so platform-only work
cannot disappear from the matrix; each runner still intersects the shard with
its selected affected set before execution.

## Plan-file replacement

A writer MUST publish a complete plan with an atomic same-directory
replacement operation. Writing a second plan to an existing regular-file
destination MUST succeed on Linux, macOS, and Windows and leave only the second
complete plan visible. A writer MUST NOT require callers to delete or rename
the old destination first.

The writer stages the complete JSON in an exclusively created, writer-owned
sibling temporary file and then uses the platform's replace-if-present
primitive. It MUST NOT reuse or follow a predictable pre-existing staging
path. If staging or replacement fails, the pre-existing destination MUST remain
intact and the writer MUST make a best-effort attempt to remove its temporary
file before returning the error. This contract changes publication behavior
only; it does not change the v1 JSON schema or grant permission to follow
fixture-controlled paths.

## CLI Integration

### `--emit-plan <path>`

Runs steps 1–5 of the build flow (discover, evaluate Starlark, filter,
resolve deps, git diff), then serializes the results to `<path>` as JSON.
Can be combined with `--detect-languages` to also output language flags.
Exits after writing the plan.

### `--plan-file <path>`

Reads a build plan from `<path>` and reconstructs the in-memory state
(packages, dependency graph, affected set). Skips steps 1–5 and proceeds
directly to step 6 (hashing). If the file is missing, unparseable, or has
an unsupported `schema_version`, logs a warning and falls back to the
normal flow.

## CI Usage

```yaml
# Detect job: emit plan + language flags
- run: ./build-tool -root . -diff-base $BASE -detect-languages -emit-plan build-plan.json

- uses: actions/upload-artifact@v7
  with:
    name: build-plan
    path: build-plan.json
    retention-days: 1

# Build job: consume plan
- uses: actions/download-artifact@v8
  with:
    name: build-plan
  continue-on-error: true

- run: |
    PLAN=""
    if [ -f build-plan.json ]; then PLAN="-plan-file build-plan.json"; fi
    ./build-tool -root . $PLAN -language all
```

## Cross-Language Compatibility

Cross-language compatibility is a target that must be demonstrated, not
inferred from similarly named structs. Implementations currently differ in
whether they write plans, read plans, preserve `null` versus `[]`, support
shards, validate paths, and honor platform BUILD overrides.

The shared conformance corpus proves compatibility through a writer/reader
cross-product:

- every supported implementation must consume a Go-emitted plan; and
- Go must consume a plan emitted by every supported implementation.

No implementation is described as plan-compatible until those fixtures pass.
