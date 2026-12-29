# FM08 — Forme Deploy Runner

> **Status:** Headless v0 implemented. Core, filesystem, GitHub Pages, and
> CLI/product composition are complete through FM-B012.
> **Layer:** FM08 (last layer of the FM00 vision — applies a
> deploy manifest to a real target).
> **Predecessor:** `forme-aot-deploy-manifest-emitter` produces
> the manifest this runner consumes.

## Implementation status

| Surface | Status | Evidence / next step |
|---|---|---|
| Deploy manifest producer | Implemented | `forme-aot-deploy-manifest-emitter` produces the input contract. |
| Core planning and validation | Implemented in FM-B044 | `forme-deploy-runner-core` validates manifests, plans complete output sets, preflights bytes, and emits deterministic dry-run reports without capabilities. |
| Filesystem adapter | Implemented in FM-B045 | `forme-deploy-runner-fs-adapter` proves atomic tree replacement, rollback, idempotency, stale-file/directory pruning, and adversarial containment. |
| GitHub Pages source-branch adapter | Implemented in FM-B046 | Publishes one owned prefix of the repository's shared `gh-pages` source branch through atomic Git ref updates. |
| `forme deploy` composition | Implemented in FM-B047 | The FM07 CLI composes strict directory, bundle, and inline stores with filesystem and GitHub Pages targets; both live sites prove clean build, write-free inspection, explicit legacy bootstrap, publication, rollback tests, and availability checks. |
| CI publication of the repository sites | First-party Python | So that no npm code runs beside a write token, the blog, products and landing workflows publish the deploy input with `code/scripts/deploy_forme_pages.py`. It keeps this spec's ownership records and overwrite/delete rules, adds a per-site path allowlist, and omits legacy bootstrap. It also writes `.forme/publish-order/<owner>.json` (workflow file and run number) in the same commit: a lower-numbered run is skipped with a warning, a run of another workflow file is refused, and deleting the record on `gh-pages` resets the guard. Every run therefore commits and triggers a Pages build. Roll back by reverting on `main`; re-runs of runs created before the publisher existed have no guard. |

FM08 was originally checked in as FM05. FM-B011 moved it without changing its
deploy contract so FM05 can retain the Interactivity IR number reserved by
FM01–FM04.

## 1. Purpose

The deploy runner is a **standalone program** (not a pure
transform) that reads a `deploy-manifest.json` produced by
`forme-aot-deploy-manifest-emitter`, resolves each file's
content from a content store, and writes every file to a
deployment target — local filesystem, S3 bucket, Netlify edge,
Cloudflare Pages, etc.

It is the **publication trust boundary** where already-built artifacts become
files or remote objects. Earlier filesystem sources and emitters already use
narrow `storage:*` authority; this runner may additionally require an explicit
`filesystem:user`, `network:<host>`, or `env:<name>` grant for the selected
target. Pure planning stays in the capability-free core package.

## 2. Why a spec before implementation

Three reasons the runner ships as a spec first:

1. **Surface area.**  Deploy targets are diverse (fs / S3 /
   Netlify / Cloudflare / Vercel / arbitrary).  Locking the
   adapter interface before any single adapter exists prevents
   the first adapter from accidentally setting the contract for
   the rest.
2. **Capability budget.** This is the publication boundary and therefore the
   broadest effectful FM00 component. Filesystem sources and emitters already
   hold narrowly scoped storage capabilities; deployment may additionally need
   an explicitly selected external root, credential variables, or network
   hosts. Those scopes must be reviewable in one place.
3. **Atomicity semantics.**  Atomicity is harder than it
   looks — partial deploys, retry storms, and rollback all
   need to be designed-not-discovered.  Putting the
   guarantees on paper first prevents inconsistent behaviour
   across adapters.

## 3. Inputs

### 3.1 Required: `deploy-manifest.json`

The output of `forme-aot-deploy-manifest-emitter`.  Shape:

