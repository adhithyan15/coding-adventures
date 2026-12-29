# @coding-adventures/forme-emit-site-fs

The asset-aware static-site emitter for Forme. It joins rendered pages with
loaded `Asset` IR, replaces renderer-owned `forme-asset:<logical-id>`
placeholders, and writes one complete `DeployArtifact` to disk.

Interactive pages additionally carry exact `IslandId` to script-asset pairs.
The emitter verifies those pairs, fingerprints only referenced script assets,
adds one external `type="module"` tag per distinct asset immediately before `</body>`, and copies the
same ordered IDs into each deploy route. A page with no islands receives no
script tag, loader shell, or unused script asset.

## Stage contract

```ts
emitSiteFs.consumes   // streamOf(Kinds.RenderedPage)
emitSiteFs.inputPorts // { assets: streamOf(Kinds.Asset) }
emitSiteFs.produces   // Kinds.DeployArtifact
emitSiteFs.capabilities // ["filesystem:write"]
```

The default page stream and named asset stream remain live, bounded inputs and
the emitter runs exactly once. It drains both sibling streams concurrently,
snapshots at most 65,536 pages, and only then performs the asset-dependent page
rewrite. This avoids circular backpressure when both branches share an
upstream source while preserving the resolver/loader split without
frontmatter, event-bus, or hidden-filesystem side channels.
Before retaining a page, the collector enforces a 16 MiB per-page and 256 MiB
aggregate UTF-8 content budget plus 1,048,576 aggregate asset/island/module uses.
Island-module package names retain the FM05 214-character ceiling at this sink.

## Output policy

- `outDir` is required.
- `assetDir` defaults to `assets` and must be a normalized portable relative
  path.
- `publicPathPrefix` defaults to empty. A GitHub Pages project site can set it
  to `/coding-adventures`; each URL segment is encoded before emission.
- An asset at `images/cat.png` is emitted as
  `assets/cat.<full-sha256>.png` and referenced as
  `/assets/cat.<full-sha256>.png` (or beneath `publicPathPrefix`).
- Query strings and fragments follow the placeholder and therefore survive
  substitution unchanged.
- `manifest.assets` records each logical ID, artifact path, MIME type, and
  complete SHA-256 digest.
- `manifest.buildId` covers the hashes of every rewritten page and asset file.
- Script assets require a JavaScript MIME type and are emitted only when named
  by a page's exact `islandModules` list. The emitter recomputes and verifies
  each reviewed SHA-256 binding before producing a module tag. Other asset
  roles preserve the existing complete-stream behavior.

The stage copies asset bytes defensively, sorts output paths before writing,
and rejects duplicate identities, exact or portable-filesystem-conflicting
output paths, route traversal,
missing `meta.sourcePath`, inconsistent byte lengths, missing assets, and
undeclared placeholders. Validation finishes before the first write except for
cancellation, which is checked throughout collection and materialization.
Page asset/island/module lists are descriptor-snapshotted with explicit count
bounds so later producer mutation cannot alter the deploy manifest. Aggregate
content and usage budgets are checked before those defensive copies.

`filesystem:write` follows the same adapter exception as `forme-emit-fs`: the
stage declares the capability (in `required_capabilities.json`, as the Spec 13
`fs` pairs plus `rand:read`) and directly materializes through
`node:fs/promises` until FM02 supplies host filesystem adapters.

The emitter implements `Stage.replay` because its `DeployArtifact.files` map
fully describes the static tree. A validated cross-process checkpoint can
therefore restore a deleted `outDir` without rerunning page or asset producers.
Replay sorts paths, checks cancellation, requires byte payloads and a
`dist-tree` variant, and reapplies the same portable relative-path containment
rules used during normal emission. Existing directory and file symlinks are
rejected, canonical parents stay beneath the real output root, and exclusive
same-directory temporary files are renamed into place so hard links are not
followed. Any replay failure makes the orchestrator run the stage normally.

## Verification

```sh
npm run build
npm test
npm run test:coverage
```

Tests include a real orchestrator pipeline with explicit default and `assets`
wires, a 256-page shared-source regression for bounded sibling-stream
backpressure, a fresh-process persistent-cache replay after deleting the output tree,
real temporary-directory writes, deterministic fingerprint and manifest
checks, suffix preservation, and failure-path coverage.
