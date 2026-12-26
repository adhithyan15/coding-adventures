# Coding Adventures landing page

The repository root is a seven-stage Forme site, not a hand-maintained output
file. Its declarative content lives in `data/index.landing`; `parse-landing.ts`
validates that source into Content IR, and `forme.config.ts` wires asset
identity, routing, rendering, loading, fingerprinting, and emission into one
typed DAG.

```text
forme-source-fs → site-landing-parse → forme-resolve-asset-refs-fs → forme-router
                                                             ├→ site-landing-render ─┐
                                                             └→ forme-load-assets-fs ┴→ forme-emit-site-fs
```

## Build

```bash
cd code/sites/landing-page
npm run build:clean
```

The clean build uses the shared Forme local-dependency bootstrap, then drives
`forme clean` and `forme build` with no site-specific orchestrator wrapper. It
removes and repopulates the containment-checked `.forme/cache`; subsequent
builds reuse safe pure-stage entries across separate CLI processes. The build
validates the content model, compiles the portable typography/color layer
through Style IR and the AOT slicer, inlines the browser-specific layout layer,
fingerprints the social image, rewrites its metadata URL for the GitHub Pages
project prefix, and writes `dist/index.html` plus `dist/assets/`.

Run `npm test` for the content-schema and renderer contracts, or `npm run check`
to validate the imported config and typed DAG without invoking any stage.
The test suite also runs a clean and an unchanged second-process build in
reproducible mode. It requires identical build IDs, canonical output reports,
and file hashes; verifies safe source, pure-transform, and emitter reuse; and
confirms that the stylesheet and asset readers rerun conservatively.

The blog package owns the cross-site `npm run quality:release` command used by
CI after both live sites build. It audits this generated landing page at its
real `/coding-adventures/` project-page route with exact Lighthouse/Chrome
pins, a 0.95 desktop performance floor, a 1.00 accessibility requirement,
explicit transfer budgets, and a separate no-JavaScript fallback check. The
required CI gate waits for that browser lane and retains its bounded JSON
summary with the blog artifacts.

The FM-B072 supported-platform gate rebuilds this product through its checked-in
platform front on Linux, macOS, and Windows, then composes its browser evidence
with the blog benchmark, API-v2 map, desktop product, and exact reviewed source
contract. The aggregate verdict rejects missing or mixed-host evidence and
records, but cannot self-assert, the mandatory external exact-head security
review policy.

For live preview, run `npm run bootstrap` once and then `npm run dev`. Forme
serves the successful in-memory artifact at `http://127.0.0.1:3000`, rebuilds
after coalesced authored-file changes, reloads connected browsers, and keeps
the last good page visible if a rebuild fails.

## Editing the page

- `data/index.landing` owns copy, navigation, the three doors, the seven
  product lines, featured demos, cards, Forme status, and links. It holds no
  repository statistics: the evidence strip, the "as of" stamp, the footer date
  and the numbers inside prose (`{lanes}`, `{packages}` placeholders) are
  generated at build time from `../data/portfolio-stats.json` by `evidence.ts`.
  Refresh that file with `code/scripts/portfolio_stats.py` and rebuild; do not
  type a number into the page. Product-line names map to anchors on the
  products site (`#line-<slug>`) through `lineAnchor` in `model.ts`. Check
  Forme's completion roadmap and each product's acceptance ledger before
  changing capability claims. Keep live Pages routes in `labs`; use repository
  links in `workshop` for source and design tracks.
- `verify.ts` reads the same stats file and fails the build unless every strip
  value, label, the stamp, and every door, line and demo link appear in the
  generated HTML.
- `landing-style.ts` owns backend-portable style tokens and rules.
- `landing.css` owns web-only layout primitives that the current
  backend-neutral Style IR does not model, including grid, flex, pseudo
  elements, and responsive breakpoints.
- `parse-landing.ts` and `render-landing.ts` are the site adapter boundary. The
  remaining source, route, asset, and emitter stages are reusable Forme
  packages.
- `verify.ts` owns site-specific filesystem acceptance checks after the general
  `forme build` command.
- `BUILD` and `BUILD_windows` preserve those acceptance checks across the
  monorepo build tool's POSIX and Windows command front doors.

Do not edit generated files under `dist/`; the Pages workflow always rebuilds
from a clean checkout before publishing.

CI publishes with `code/scripts/deploy_forme_pages.py`, not `forme deploy`, so no
npm code runs beside the token that can write to the repository. It may only
touch `index.html` and `assets/`; any other output needs a matching `--allow` in
`.github/workflows/deploy-root.yml`.

Each publish also records the workflow file and run number in
`.forme/publish-order/landing.json` on `gh-pages`, so that a re-run of an older
run is skipped with a warning instead of rolling the site back:

- Every run therefore commits to `gh-pages` and triggers a Pages build.
- To roll the site back, revert on `main`.
- Re-runs of runs created before the publisher was introduced use the old
  workflow, which has no such guard.
- After renaming the workflow file, or renaming or transferring the repository,
  delete that record on `gh-pages`; until then the deploy fails.

The authored document, persisted-identity sidecars, social image, and
`landing.css` are exact registered build inputs. Adding or renaming one requires
updating the TypeScript `package_exact_inputs` rule for
`code/sites/landing-page` in the checked language source-input registry and
regenerating every checked build-tool projection.