```json
{
  "version": 1,
  "baseUrl": "https://example.com",
  "fileCount": 7,
  "totalSizeBytes": 12345,
  "files": {
    "<outputPath>": {
      "outputPath": "...",
      "contentType": "...",
      "sizeBytes": <int>,
      "sha256": "<base64>",
      "source": "page-bundle | sitemap | robots | web-app-manifest | extra",
      "route": "...",        // only for page-bundle entries
      "lastmod": "..."       // only when present
    },
    ...
  }
}
```

The runner **MUST** re-validate the manifest before acting on
it (re-run `parsePageBundle`-style shape checks) — it cannot
trust the manifest content even though the upstream emitter
validated it.

#### 3.1.1 Portable output paths and ownership

Every manifest map key MUST equal its entry's `outputPath`. An output path is a
portable relative artifact path made from non-empty `/`-separated segments.
Validation MUST reject an empty path; leading `/` or `\\`; a Windows drive or
UNC prefix; `\\` as a separator; `.` or `..` segments; NUL/control characters;
colon-bearing segments (including NTFS alternate streams); duplicate normalized
paths; and file/directory prefix collisions such as `assets` plus
`assets/app.css`. A target MAY additionally reject collisions in its own
case-folding or normalization model. The complete new manifest and any previous
manifest MUST pass these checks before the runner reads target state or starts
a transaction.

The validated new manifest is the complete owned output set. A previous
manifest grants deletion authority only for its own validated paths beneath the
same target root; it never grants authority over an unlisted sibling. The
filesystem adapter MUST stage the complete new set in an exclusively created
sibling tree, reject symlinks or other linked path components and pre-existing
final targets in that tree, create files exclusively, and verify every
canonical parent remains inside the staging root. Before the final swap it MUST
reject a configured root that is itself a link and verify the canonical parent
contains both the root and staging tree. The old root is moved to a same-parent
backup, the complete staging tree is renamed into place, and failure restores
the backup. A prepared filesystem transaction therefore has explicit `commit`,
`finalize`, and `rollback` phases: `commit` performs the swap but retains the
old tree, `finalize` removes that backup only after post-publish checks succeed,
and `rollback` restores the backup (or removes a newly published root when no
old root existed). No per-file write or cleanup may follow a link or mutate an
external hard-link target. The convenience publication operation MUST roll
back any commit failure. Finalization is the explicit irreversible boundary:
if backup cleanup fails after it starts, the new root remains published and the
adapter reports cleanup residue rather than attempting to restore a potentially
partial backup.

The adapter binds the canonical parent and every transaction-owned lock,
staging, backup, and rollback directory to its filesystem identity. It MUST
revalidate identity and direct-child containment before each rename, recursive
deletion, or lock release. Rollback records whether the new root was displaced
and whether the old root was restored; cleanup retries after restoration MUST
never move or delete the restored root. A rollback or cleanup failure is
secondary to the content, cancellation, or commit failure that triggered it and
is attached as structured diagnostic context without replacing the primary
error code.

#### 3.1.2 v0 resource limits

The v0 core fails closed before content access when a manifest exceeds any of
these implementation limits: 16,777,216 JSON string characters, 100,000 files,
100 MiB for one file, or 1 GiB total content. Decoded object inputs receive the same file
and content limits. Output paths remain capped at 2,048 characters and 255
bytes per segment. Entries that share one SHA-256 digest MUST declare the same
byte length. A future large-site profile may make these limits configurable,
but adapters MUST NOT silently raise or bypass the reviewed defaults.

The v0 filesystem adapter streams directory entries and fails closed when an
existing or staged tree exceeds 200,000 entries, 256 directory levels, or
67,108,864 bytes of accumulated portable-path metadata. A caller may lower,
but cannot raise, these adapter ceilings.

### 3.2 Required: content store

A keyed store from which the runner resolves each file's body.
The store is identified by SHA-256 hash — given a file entry
with `sha256: "abc..."`, the runner looks up `abc...` in the
store and gets the bytes back.

Three content store shapes are supported in v0:

