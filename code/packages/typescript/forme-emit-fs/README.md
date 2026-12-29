# @coding-adventures/forme-emit-fs

Forme emit stage: `Stream<RenderedPage>` → `DeployArtifact`. Writes
each rendered page to disk under a configured `outDir` and emits a
single `DeployArtifact` summarising the result.

This is the compatibility page-only sink retained for simple and collection
pipelines. Asset- and island-aware product routes use `forme-emit-site-fs`.
The bytes this stage writes are the bytes its deploy job ships.

## Stage shape

```ts
import emit from "@coding-adventures/forme-emit-fs";

emit.consumes      // streamOf(Kinds.RenderedPage)
emit.produces      // Kinds.DeployArtifact
emit.capabilities  // ["filesystem:write"]
emit.configSchema  // { type: "object", required: ["outDir"], properties: { outDir: { type: "string" } } }
```

## What it does

For each `RenderedPage` arriving on the stream:

1. Map `route` → on-disk path under `outDir` (see *Safety* below).
2. `mkdir -p` the parent directory.
3. Write `page.html` as UTF-8 bytes via `node:fs/promises.writeFile`.
4. Stash `{ path, bytes }` for the manifest.

After the stream finishes:

5. Emit a single `DeployArtifact`:
   - `variant: { kind: "dist-tree" }` (a static-files tree)
   - `files: Record<routePath, Uint8Array>` (POSIX-separator keys)
   - `manifest.routes: DeployRoute[]` (one per emitted page,
     `target: { kind: "file", path: <route-path> }`, `islands: []`,
     `css: []`)
   - `manifest.assets: []`
   - `manifest.buildTime: ISO timestamp from ctx.time.nowIso()`
   - `manifest.buildId: blake2b over { route → sha256 }`

The stage also implements `replay(artifact, config, ctx)`. On an unchanged
incremental build, the orchestrator validates the cached artifact revision and
the emitter rewrites every recorded byte beneath `outDir` without rerunning
upstream transforms. Replay rejects non-`dist-tree` artifacts, malformed bytes,
and non-portable or escaping paths before they can write outside the output
root.

## Safety

`routeToOutPath` (in `path-utils.ts`) refuses to write outside
`outDir`:

- Empty routes throw.
- Bare `"/"` throws (no filename component).
- Routes with multiple leading slashes (`"//etc/passwd"`) throw.
- Routes whose resolved path falls outside `resolve(outDir) + sep`
  throw (catches `..` traversal, even when interleaved with normal
  segments — `/blog/../../escape.html`).
- Existing symbolic links in output path components or at the final file are
  rejected. Canonical parent paths must remain beneath the real output root.
- Files are written to exclusive same-directory temporary files and renamed
  into place, so existing hard links are replaced rather than modified.

These checks are pure path math — they run **before** any file open,
so a malicious route never reaches the kernel.

## Direct filesystem boundary

Emit stages have the same chicken-and-egg problem as
`forme-source-fs`: `ctx.filesystem` is the orchestrator-provided
`FilesystemApi`, but for `forme-emit-fs` to *write* disk *something*
has to be the implementation.

This first-party stage resolves it the same way the source stage does:

- Declare the Spec 13 pairs (`fs:read`, `fs:create`, `fs:write`,
  `fs:delete`, `rand:read`) in `required_capabilities.json`, and
  `"filesystem:write"` in the stage's `capabilities` array, so the audit
  layers see correct intent.
- Write via `node:fs/promises` directly (the runtime path).

FM02's capability-backed APIs now mediate installed third-party plugins. This
first-party sink remains one of the filesystem implementations rather than a
consumer of ambient plugin authority, as documented in
`required_capabilities.json` and the source header.

## Reproducible builds

`buildTime` comes from `ctx.time.nowIso()` rather than
`new Date()`, so a pipeline run under `frozenClock` produces a
deterministic timestamp (FM03 §8 reproducible-build mode).

`buildId` deliberately hashes only the file → sha256 map, NOT
`outDir`. The same site deployed to two different directories is the
same build — the build identity is what's in the artifact, not where
it lives. The canonical-JSON serialiser sorts keys, so stream-arrival
order doesn't affect the hash either.

## Compatibility contract

- **`manifest.assets` is always `[]`** — asset-bearing pipelines use
  `forme-emit-site-fs` instead.
- **`DeployRoute.islands` / `DeployRoute.css` are always `[]`** —
  this compatibility emitter keeps theme CSS inline and emits no island
  metadata. `forme-emit-site-fs` carries the implemented FM04/FM05 product
  paths.
- **`DeployRoute.target` is always `{ kind: "file", path }`** — no
  handler-typed routes for the static blog.

## Config

```ts
interface EmitFsConfig {
  outDir: string;   // REQUIRED — no default; an unset outDir is a bug
}
```

## Dependencies

- `@coding-adventures/forme-types` — `Kinds`, `streamOf`,
  `RenderedPage`, `DeployArtifact`, `DeployRoute`, `DeployManifest`.
- `@coding-adventures/forme-stage` — `defineStage`, `StageContext`.
- `@coding-adventures/forme-identity` — `computeRevisionId` for the
  blake2b build-id.
- `node:fs/promises`, `node:path`, `node:crypto` — the runtime path
  (see *Capability discipline* above).

## Tests

```
npm test
```

Coverage target 90%+ line. Tests run against real `os.tmpdir()`
with cleanup; the build-id reproducibility test exercises the
across-runs invariant.
