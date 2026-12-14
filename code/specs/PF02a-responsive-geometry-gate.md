# PF02a — Responsive geometry gate (first slice of PF02)

## Scope

[PF02](PF02-every-page-responsive-acceptance.md) requires every built HTML page
to be accepted on mobile evidence, not on a hand-picked sample. This document
specifies the **first slice**: a route-complete, JavaScript-disabled, light-theme
geometry and readability audit at five widths, with a verdict that cannot report
success for evidence it did not collect. It is tracked in
[#21037](https://github.com/adhithyan15/coding-adventures/issues/21037).

It deliberately does **not** claim PF02 is satisfied. Every PF02 state that this
slice does not execute is written into each report as `NOT_RUN` (see
[States](#states)).

## Next slice: dark theme and landscape

The next slice extends PF02a with independently recorded dark-theme and
landscape evidence for **every inventoried route**. Each route is loaded under
four contexts: light portrait (the existing baseline), dark portrait, light
landscape and dark landscape. Each context measures the route at five viewport
pairs. Portrait pairs are `320x800`, `360x800`, `390x844`, `768x1024` and
`1280x1600`; landscape pairs are `568x320`, `640x360`, `844x390`, `1024x768` and
`1280x800`. Widths are recorded with their corresponding heights, so landscape
evidence cannot be inferred from a width-only resize of a tall portrait page.
JavaScript stays disabled in this slice.

The report schema advances to `pf02a-responsive-report/2`. Every probe result
and finding is keyed by context id and viewport dimensions. Every route records
the exact context/viewport pairs completed; missing, duplicate or failed pairs
make the report `INCOMPLETE` (a blocking finding still makes it `FAIL`). The
route HTML sha256 continues to identify the exact bytes served. Report-level
`statesRun` lists only states with at least one completed browser probe. A
context with no completed probe is added to `statesNotRun`; route coverage shows
partial cells even when that context ran on another route. If the browser is
unknown, `statesRun` is empty. Every remaining PF02 state stays `NOT_RUN` with a
reason. A `PASS` requires complete evidence
for all four contexts and every viewport pair, reconciliation of each manifest,
and no blocking findings. This slice still does not claim full PF02 acceptance.

## Components

All files live in `code/sites/blog/` next to the existing browser-quality
harness (`release-web-quality.ts`, `web-quality.ts`).

| File | Role | Authority |
| --- | --- | --- |
| `responsive-audit-core.ts` | Pure: route inventory, sha256 binding, URL/mount mapping, manifest reconciliation, finding classification, policy table, verdict, bounds, report shape. | None. No I/O, no clock, no environment. |
| `responsive-probe.ts` | One self-contained, serialisable function evaluated inside the page. Returns raw findings and per-kind counts for the current viewport. | Reads the page's DOM/layout only. |
| `responsive-audit.ts` | Effectful boundary: reads dist directories, launches Chrome through `chromium` from the already-approved `@playwright/test`, serves only the audited bytes, records every other request, writes the JSON report. | Read the named dist directories and manifests; write one report file; spawn the browser at `CHROME_PATH`. |

The core receives file listings, bytes and clocks as arguments (CLAUDE.md rules
16-19). The boundary is the only module that touches the host, and it injects
narrow adapters (`FileSource`, `ReportSink`, `BrowserDriver`) into the run loop so
the loop is testable without Chrome.

### Required capabilities (declared, not ambient)

* read: each named dist directory (recursively) and each named manifest file;
* write: exactly the one `--out` report path;
* process: launch exactly the Chrome at `CHROME_PATH`;
* network: **none**. The browser never reaches a real network. Every request is
  intercepted; those that do not map to an audited file are aborted and
  recorded as `unexpected-request`.

## Inventory

1. Each mount is `<dest>=<dir>`: the directory `dir` is published at
   `/coding-adventures/<dest>/` (`dest` may be empty for the site root). Several
   mounts may share one origin; two mounts claiming the same URL is a
   configuration error, not a finding.
2. Every `*.html` file under a mount is a **route**. Its URL is
   `<mount prefix><relative path>`, except that `index.html` is audited at its
   directory URL (`…/x/`), the form users and links actually use. Paths that are
   absolute, contain `..`, backslashes or NUL are rejected as configuration
   errors.
3. Each route record binds the **sha256 of the exact bytes rendered**. The
   bytes read for hashing are the bytes served to the browser (no second read).
   Inherited CSS, fonts and images are served from the same mount and every such
   request is recorded; their per-asset hashes are a documented gap (see
   [Gaps](#documented-gaps)).
4. **Manifest reconciliation.** When a Forme deploy manifest is present
   (`<dir>/../.forme/deploy-input/deploy-manifest.json`, or `--manifest
   <dest>=<path>`), its `*.html` entries are compared with the audited set:
   * in the manifest, not audited → `missingFromAudit` (the omitted route);
   * audited, not in the manifest → `notInManifest`;
   * present in both with different bytes (manifest `sha256` is base64) →
     `hashMismatch`.

   Any of these makes the verdict `INCOMPLETE`. A mount with no manifest is
   recorded as `manifest: "absent"`; this is `INCOMPLETE` unless the operator
   passes `--allow-missing-manifest` (the report then records
   `manifest: "absent-allowed"` and the verdict reason says so), because
   inventory could not be reconciled against the deployment.

## Measurement

For each route the browser loads the page with JavaScript disabled once for
each of four contexts: light portrait, dark portrait, light landscape and dark
landscape. It checks the browser's actual
`matchMedia('(prefers-color-scheme: dark)')` and
`matchMedia('(orientation: landscape)')` values at every probe and rejects
mismatched context labels. Portrait viewports are **320x800, 360x800, 390x844,
768x1024 and 1280x1600**; landscape viewports are **568x320, 640x360, 844x390,
1024x768 and 1280x800**. These pairs are independent evidence cells; the report
records both dimensions, theme and orientation. Viewport emulation is a plain
non-mobile viewport, so `meta viewport` problems are reported separately as
findings instead of changing layout.

### Finding kinds

| Kind | Meaning |
| --- | --- |
| `page-overflow` | The document scrolls horizontally (`scrollWidth > clientWidth`). Carries attribution: the elements/text runs responsible, found from element boxes, text-run rectangles and scrollable-overflow of non-scrolling ancestors. |
| `uncontained` | A visible element or text run lies beyond the viewport edge with no scrolling ancestor to contain it. Wholly off-screen in-page skip links (`a[href^="#"]` positioned entirely left of/above the viewport) are exempt. |
| `clipped` | Visible content (text, media) extends beyond an ancestor with `overflow: hidden \| clip`, so part of it is unreachable. |
| `scroll-region-inaccessible` | A horizontally scrollable region (`overflow-x: auto \| scroll` with overflow) lacks `tabindex >= 0` or an accessible name (`aria-label`/`aria-labelledby`). |
| `small-text` | Text renders below 12 px after applying ancestor `transform` scale and CSS `zoom`; text in `figure.diagram figcaption` renders below 16 px. |
| `no-viewport-meta` | No `meta viewport` with `width=device-width`. |
| `zoom-disabled` | `user-scalable=no/0` or `maximum-scale < 2`. |
| `stylesheet-missing` | A `link rel=stylesheet` did not load. Chrome still creates an opaque sheet object for a failed load, so the probe treats a sheet whose rules cannot be read as not loaded. |
| `image-distorted` | A rendered `img` aspect ratio differs from its intrinsic ratio by more than 2% without `object-fit`. |
| `load-error` | Navigation failed or returned a non-2xx status, timed out, or the probe threw or timed out. |
| `unexpected-request` | A request that does not map to an audited file: another origin, an unmapped path inside the origin (a missing asset), or beyond the per-route request cap. The request is aborted. Exempt: `data:` URLs (no network) and the browser's own implicit `/favicon.ico` probe, which is answered 404 unrecorded. |

Document-level kinds (`no-viewport-meta`, `zoom-disabled`, `stylesheet-missing`)
are width-independent and recorded once, at the first viewport of the first
context.

### Policy table

`FINDING_POLICY` in the core is the single place deciding what blocks. Today
every kind is `blocking: true`. A rollout may set `blocking: false` for a kind
only together with a non-empty written `reason`; the report echoes the whole
table, and reported-only findings still appear in counts and details but cannot
turn a `PASS` into `FAIL`. A unit test fails if a non-blocking entry has no
reason.

### Verdicts

* `FAIL` — at least one blocking finding (reported even when other evidence is
  also missing, so a failure is never masked by incompleteness).
* `INCOMPLETE` — no blocking findings, but evidence is missing: reconciliation
  mismatch or missing/unallowed manifest, a route missing any required
  context/viewport cell
  (timeout, run-time cap, route cap), an empty inventory, or a browser that could
  not be identified.
* `PASS` — every inventoried route was audited at every context/viewport cell, the inventory
  reconciles, and there are no blocking findings.

`load-error` is both a finding and an unaudited route; it therefore yields
`FAIL`.

### Bounds

| Bound | Default | On exceeding |
| --- | --- | --- |
| routes | 5000 | surplus routes recorded as `not-audited` → `INCOMPLETE` |
| total runtime | 30 min | remaining routes `not-audited` → `INCOMPLETE` |
| concurrency | 4 pages | — |
| navigation timeout | 30 s | `load-error` |
| per-route, per-kind recorded details | 10 | counts stay exact, details truncated |
| requests per route | 300 | extra aborted, `unexpected-request` |
| HTML file size | 16 MiB | `load-error` for that route |
| report size | 16 MiB | per-route details dropped (counts kept), `truncated: true` |

### States

Run in this slice: JavaScript disabled, light/dark theme, portrait/landscape,
and the viewport pairs specified above. Written as `NOT_RUN` with a reason,
never as passed: 200% text zoom, 400% reflow at 1280, keyboard and touch
interaction, print, high contrast, and JavaScript-enabled interaction of
interactive pages.

## Command line

```
CHROME_PATH=/abs/path/to/chrome npm run quality:responsive -- \
  [--manifest <dest>=<path>] [--allow-missing-manifest] [--out <file>] \
  [--concurrency n] [--max-routes n] [--max-ms n] <dest>=<dist-dir> ...
```

Exit status: 0 `PASS`, 1 `FAIL`, 2 `INCOMPLETE`, 3 usage/environment error
(including an unset or relative `CHROME_PATH`; the tool never guesses a browser).

## Report

`schema: "pf02a-responsive-report/2"`. Fields: `verdict`, `verdictReasons`,
`browser` (product/version), `widths`, `contexts` (id, theme, orientation and
viewport pairs), `theme: "mixed"`, `statesRun`, `statesNotRun`,
`policy`, `bounds`, `mounts` (with manifest status), `reconciliation`, `summary`
(counts by kind and context/viewport, routes by status), `coverageProblems`
(invalid declared context matrix), `routes[]` (relative path, URL, sha256, size,
status, per-kind width aggregates, exact
per-context/per-viewport counts, completed coverage cells, coverage errors,
capped details) and `unexpectedRequests`.

## Negative controls

`code/sites/blog/fixtures/responsive/` holds hand-written HTML that does not
come from any page producer. Each fixture is `<name>/dist/index.html` (plus a `manifest.json` where reconciliation is the point).
`responsive-audit.fixtures.test.ts` runs the real audit (real Chrome) over them and asserts each expected result:

| Fixture | Expected |
| --- | --- |
| `omitted-route/` (`dist/` + `manifest.json` listing a page that is absent) | verdict `INCOMPLETE`, `missingFromAudit` names the page |
| `wide-child/` | `uncontained` and `page-overflow` |
| `clipped/` | `clipped` |
| `missing-css/` | `stylesheet-missing` |
| `narrow-nav/` | `uncontained` (and `page-overflow`) inside the `nav` |
| `small-text/` | `small-text` (scaled and tiny font) |
| `zoom-disabled/` | `zoom-disabled` |
| `scroll-region/` | `scroll-region-inaccessible` (and an accessible region that is not reported) |
| `clean/` | verdict `PASS` |
| `dark-only-overflow/` | light portrait is clean; dark portrait has `page-overflow` at 320px |

Without `CHROME_PATH` the test reports itself **skipped, NOT_RUN** with an
explicit message; it never passes silently. The fixture pages live in
`dist/` directories, which the blog's `.gitignore` excludes; it carries the
negation `!fixtures/responsive/*/dist/` so they are tracked. In CI the
controls run in the `deploy-blog.yml`, `deploy-products.yml` and
`deploy-root.yml` workflows (step "Prove the responsive gate fails on bad pages"),
with the pinned Chrome, immediately before the gate step.

## CI wiring

Add to `.github/workflows/deploy-products.yml` (after "Bootstrap the web-quality
harness"; Chrome is already installed there and the harness bootstrapped), and
analogously in the blog and landing-page workflows:

```yaml
      - name: Enforce every-page responsive geometry (PF02a)
        working-directory: code/sites/blog
        env:
          CHROME_PATH: ${{ steps.chrome.outputs.chrome-path }}
          CHROME_DEVEL_SANDBOX: /usr/local/sbin/forme-chrome-sandbox
        run: >
          npm run quality:responsive --
          --out ../products/dist/.forme-responsive-report.json
          =../products/dist
```

and archive the report. The gate is wired as a **blocking** step in
`deploy-products.yml`, `deploy-blog.yml` and `deploy-root.yml` (landing page)
before the write-free deploy plan; each uploads its JSON report as an artifact
(`pf02a-responsive-report-<site>`, `if: always()`). The blog and landing
workflows install the same pinned Chrome for Testing and SUID sandbox as the
products workflow. All three sites pass, so no policy relaxations or
`continue-on-error` are used; any future relaxation must carry a written reason
and a linked issue.

## Documented gaps

Per-asset hashes of inherited CSS/fonts/images (only the route HTML bytes are
bound; requested asset URLs are recorded), the `NOT_RUN` states above, overlap
detection between sibling elements, hidden essential navigation (only geometric
containment is checked), control sizes/spacing, and screenshots. The probe is a
heuristic: false negatives are possible (the gate is cumulative friction, not a
proof), and its own correctness is exercised by the negative controls.