- **`directory` store**: a local directory containing files named from the
  digest's unpadded base64url encoding plus `.bin`. The manifest's canonical
  base64 digest remains an opaque lookup key; the store converts its decoded
  32 bytes to one `[A-Za-z0-9_-]{43}` filename segment, verifies containment,
  and never concatenates raw base64 (which may contain `/`). Lookup is
  `fs.readFile`. Used when
  the runner runs in the same process / box as the emitter
  and the caller wrote the contents to disk.
- **`bundle` store**: one canonical Forme content bundle. The format begins
  with `FORME-CONTENT-BUNDLE-V1\n`, then a big-endian unsigned 32-bit record
  count, followed by strictly digest-sorted records of a raw 32-byte SHA-256,
  a big-endian unsigned 64-bit content length, and those exact content bytes.
  Duplicate, missing, extra, out-of-order, truncated, oversized, or trailing
  data is rejected. The format deliberately has no archive paths, links,
  permissions, or metadata to interpret. Lookup streams one indexed record
  from the identity-bound regular bundle file. Used for cross-machine deploys.
- **`inline` store**: an in-memory `Map<sha256, Uint8Array>`
  populated by the caller.  Used when emitter + runner share
  a process (long-lived dev server, CI worker).

The store interface (TypeScript):

```ts
interface ContentStore {
  /** Resolve a hash to its bytes.  Throws if missing. */
  readonly get: (sha256: string, signal?: AbortSignal) => Promise<Uint8Array>;
  /** Quick "do you have this?" check without reading bytes. */
  readonly has: (sha256: string, signal?: AbortSignal) => Promise<boolean>;
  /** Iterate every hash in the store.  Used for verification. */
  readonly hashes: () => AsyncIterable<string>;
}
```

The core binds one validated manifest and content store into a
`VerifiedContentReader`. The reader parses the manifest once, supports
cancellation even when a store promise does not settle, and returns a trusted
plain `Uint8Array` snapshot only after checking its exact length and SHA-256.
Adapters MUST write that returned snapshot directly; they MUST NOT perform a
second unchecked `ContentStore.get()`. Dry-run preflight resolves each unique
digest once and retains only digest metadata, not the complete site's bytes.

### 3.3 Optional: previous deploy manifest

If supplied via `--previous <path>`, the runner uses it to
compute a **diff plan**: which files are new, changed, or
unchanged compared to the previous deploy.  Unchanged files
are skipped (no write); changed files are atomically replaced;
new files are atomically added; stale files (present in the previous manifest
but absent from the new one) are deleted only as part of successful
complete-set publication and only within the validated ownership and
containment rules in §3.1.1.

## 4. Outputs

The runner produces:

1. **Side effects** on the selected target for a real deployment.
2. **One deploy report JSON** on stdout, or at the explicit `--report` path for
   a real deployment. Dry-run is write-free and therefore always reports to
   stdout.

### 4.1 Deploy report shape

```json
{
  "version": 1,
  "manifestSha256": "<base64>",
  "target": "fs | github-pages | ...",
  "startedAt": "<ISO-8601>",
  "finishedAt": "<ISO-8601>",
  "status": "success | partial | failed | rolled-back",
  "files": {
    "<outputPath>": {
      "action": "create | update | skip | delete",
      "bytesWritten": <int>,
      "elapsedMs": <int>,
      "error": {                // only when action failed
        "code": "WRITE_FAILED",
        "message": "..."
      }
    },
    ...
  },
  "summary": {
    "created": <int>,
    "updated": <int>,
    "skipped": <int>,
    "deleted": <int>,
    "failed": <int>,
    "totalBytesWritten": <int>,
    "totalElapsedMs": <int>
  }
}
```

The deploy report is **byte-deterministic** for the same
inputs + outcomes: sort `files` by `outputPath`; fixed key
order per entry.

## 5. Program contract

### 5.1 CLI

```
forme deploy [OPTIONS] --manifest <path>
```

Required:
- `--manifest <path>` — path to `deploy-manifest.json`.

Required (one of):
- `--content-dir <path>` — `directory` content store rooted here.
- `--content-bundle <path>` — canonical `.forme-bundle` content store.
- `--content-inline-fd <int>` — `inline` store reads JSON
  `{ "<sha>": "<base64>" }` from this regular-file descriptor. Pipes and
  other blocking descriptor types are rejected before reading.

