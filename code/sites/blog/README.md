# Coding Adventures Blog

The end-to-end demo of the [Forme](../../specs/FM00-forme-vision.md) universal
authoring pipeline. Markdown lives in `data/`; a complete static blog lands in
`dist/blog/` and is deployed to
[adhithyan15.github.io/coding-adventures/blog/](https://adhithyan15.github.io/coding-adventures/blog/)
by `.github/workflows/deploy-blog.yml`.

### Why the route says `/blog/...` but the URL says `/coding-adventures/blog/...`

This repo is a GitHub Pages **project** page. Project pages are served
from `https://<user>.github.io/<repo>/`, so the `coding-adventures/`
segment of the live URL comes from the repo name (project-page prefix),
not from the content route. The route template (`/blog/{slug}.html`),
artifact paths, and publish destination (`gh-pages:blog/`) stay clean of
that prefix. Public links compose it separately: `siteUrl` handles canonical
metadata, feeds, and the sitemap, while `publicPathPrefix` handles emitted
asset URLs. If the repo ever gets a custom domain or moves to a user/org page,
only those deployment settings change; the routes and destination do not.

## Pipeline

```
forme-source-fs           Void                → Stream<ContentSource>
forme-parse-markdown      ContentSource       → ContentNode
blog-attach-interactivity Stream<ContentNode> → Stream<ContentNode>
forme-resolve-asset-refs  Stream<ContentNode> → Stream<ContentNode>
forme-router              Stream<ContentNode> → Stream<ContentNode>
                         ├→ forme-render-static ───────────┐
                         ├→ forme-render-terminal → package-terminal (`terminal`)
                         ├→ forme-load-assets-fs ──────────┴→ forme-emit-site-fs (`articles`)
                         └→ forme-collect-chronological
                              → blog-surface → forme-emit-fs (`surface`)
```

`forme-router` is the single owner of URL policy. The orchestrator
materializes its routed-node stream once and fans it out: the article renderer
uses each canonical route, while the chronological collector feeds an aggregate
surface stage built from the existing Forme index, RSS, Atom, sitemap, metadata,
and feed-discovery generators. Two filesystem deploy sinks write disjoint route
sets to the same `dist/` tree. A third capability-free sink packages those
same routed articles as ANSI plus canonical degradation evidence, proving the
backend attach point without acquiring filesystem authority.

## Local build

```bash
cd code/sites/blog
npm run build:clean
```

That one command uses Forme's shared local-dependency bootstrap, then runs
`forme clean` and `forme build` with no site-specific orchestrator wrapper. It
wipes and repopulates the containment-checked `.forme/cache`; subsequent builds
reuse safe pure-stage entries across separate CLI processes. The build
writes article pages plus `index.html`, `rss.xml`, `atom.xml`,
and `sitemap.xml` under `dist/blog/`. Subsequent builds can use `npm run build`;
run `npm run check` to validate the config and typed DAG without invoking
stages, and run `npm test` to exercise the collection-derived surface. The
post-build verifier checks the exact surface, fingerprinted asset bytes,
rewritten project-page URL, and absence of unresolved Forme placeholders. HTML
files carry matched rules from the
reusable classless Style IR theme compiled through the AOT slicer and inlined
in `<style>` — including light/dark preferences. Static articles remain at
zero JavaScript; the one enhanced article receives only its selected module.
Local post images are emitted under `dist/blog/assets/` with complete content
hashes, making changed bytes produce a new cache-safe URL while unchanged bytes
keep the same URL.

The `Hello, Forme` article is the live FM05 progressive-enhancement proof. Its
complete pipeline list is useful without JavaScript. A site-owned pure stage
attaches one reviewed script asset only to that source, and the render config
binds the declared package/export pair to the asset's exact identity and
SHA-256 bytes with explicit executable-output authority. The emitter includes
the fingerprinted module and `pipeline-step-explorer` island ID only on that
route; the other article pages contain no script tags or island IDs.

The test suite also runs a clean and an unchanged second-process build in
reproducible mode. It requires identical build IDs, canonical output reports,
and file hashes; verifies that the source, pure transforms, and replay-capable
emitters skip safely; and keeps ambient asset readers conservative.

`npm run benchmark:release` supplies the FM-B069 release-scale gate. It derives
a disposable configuration from the live thirteen-stage DAG, generates exactly
1,000 bounded Markdown pages under `.forme/`, runs a clean build, edits one
page, and runs an incremental build against the persistent cache. The report at
`dist/.forme-release-benchmark.json` records both same-run elapsed times while
the pass/fail contract uses portable work evidence: both HTML and terminal
backends retain 1,000 routes, the clean parser handles all 1,000 pages, and the
incremental parser reuses 999 entries while rebuilding one. No absolute
millisecond threshold mistakes hosted-runner load for a Forme regression.
Each CLI phase has a three-minute liveness deadline and forced child
retirement. The disposable source/cache/output tree lives in a freshly created
private project-temporary directory and is removed in `finally` on both success and failure;
the retained summary is replaced atomically without following a target symlink.

`npm run quality:release` owns the cross-site FM-B070 release gate. After both
live sites have been built, it serves only their generated directories on an
ephemeral loopback port and audits the landing page, blog index, and `Hello,
Forme` article with Lighthouse 13.5.0 and a reviewed Chrome binary. Every route
uses three fresh browser samples and must retain a median score of at least
0.95 for desktop performance; every sample must retain exactly 1.00 for
accessibility and stay within the resource budgets. Explicit total, image, and
script transfer budgets keep the
static routes at zero JavaScript while bounding the enhanced article's one
module. A resource- and navigation-disabled DOM pass separately proves useful
navigation, content, and all thirteen fallback steps before Chrome runs. The
browser is sandboxed, proxied back to the loopback artifact server, constrained
by a restrictive response policy, and required to report the exact requested
and final route. CI pins Node 22.23.2 and Chrome for Testing 154.0.8037.92,
binds Windows version evidence to the pinned setup action's PE-file metadata
output because the Windows GUI binary does not implement a terminating
`--version` query, content-authenticates that exact build's SUID helper before
making its
root-owned copy mode 4755 so Ubuntu's AppArmor user-namespace restriction does
not require disabling Chrome's sandbox, uses the frozen local bootstrap to
enforce every reviewed npm lock without dependency lifecycle scripts before
explicitly building packages and products, and retains only the bounded
`dist/.forme-web-quality.json` summary with three performance samples and the
conservative median/minimum/maximum aggregate; browser phases have finite
deadlines and fresh processes. A failed Chrome launch reports at most 1,024 printable
characters from a bounded, no-follow read of its startup log so hosted-runner
failures remain diagnosable without retaining raw browser traces. The required
CI gate waits for this lane.

`npm run quality:products` runs the same harness (same sample count, budgets
policy, loopback server and Content-Security-Policy) against the Forme products
site instead: the catalog and the Kiln page, mounted at
`/coding-adventures/products/` from `../products/dist/products`. Build that
site first (`cd ../products && npm run build:clean`). Its targets live in
`products-quality-targets.ts`, its summary goes to
`dist/.forme-products-web-quality.json`, and it is not part of the release
attestation. It runs in `.github/workflows/deploy-products.yml`.

FM-B072 composes that browser contract with the 1,000-page benchmark, API-v2
map, landing-page build, and desktop authoring product on Linux, macOS, and
Windows. Each host publishes only a bounded digest attestation; the final CI
job accepts exactly those three attestations for one commit before publishing
the technical verdict. The evidence records that a separately authenticated
exact-head security review remains mandatory without letting repository data
self-assert that approval.

The installed `forme` launcher registers `tsx` for TypeScript-first packages;
the site uses `tsx` directly only for its post-build verifier and unit tests.

For live preview, run `npm run bootstrap` once and then `npm run dev`. The
preview server serves both deploy outputs as one in-memory site at
`http://127.0.0.1:3000`, accepts the production `/coding-adventures/` URL
prefix locally, reloads browsers after successful rebuilds, and preserves the
last good blog when an edit produces a build error.

## Every-page responsive audit (PF02a)

`npm run quality:responsive` is the route-complete mobile geometry gate: every
`*.html` in the built artifact is loaded in Chrome (JavaScript disabled) in
light/dark portrait and landscape contexts. Portrait viewports are 320x800,
360x800, 390x844, 768x1024 and 1280x1600; landscape viewports are 568x320,
640x360, 844x390, 1024x768 and 1280x800. The browser's actual theme and
orientation media queries are checked for each evidence cell. Pages are measured for
page overflow, uncontained or clipped content, inaccessible scroll regions,
text rendered under 12 px, disabled zoom, missing stylesheets and distorted
images. The verdict is `PASS`, `FAIL` or `INCOMPLETE`; a page, manifest entry or
state that was not checked can never produce `PASS`. The JSON report is schema
`pf02a-responsive-report/2`; findings and route coverage retain their context
and full viewport dimensions. Text zoom, reflow, keyboard/touch operation,
print, forced colors and script-enabled interactions remain `NOT_RUN`, so this
is not a full PF02 claim.

```
export CHROME_PATH=/abs/path/to/chrome
npm run quality:responsive -- --out /tmp/report.json =../products/dist
# <dest>=<dir> publishes <dir> at /coding-adventures/<dest>/; "=<dir>" is the site root.
# The Forme deploy manifest next to the dist directory (../.forme/deploy-input/) is
# reconciled automatically; --manifest <dest>=<path> names another,
# --allow-missing-manifest accepts its absence.
```

The browser is given no network: only files from the named directories are
served, every other request is aborted and reported. `responsive-audit-core.ts`
is pure and unit-tested; `fixtures/responsive/` holds the negative controls that
`responsive-audit.fixtures.test.ts` runs through the real audit (set `CHROME_PATH`
or they are reported as skipped). Design and CI wiring:
[PF02a](../../specs/PF02a-responsive-geometry-gate.md).

## Layout

- `data/` — Markdown posts. Frontmatter is `key: value` only (the v0
  parser is grammar-restricted; see
  `code/packages/typescript/forme-parse-markdown/README.md`).
- `forme.config.ts` — `PipelineConfig` literal wiring thirteen named stage
  instances, including routed content/asset fan-out, named asset fan-in, and
  three deploy outputs.
- `release-benchmark.config.ts` / `release-benchmark.ts` — disposable
  1,000-page clean/single-edit incremental release-scale evidence derived from
  the exact live DAG.
- `web-quality.ts` / `release-web-quality.ts` — pure score, resource,
  fallback, containment, and evidence contracts plus the bounded browser
  runner shared by both live sites.
- `interactivity-stage.ts` — the narrow product authority boundary that
  attaches the reviewed pipeline-step module identity and source to the one
  article allowed to use it.
- `pipeline-steps.test.ts` — DOM-level acceptance for the shipped browser
  module's fallback preservation, opt-in focus controls, restoration,
  idempotency, and fail-closed structure checks.
- `surface-stage.ts` — collection adapter that composes the reusable Forme
  index/feed/sitemap/head generators into deployable pages.
- `verify.ts` — site-specific filesystem acceptance checks that run after the
  general `forme build` command.
- `forme-local-bootstrap` from `@coding-adventures/forme-cli` discovers and
  installs the local `file:` dependency graph in dependency order. Local builds
  and pull-request CI share that implementation.
- `BUILD` / `BUILD_windows` — monorepo build-tool entry points. They install
  the same dependency graph, run the pipeline, and verify `dist/blog/` is
  produced without unresolved asset placeholders.
- `dist/` — build output (git-ignored).

## Adding a post

1. Drop `YYYY-MM-DD-<slug>.md` in `data/` with frontmatter:
   ```
   ---
   title: My post title
   date: 2026-05-15
   excerpt: One-line summary.
   ---

   # My post title

   …body in GFM…
   ```
2. Register the new Markdown path and its persisted-identity sidecar in the
   TypeScript `package_exact_inputs` rule for `code/sites/blog` in
   `code/specs/fixtures/build-tool-v1/language-source-input-registry.json`.
3. Regenerate the checked build-tool registry projections.
4. Re-run `npm run build`.
5. Open `dist/blog/<slug>.html`.

The slug is derived from the filename (strip `.md`, lowercase,
replace whitespace/`_` with `-`). To override, set `slug:` in
frontmatter.

## Deploy

`.github/workflows/deploy-blog.yml` runs `npm run build:clean` for relevant pull
requests and for every push to `main` that touches this directory or a runtime
dependency. Main-branch builds then publish `dist/blog/` and `dist/terminal/`
to the `gh-pages` branch under `blog/` and `terminal/`.

The build job is read-only and uploads the Forme deploy input as an artifact.
The job that can write to the repository runs no npm: it publishes the artifact
with `code/scripts/deploy_forme_pages.py`, which may only touch those two
directories. `npm run deploy` still works for a manual publish, but CI does not
use it. A new top-level output directory needs a matching `--allow` in the
workflow.

Each publish also records the workflow file and run number in
`.forme/publish-order/blog.json` on `gh-pages`, so that a re-run of an older
run is skipped with a warning instead of rolling the site back:

- Every run therefore commits to `gh-pages` and triggers a Pages build.
- To roll the site back, revert on `main`.
- Re-runs of runs created before the publisher was introduced use the old
  workflow, which has no such guard.
- After renaming the workflow file, or renaming or transferring the repository,
  delete that record on `gh-pages`; until then the deploy fails.

The live URL is
[adhithyan15.github.io/coding-adventures/blog/](https://adhithyan15.github.io/coding-adventures/blog/).

## What's missing (intentional v0 scope)

- Theme rules are sliced per article; the generated aggregate index retains
  the full theme conservatively because its trusted HTML bypasses Document AST
  matching.
- Aggregate artifacts carry deterministic revision-aware provenance for every
  collection contributor; empty collections have a stable empty provenance
  set and never need a fabricated single-source identity.

These are tracked in the
[Forme completion roadmap](../../specs/FM00-forme-completion-roadmap.md).