Required:
- `--target <kind>` — `fs` | `github-pages` in headless v0. Later adapters
  extend this enum without weakening the v0 capability boundary.

Required for every target:
- `--target-config <path>` — JSON file with adapter-specific
  configuration. The filesystem shape is exactly `{ "root": "<path>" }`.
  GitHub Pages requires exactly `owner`, `repository`, `ref`,
  `deploymentOwner`, `destination`, and `tokenEnv`; `tokenEnv` MUST be the
  literal `GITHUB_TOKEN`. Configuration never contains a secret value.

Optional:
- `--previous <path>` — previous manifest for diff-mode deploy.
- `--dry-run` — validate everything, preflight the complete content store,
  inspect current target state through an adapter API that exposes no write
  operations, and print the deploy report to stdout with zero local or remote
  writes. `--dry-run` therefore rejects `--report`.
- `--bootstrap-ownership <path>` — identity-bound one-time GitHub Pages
  adoption expectation. It is inspected without writes during dry-run. Once
  the deployment owner exists, retaining this option is a validated no-op;
  normal ownership validation, not stale migration bytes, governs later
  publications.
- `--retry <int>` — bounded GitHub ref-race/transient retry budget from 0
  through 10 (default `3`).
- `--report <path>` — write the deploy report JSON to this
  path instead of stdout after a real publication.

Concurrency, permissive partial publication, and optional read-back flags are
not v0 CLI inputs. Both v0 adapters implement a complete-set atomic publication
boundary and fail closed instead.

### 5.2 Environment variables

The filesystem target reads no environment variables. GitHub Pages publication
reads exactly `GITHUB_TOKEN`. Its GET-only dry-run boundary uses that same token
when it is present (for authenticated API rate limits) and remains anonymous
when it is absent. The fixed target config value prevents selecting an
arbitrary environment variable. No other deploy-specific environment variables
exist in v0.

### 5.3 Exit codes

- `0` — success. Every file in the complete manifest was published atomically
  or the target was already exact.
- `2` — usage, manifest, content-store, configuration, target, or unexpected
  deployment failure. Adapter error codes remain present in the stable
  diagnostic text.
- `130` — cooperative SIGINT or SIGTERM cancellation.

## 6. Target adapter interface

```ts
interface DeployTarget {
  readonly name: string;
  /**
   * Per-file write.  Atomicity contract: `writeFile` MUST
   * either succeed (file is fully written and visible at
   * `outputPath`) or throw, never leave a half-written file.
   * Implementations achieve this with a temp-file + rename,
   * S3 multipart + complete, etc.
   */
  readonly writeFile: (
    outputPath: string,
    content: Uint8Array,
    metadata: { readonly contentType: string; readonly sha256: string; readonly lastmod?: string },
  ) => Promise<void>;
  /**
   * Per-file delete (used in diff mode).  MUST be idempotent
   * — deleting an already-missing file is a no-op, not an
   * error.
   */
  readonly deleteFile: (outputPath: string) => Promise<void>;
  /**
   * Read back a file's SHA-256 (for `--verify-after`).
   * Returning `null` means "target doesn't support read-back"
   * — the runner downgrades to "skip verification" with a
   * warning.
   */
  readonly verifyFile: (outputPath: string) => Promise<string | null>;
  /**
   * Begin a transaction (optional).  If the target supports
   * atomic multi-file commit (e.g. Netlify's deploy API),
   * `begin` returns a transaction handle and `commit` /
   * `rollback` complete or abort the batch.  Targets that
   * don't support this (for example S3) return `null` and the runner falls
   * back to per-object atomicity only. The v0 filesystem adapter implements a
   * complete-tree transaction as required by §3.1.1.
   */
  readonly begin: () => Promise<Transaction | null>;
}

interface Transaction {
  readonly commit:   () => Promise<void>;
  readonly rollback: () => Promise<void>;
}
```

### 6.1 v0 adapters

The v0 spec covers two reference adapters:

- **`FsAdapter`** — publishes to a local directory rooted at
  `--target-config { "root": "<path>" }` through the complete-tree staging and
  swap contract in §3.1.1. A project-contained root uses `storage:write`; an
  explicitly selected root outside project storage requires the sensitive
  `filesystem:user` capability. The adapter exposes the tree swap as a
  transaction so rollback can restore the same-parent backup.
- **`GitHubPagesAdapter`** — prepares and publishes the complete validated
  owned output set beneath one configured prefix of a GitHub Pages source
  branch. It uses GitHub's Git Data API to create immutable blobs, a tree, and
  a commit, then advances the configured ref with `force: false`. The built-in
  v0 REST boundary is fixed to `https://api.github.com`; alternate enterprise
  transports require a separately reviewed host-bound boundary. The single
  ref update is the publication point: readers see either the prior commit or
  the new complete commit, while paths outside this adapter's ownership remain
  unchanged. Capabilities are limited to the exact GitHub API origin plus only
  the selected token variable; shell and subprocess authority are forbidden.

  Each owner has a validated identifier and a reserved manifest at
  `.forme/deployments/<owner>.json`. That manifest records the portable paths
  and exact Git blob identities the owner published in its previous successful
  commit. Before trusting its deletion or reuse authority, the adapter MUST
  compare every recorded identity with the regular-file entries in a bounded
  target-tree snapshot. Missing, linked, non-regular, truncated, or mismatched
  target state fails closed. The adapter may
  delete only previous-manifest paths beneath the same configured destination
  prefix. Missing or malformed ownership state fails closed before the ref
  update when deletion would be required; it never grants authority over an
  unlisted sibling or an unowned exact path. Existing content adoption requires
  a separate explicit migration that binds the expected repository owner,
  repository, source ref, deployment owner, destination, portable path set,
  content digests, and regular Git blob identities. The adapter rereads and
  proves those identities, creates one ownership-manifest-only commit, and
  advances the ref with the same non-forced compare-and-swap and ambiguous
  outcome confirmation as publication. Any mismatch or concurrent change
  fails closed; the normal publish path never infers ownership from destination alone. The
  reserved `.forme` namespace cannot be selected as a destination or appear in
  a user manifest.

  Preparation reads the source ref and its base commit, verifies the prior
  ownership manifest, resolves each new file through `VerifiedContentReader`,
  and creates immutable Git objects. Commit submits one non-forced ref update.
  Before that update, the adapter MUST verify the immutable candidate commit
  through the same complete, bounded target-tree and ownership reads used for
  a future deployment. It MUST reject projected per-owner, owner-count, and
  aggregate ownership state that the next run could not read without
  truncation. Combined destination/output paths remain within the same portable
  path bound as standalone output paths.
  A `409` or `422` caused by a concurrent ref advance discards that candidate,
  rereads the new base, replans ownership-preserving tree changes, and retries
  up to the caller's bounded retry budget. Authentication/authorization
  failures (`401`/`403`), missing repository/ref errors (`404`), validation
  failures unrelated to ref races, and all other permanent errors are never
  retried. Before the publication point, `429`, `502`, `503`, and `504` may
  retry with a server-provided bounded delay. A definite `429` ref-update
  rejection may also retry, but a network or gateway error during the atomic
  ref update is never retried blindly: the adapter rereads the target and
  confirms the candidate ownership state. Cancellation stops new requests
  immediately. Cancellation after the ref update begins is indeterminate
  unless that update has already returned success. Rollback before
  the ref update is object abandonment; after it succeeds, a compensating
  forced ref move is forbidden because it could erase another publisher's
  commit. A failed post-commit confirmation reports an indeterminate outcome
  that callers resolve by reading the ref and ownership manifest. The reference
  implementation performs that confirmation itself after a network or gateway
  failure and returns an explicit `INDETERMINATE` error if the
  published ownership state still cannot be proved.

  The REST boundary constructs large candidate trees incrementally. Each
  `POST /git/trees` contains at most 100 entries and 64 KiB of UTF-8 JSON,
  including its base-tree envelope. The first request inherits the observed
  base tree; each subsequent request inherits the preceding returned tree.
  Entry order, regular-file modes, blob identities and explicit null-SHA
  deletions are preserved. An entry that cannot fit alone is rejected before
  any tree request. Empty input retains the single empty-tree request behavior.
  Intermediate trees are immutable, unpublished objects: only the final tree
  is committed, verified and published through the existing single non-forced
  ref update. Failure or cancellation abandons intermediate objects. Batching
  does not classify arbitrary 422 responses as transient or weaken the
  ownership, candidate verification or concurrent-publisher checks above.

Future v1+ adapters: S3, Netlify, Cloudflare Pages, and Vercel. Their
per-object versus transactional guarantees remain governed by the generic
adapter contract below but do not block the repository's headless v0 target.

The concrete filesystem package exposes the complete-tree boundary directly:

```ts
interface FilesystemPublication {
  readonly state: "prepared" | "committed" | "finalized" | "rolled-back";
  readonly changed: boolean;
  readonly commit: () => Promise<void>;
  readonly finalize: () => Promise<void>;
  readonly rollback: () => Promise<void>;
}

prepareFilesystemPublication(options): Promise<FilesystemPublication>;
publishFilesystemSite(options): Promise<{
  readonly status: "published" | "unchanged";
  readonly fileCount: number;
  readonly totalSizeBytes: number;
}>;
```

Preparation validates the manifest before target access, returns without a
write for an exact regular unlinked tree, and otherwise holds an exclusive
per-root lock until finalize or rollback. The host must obtain project-storage
or explicit external-filesystem authority before passing the selected root.

## 7. Atomicity guarantees

### 7.1 Per object (always)

Every adapter MUST guarantee that for any single `outputPath`,
the file is either fully written or unchanged.  A half-written
file (truncated, partially overwritten, mid-PUT) MUST NOT be
observable.

### 7.2 Transactional publication

When `target.begin()` returns a transaction, the runner uses
it: all `writeFile` calls happen on the transaction; on success
`commit()`. The `FsAdapter` MUST always return a transaction and implement it
with the exclusive complete-tree staging, same-parent swap, backup, and restore
contract in §3.1.1. Netlify's draft deploy supplies the corresponding remote
transaction. Either the complete named-output set is published or the previous
set remains available.

A remote adapter with no bundle transaction, such as S3, guarantees only
per-object atomic PUT/DELETE. It MUST NOT emulate filesystem rename semantics or
claim whole-deploy atomicity. It uploads new/changed objects first, verifies
them, then deletes previous-only owned keys. A mid-operation failure can leave a
mixed remote set; the report marks every completed operation and a retry is the
recovery path. Such an adapter is unsuitable when the caller requires atomic
whole-site publication.

### 7.3 Rollback

After `begin()` succeeds, every write, verification, commit, timeout,
cancellation, or adapter failure MUST attempt `rollback()`. A rollback failure
is appended to the report but never replaces the primary failure or changes a
failed/cancelled result into success. The filesystem adapter restores its
same-parent backup before reporting rollback success.

An adapter that returned `null` from `begin()` has no automatic whole-deploy
rollback. Partial remote state is reported explicitly and the operator retries
or repairs it; the runner must not imply that per-object atomicity provides a
transaction.

## 8. Idempotency

The runner is idempotent in two senses:

1. **Re-running with the same manifest + same content store +
   same target** produces no writes (every file's SHA-256
   matches; everything is skipped).
2. **Re-running after a partial deploy** completes the deploy
   — already-written files are detected via target-side
   `verifyFile` (when supported) or via the previous-manifest
   diff and skipped.

The diff mode (`--previous`) makes (2) cheap: the runner only
considers files that differ between previous and new manifest.

## 9. Dry-run mode

`--dry-run` performs every step EXCEPT the actual `writeFile` /
`deleteFile` calls:

- Parse + validate the manifest.
- Resolve every unique content digest from the store with bounded retention
  (catches missing, size-mismatched, and hash-mismatched content errors).
- Compute the diff plan.
- Inspect the configured target through a target-specific read-only boundary.
  Filesystem inspection takes no lock and creates no staging path. GitHub
  inspection exposes only GET operations and creates no Git object or ref
  update. Bootstrap dry-run verifies the same bound expectation without
  creating its ownership commit.
- Produce a deploy report with `action` set as if the writes
  had happened, but `bytesWritten` set to `0` and `elapsedMs`
  set to `0` for the unwritten files.

Dry-run output is byte-identical to a real deploy report
(modulo `bytesWritten` and `elapsedMs`) so CI can diff the
plan.

## 10. Concurrency

The v0 runner processes files in stable `outputPath` order through a bounded,
sequential pipeline. A configurable worker pool is deferred to v1; v0 exposes
no concurrency flag. This keeps memory and target pressure bounded while the
transactional adapters establish their atomic publication contract.

## 11. Error reporting

### 11.1 stderr (human)

One line per file action:

```
[1/7] write   index.html (10.2KB) ... ok    (123ms)
[2/7] write   about/index.html (8.4KB) ... ok    (98ms)
[3/7] write   feed.xml (28B) ... ok    (45ms)
[4/7] write   favicon.ico (1.1KB) ... FAILED  (S3 403 Forbidden)
...
SUMMARY: 6 ok, 1 failed, 0 skipped — partial deploy.
Report written to: ./deploy-report.json
```

Colour codes (when stderr is a tty AND `FORME_DEPLOY_NO_COLOR`
is unset): green for ok, yellow for skip, red for failed.

### 11.2 stdout (machine)

The deploy report JSON (§4.1).  Pipeable into `jq`, diffable
between runs, attachable to a CI artifact.

### 11.3 Error taxonomy

Every per-file error in the report has a `code` field:

- `CONTENT_MISSING` — content store didn't have the hash.
- `CONTENT_READ_ERROR` — the store failed or returned a non-byte value.
- `CONTENT_SIZE_MISMATCH` — stored bytes did not match the manifest length.
- `CONTENT_HASH_MISMATCH` — stored bytes did not match the manifest SHA-256.
- `CONTENT_ABORTED` — cancellation interrupted content lookup or verification.
- `WRITE_FAILED` — adapter `writeFile` threw.
- `WRITE_TIMEOUT` — per-file timeout exceeded.
- `VERIFY_MISMATCH` — `--verify-after` read back wrong digest.
- `PERMISSION_DENIED` — adapter rejected with 403 / EACCES.
- `RATE_LIMITED` — adapter rejected with 429 and retries
  exhausted.
- `NETWORK_ERROR` — TCP-level / DNS failure.
- `UNKNOWN` — anything not in the above.

Error codes are stable for tooling: a CI job can grep `jq
'.files[] | select(.error.code == "WRITE_FAILED")'` to find
all write failures. `CONTENT_ABORTED` maps to the deploy's cancelled failure
path: after `begin()` it triggers rollback under §7.3; before `begin()` it
terminates without opening a transaction.

The filesystem transaction boundary additionally exposes stable adapter codes:

- `ROOT_UNSAFE` / `TARGET_UNSAFE` — the configured root or an existing entry
  is linked, non-regular, multiply linked, escaping, or otherwise outside the
  complete-tree contract.
- `TARGET_BUSY` — another cooperative publication owns the root lock.
- `STAGING_FAILED` / `STAGING_UNSAFE` — the private sibling tree could not be
  materialized or did not exactly match the manifest after staging.
- `COMMIT_FAILED` / `ROLLBACK_FAILED` — the atomic swap or restoration failed;
  rollback failure takes precedence so operators know recovery is required.
- `CLEANUP_FAILED` — publication committed, but irreversible backup or lock
  cleanup did not complete.
- `ABORTED` — cancellation was observed at the filesystem transaction layer.
- `INVALID_STATE` — a transaction operation was requested outside its
  documented lifecycle.

## 12. Content addressing

The runner identifies content by SHA-256 (as produced by the
emitters).  Two implications:

1. **Cache friendliness.**  Content-addressed identification
   means the target can sit behind a content-addressed cache
   (S3 If-Match, HTTP ETag) and skip writes when the bytes
   haven't changed.
2. **Optional content-hashed output paths.**  If the manifest
   uses content-hashed paths (e.g. `main.abc123.css`),
   long-lived caching is safe.  This is opt-in per file (the
   manifest emitter doesn't do it by default; v1+ may add as
   an option).  The runner doesn't care either way — it
   writes only a path that passed the portable-path, collision, ownership, and
   adapter-containment contract in §3.1.1.

## 13. Capability requirements

The runner runs at capability level:

- **`storage:read` / `storage:write`** — for content stores and deploy roots
  contained by the project storage boundary.
- **`filesystem:user`** — sensitive authority required only when the user
  explicitly selects a deploy root or content store outside project storage;
  adapters must still enforce their configured-root containment.
- **`network:<host>`** — one entry for each exact remote endpoint selected by
  target configuration; unrestricted `network:*` is not a v0 default.
- **`env:GITHUB_TOKEN`** — the only v0 hosted-adapter credential variable.
  Configuration cannot select an arbitrary environment name; bare or wildcard
  environment access is not permitted.
- **NEVER** `shell`, `subprocess`, or unrelated env reads.

Each adapter declares its own `required_capabilities.json`
shape, scoped to its needs.  The top-level runner program's
manifest aggregates them based on which adapter is selected.

## 14. Determinism and reproducibility

- Given the same `(manifest, content store, target state)`, the
  v0 runner produces the same deploy report. v0 reports use the Unix epoch for
  `startedAt` and zero `elapsedMs`; a future version may add opt-in wall-clock
  timing without weakening the deterministic default.
- The diff plan is byte-identical between runs.
- The file write order and recorded action order are stable and sorted by
  `outputPath`.

## 15. Out of scope for v0

- Streaming uploads for very large files (>100MB).  v0 buffers
  the whole file in memory.
- CDN cache purge directives.
- Per-file caching headers (Cache-Control, Expires) beyond
  what `contentType` implies.
- Multi-region atomic deploys.
- Schedule-windowed deploys (deploy only between 2 and 4 AM
  UTC, etc).
- Hot reload / live-update (this is a one-shot deploy).
- Dev-server mode (separate program, separate spec).

## 16. Open questions (for v1)

- **Resumable uploads** for the bundle content store (currently
  the runner streams the whole archive; a crash mid-deploy
  re-streams from the start).
- **Per-target verification** beyond SHA-256 (e.g., HTTP HEAD
  the final URL and assert `200` for HTML pages).
- **Soft-delete** mode where Phase 3 deletions go to a
  trash/archive subtree instead of permanent deletion.
- **Manifest-of-manifests** for multi-site deploys (deploy
  several sites in one transaction).

## 17. Delivery sequence

1. `forme-deploy-runner-core` package — TypeScript, all logic
   except adapter implementations.  Capabilities: `[]` (pure
   transform: takes a manifest + content store handles + an
   adapter handle, returns a deploy plan).
2. `forme-deploy-runner-fs-adapter` package — `FsAdapter`.
   Capabilities: `storage:write` for a project root, or the explicitly approved
   `filesystem:user` boundary for a user-selected external root. The adapter
   receives its filesystem as a required, explicitly injected `FilesystemPort`
   (`filesystem` option; no default backend, no `node:fs` import in the
   library). The node-backed port is the separate `./node` subpath wired by the
   application (`forme-cli`). The port is a hand-written interim bridge shaped
   after the D21 fs actions; replace it with the D21a generated fs capability
   when available.
3. `forme-deploy-runner-github-pages-adapter` package — the first hosted
   adapter. Capabilities: exact GitHub endpoint and one explicitly selected
   token variable; no shell or subprocess authority.
4. `forme-deploy` program — CLI binary composing the above.
   Capabilities: union of selected adapter + content store.

Each ships as its own PR, each independently testable in
isolation (the core uses a mock adapter for ~95% of test
coverage).
