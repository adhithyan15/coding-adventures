# products site

The product catalog and product pages for Coding Adventures, built with
[Forme](../../packages/typescript/forme-cli). It is a sibling of
`code/sites/landing-page` and `code/sites/blog` and reuses their stage DAG,
but is multi-route.

| Route | Page |
|---|---|
| `/coding-adventures/products/` | Catalog, grouped by the seven product lines |
| `/coding-adventures/products/<slug>/` | One page per `data/<slug>.product` |
| `/coding-adventures/products/<slug>/docs/` | Docs index for a product with a `docs` list (PF-021) |
| `/coding-adventures/products/<slug>/docs/<page>/` | One docs page per `docs` entry |

Language Platform's `compiler-paths` docs page maps the implemented Twig,
Dartmouth BASIC and Brainfuck IIR routes alongside Semantic IR translation.
Its source is `docs/compiler-paths.md`; the documentation contract is
[`LANG105`](../../specs/LANG105-language-pipeline-documentation.md). The page
labels its source snapshot and distinguishes source inspection from runtime
evidence. Detailed executable walkthroughs are separate incremental deliveries.

Seed pages: `build-tool`, `kiln`, `lattice`.

## Pipeline

`source → parse → resolve-assets → route → render → load-assets → emit`
(see `forme.config.ts`). `parse-product.ts` validates each record,
`render-products.ts` emits the catalog plus every product page, and
`reproducibleBuild: true` makes two clean builds byte-identical.

## Adding a product

Create `data/<slug>.product`. The format is PF01
([`code/specs/PF01-product-data-format.md`](../../specs/PF01-product-data-format.md)):
JSON with exactly the fields `slug` (equals the file stem), `name`, `line`,
`status`, `evidence[] {badge, path, note}`, `pitch`, `why` (string), `how[]`,
`demo {kind, href, label}`, `commands[] {cmd, expected}`, `limitations[]`,
`timeline[] {pr, date, note}`, `paths[]`, `builtFrom[]` and `usedBy[]` (product
slugs) and `posts[]` (blog post identifiers). See `data/kiln.product` for a full
example.

- `line` is the display name, one of the seven lines in `model.ts`.
- `status`: `Live`, `Ready`, `Prototype`, `Research`, `Spec`.
- `evidence[].badge`: `Tested`, `Conformance`, `Cross-language`, `Cross-backend`,
  `Property/Fuzz`, `Kernel-checked` (refused until its lint exists), `Mirror`, `Planned`.
  The hero and catalog cards show each distinct badge once.
- `demo.kind`: `app`, `page`, `video`, `none`. `Live` needs an `app` or `page`
  demo on a deployed route (`claims.ts`).
- Every path must exist at HEAD, with forward slashes and no trailing slash.
- The "as of" stamp on the Evidence section is the site-wide `MEASURED_AT`
  constant in `model.ts`, since PF01 has no per-record field.
- `{{stat:...}}` tokens are refused until `portfolio-stats.json` exists.

Facts must come from the PF00 specification or the repository. Leave out
anything you cannot verify.

## Diagrams (MD05)

A ```` ```mermaid ```` fence in a Markdown file that a docs page renders is drawn
at build time into an SVG route (`/products/diagrams/<hash16>.svg`) and shown
with `<img>`, a caption, the relationships as ordinary text and the source in a
`<details>` ([MD05](../../specs/MD05-mermaid-diagram-images.md)). The envelope
the Rust bridge produced for each fence is committed in `data/diagrams/<sha256
of the fence text>.envelope.json`, so the site build needs no Rust toolchain.
The build **fails** if a fence has no usable envelope (this site requires
diagrams); a fence in the docs source that the bridge cannot draw is caught by

```bash
npx tsx refresh-diagrams.ts --check   # no process spawned
MERMAID_TO_DIAGRAM_IR=/abs/path/to/mermaid-to-diagram-ir npx tsx refresh-diagrams.ts   # (re)build missing envelopes
```

## Commands

```bash
npm run build:clean   # bootstrap file: deps, clean, build, verify
npm test              # model, claims lint, renderer, reproducibility
npx tsc --noEmit
npm run deploy:dry-run   # needs GITHUB_TOKEN; lists writes, touches nothing
```

CI publishes with `code/scripts/deploy_forme_pages.py`, not `forme deploy`, so
no npm code runs beside the token that can write to the repository. It may only
touch `products/`, `factory/` and `about/`; a new top-level output directory
needs a matching `--allow` in `.github/workflows/deploy-products.yml`.

Each publish also records the workflow file and run number in
`.forme/publish-order/products.json` on `gh-pages`, so that a re-run of an older
run is skipped with a warning instead of rolling the site back:

- Every run therefore commits to `gh-pages` and triggers a Pages build.
  This includes the daily scheduled run.
- To roll the site back, revert on `main`.
- Re-runs of runs created before the publisher was introduced use the old
  workflow, which has no such guard.
- After renaming the workflow file, or renaming or transferring the repository,
  delete that record on `gh-pages`; until then the deploy fails.

`npm run build` runs Forme with `--max-old-space-size=4096`. The site has about
2,200 pages, all built in one process, and the peak is above V8's default heap
on some runners (macOS). Raise the limit there rather than with an inline
`NODE_OPTIONS=` prefix, which Windows shells do not understand.

Set `PORTFOLIO_PRIVACY_WORDLIST` to an untracked file of private words to extend
the privacy lint; if set but unreadable the build fails.

## Not yet done

Follow-up: once PF-002 (`code/scripts/portfolio_claims_lint.py`) and this site
both merge, make `verify.ts` call the Python lint so there is one source of
truth, then delete `claims.ts`.

Catalog status/evidence filters, the generated stats strip and the post-deploy
route check (PF-011). Lighthouse gating is done: `npm run quality:products` in
`code/sites/blog` audits the catalog, a product page, the wayback pages, the
prose pages and two docs pages (`products-quality-targets.ts`).

## Stylesheet: Lattice tokens plus `products.css`

The site stylesheet is the concatenation of `tokens.lattice` (compiled) and
`products.css`. The colour tokens (`:root` and the dark scheme) are written in
Lattice with variables and one mixin; the rest is plain CSS and moves over in
later slices (issue #21011, FM04 9.7). `site-styles.ts` does the assembly; the
render stage injects the real `lattice-transpiler` binding. A Lattice error fails
the build with file, line and column. `styles.test.ts` compares the compiled
tokens with the original rules (`test-fixtures/tokens.original.css`), selectors
and declaration order included. A change to `tokens.lattice` rebuilds the site
(it is inside this package, and the render stage's repo-state digest covers it).

## Screenshots: `screenshots` in a product record (PF01 section 7)

An optional list of `{src, alt, caption, width, height, commit, command}`. `src` is
a PNG, SVG or JPEG directly under `data/screenshots/<slug>/`; `commit` and
`command` regenerate it (see `data/screenshots/venture/README.md`). `parse-product.ts`
turns each into an Image node so Forme's asset stages copy it under a content hash
to `products/assets/`, and the page renders a lazy `<figure>`. `verify.ts` fails the
build if a shipped asset is undeclared or unhashed.

## Documentation sites: `docs` in a product record (PF-021)

A product may carry an optional `docs` list. The PF01 data-format document is not
on this branch, so this is the field's definition until it is added there (the
Python claims lint, `code/scripts/portfolio_claims_lint.py`, already accepts it as
the only optional key). Each entry:

```json
{ "slug": "spec-format", "title": "Spec format reference (v1)",
  "description": "optional one line for the docs index and the meta description",
  "source": "code/specs/cli-builder-spec.md",
  "sections": ["## 2. Specification Format", "## 3. Type System"] }
```

`source` is one of

- a repository `.md` path. `sections` (optional) lists the headings to keep, each
  written as a Markdown heading line and matched on the heading's plain text
  (`## 10. Per-Page Collection (usedStyle)`: code-span backticks are not part of
  the match). A heading brings everything under it up to the next heading of the
  same or a higher level. Without `sections` the whole file is rendered minus its
  `#` title. A heading that does not exist stops the build, so a renamed spec
  heading is noticed rather than silently dropped.
- a list of parts `{ "path", "heading"?, "sections"? }`, rendered one after the
  other on one page; `heading` becomes that part's `h2` and prefixes its inner
  anchors (`go-usage`).
- `{ "generated": "<id>" }`: a page computed from the repository by a generator in
  `docs-generators.ts` (`cli-builder-usage`, `forme-built-with`). Generators read
  the repository through `RepoIo` (`git ls-files`, `git grep`), so their unit tests
  run against a fixture repository.

What a docs page has: a persistent sidebar of the product's pages
(`aria-current="page"` on the current one), previous/next links, an "On this page"
list built from the page's own `h2`/`h3`, a `#id` permalink on every heading (ids
are GitHub-style slugs, de-duplicated with `-1`, `-2`, and stable when other parts
are added), code blocks in a `<figure>` whose caption is the fence's language
(`text` when none), tables in a keyboard-scrollable wrapper, and a source line per
part naming the file with a link to the full text on GitHub. Links in the Markdown
are rewritten: `http(s)` and `mailto` stay; a repository-relative link becomes
`https://github.com/.../blob|tree/main/<path>`; a link to a file that another docs
page renders (and whose `#anchor`, if any, exists there) becomes an internal link;
anything that escapes the repository or uses another scheme loses its link and
keeps its text. Raw HTML in the Markdown is dropped and images become their alt
text, so a docs page can never load anything remote or run anything. No JavaScript;
the layout is one column up to 56rem.

The Markdown goes through `@coding-adventures/forme-parse-markdown`, the stage the
blog uses, called directly (`docs-markdown.ts parseSource`) rather than scheduled
by the orchestrator: `forme-source-fs` takes a root and an extension glob, not an
explicit file list, and the files a docs entry names live outside `data/`. The
consequence is recorded in the stress-test notes below.

Add a docs page: add an entry to the product's `docs` list (and, if it is a new
file, nothing else: the build refuses a path that is not tracked). Add a docs site
to another product: add a `docs` list to its `.product` file.

## Adding a product page

A new `data/<slug>.product` needs two more edits besides the page itself: add
`data/<slug>.product` and `data/.<slug>.product.id.json` to the
`typescript-products-site-authored-inputs` entry of
`code/specs/fixtures/build-tool-v1/language-source-input-registry.json`, mirror
that entry into the per-language build-tool projections, and re-run
`python3 code/scripts/build_tool_conformance.py sync-boundary` (needs
`jsonschema==4.26.0`). Without it the build tool refuses to hash this package
(`HASH_PACKAGE_FAILED`), and `products.test.ts` fails with these instructions.

## Wayback machine collection: /products/wayback/

`data/wayback.collection` (JSON, validated by `wayback-model.ts`, rendered by
`render-wayback.ts`) is the front door for the repository's "old technology
brought back to life" work: five sections of entry cards. An entry names the
original year only when `yearSource` points at a file that states it, says
what was rebuilt and the constraint it shows, carries a PF00 status, source
paths that must exist at HEAD (`lintWayback` in `claims.ts`, run by `verify.ts`),
and an optional spec, demo link and product page. The gate-level zoo test
fails if a tracked `*-gatelevel` package is missing from the page. Adding an
entry means adding a card to the JSON; the file is one registry input.

## Package pages: /products/packages/ (PF-020b, PF-020c)

One page per package name, `/products/packages/<name>/`, plus an index
(`/products/packages/`) and one list page per first letter
(`/products/package-index/<letter>/`, split off so the index stays small).
Nothing on them is written by hand.

```sh
python3 -I code/scripts/portfolio_packages.py          # writes code/sites/data/portfolio-packages.json
python3 -I code/scripts/portfolio_packages.py --check  # CI: recompute at the recorded commit and compare
```

- **Data.** `portfolio_packages.py` reads git objects only (`git ls-tree`,
  `git cat-file`), so a sparse and a full checkout agree and a fixed `--as-of`
  commit gives the same bytes. A page is keyed by the lower-cased directory name
  with other characters turned into `-`, so `avl_tree` and `avl-tree` share one
  page and no two files differ only by case. Every `code/packages/<lane>/<dir>`
  maps to exactly one page.
- **Text.** The first README paragraph (or `## What it is`), `## Install`,
  `## Usage`, `## Limitations`, and `docs/*.md` titles, from the first lane in
  the script's preference order that has a paragraph. A missing section renders
  "not documented yet" and counts as pending. README Markdown goes through the
  docs renderer: raw HTML is dropped, links are rewritten to GitHub, unsafe
  schemes are refused.
- **Floor checks.** Per lane directory, VER31 section 5: tests present, F4
  (record outcome and the SHA-256 of every file it lists), F5 (the gate's rule
  over the report's claims), F6, F7, F8 (manifest read per ecosystem; Perl and
  Haskell and C have no reader, so `not computed yet`), F9, F10 (a report is
  present: `--check` and reproduction need CI, so `not computed yet`; no report:
  `not met`). F1-F3, F11 and F12 are always `not computed yet`.
- **Rung.** `release_gate.py` is read from git at the same commit and its own
  `claim_rung` and `weakest` compute the weakest claim, with no sign-off. No
  report means "not on the ladder yet"; a lane named by a parent report is
  `tested` only when the report lists it as `live`.
- **Install (PF-020c).** A registry command appears only for a lane recorded in
  `code/specs/data/registry-publications.json`, which no CI job writes yet, so
  every lane says "Not published yet". Use-from-source lists the in-repo path
  and the local dependencies leaf to root from each manifest.
- **Rollout.** `packages-scope.ts` names the product line whose packages get
  pages (`null` = all). Product pages list their packages under "Built from".
- **Where the build reads it.** The render stage reads
  `code/sites/data/portfolio-packages.json` from `statsDir`; the build-tool's
  `unknown/products` repository-input consumer lists that file, so regenerating it
  schedules the site.

## Prose pages: /factory/, /factory/lessons/, /factory/playbook/, /about/

These are documents, not product records, so they live in `data/pages/*.page`
(JSON, validated by `page-model.ts`) and are rendered by `render-pages.ts`.
A page is a route plus sections of blocks (`p`, `callout`, `ul`, `ol`, `table`,
`code`, `flow`) and a few generated blocks (`chart`, `lessons-categories`,
`lessons-top`). Text may use `` `code` ``, `[text](url)` and `{{stat:a.b.c}}`
only; root-relative links are written without the `/coding-adventures` prefix.

- Numbers come from `code/sites/data/portfolio-stats.json` and
  `ci-time-series.json` (`{{stat:...}}` tokens and the charts), or from git:
  lesson counts are read from `git ls-files lessons.d` at build time. Counts
  therefore refresh on the next site deploy, not on every lesson commit.
- `pages.test.ts` checks that every repository path in a code span and every
  lesson link exists at HEAD, every stat token resolves, and the text passes the
  privacy deny-list. The maintainer page (`about.page`) is also checked for
  employment, immigration and contact details.
- A new page needs one entry in the registry (`data/pages/<name>.page`, no
  identity file) and a re-run of `sync-boundary`, as above.
- `about.page` text approved by the owner (2026-12-01).

## The activity feed (PF-019)

`/factory/` ("Now building", "Recently learned"), `/factory/lessons/` and each
product page's "Recent activity" read two optional, gitignored files from
`code/sites/data`:

```bash
python3 -I code/scripts/portfolio_activity.py --as-of origin/main   # portfolio-activity.json
# open-prs.json is written by deploy-products.yml from `gh pr list --state open`
```

The feed is a pure function of the repository at `--as-of`, so the same commit
gives the same bytes. Products are read from the `.product` files at that
commit, so the product mapping appears once this site is on main. A build with
neither file succeeds and says so on the page. Tests use fixtures
(`activity.test.ts`, `code/scripts/tests/test_portfolio_activity.py`).

The full feed at `/factory/now-building/` has a fixed size, whatever the window
holds. `now-building-budget.ts` sets the limits: the 10 most active product
lines, the 8 newest changes in each, 3 product and 3 spec links per change,
titles clipped to 120 characters (each row links to the full text), and a byte
budget per list that drops the oldest rows first. `now-building-size.test.ts`
renders the page from hostile input (400-character titles of `&`, the largest
PR numbers, hundreds of rows) and checks it stays under `NOW_BUILDING_MAX_BYTES`
(45 KiB); the blog's web-quality ceiling for the page (48 KiB) is checked to sit
just above that bound.

## Forme stress test (PF-021)

The docs sites double as a stress test of Forme. Numbers below were measured on
one Apple-silicon laptop with `npx tsx stress.ts` (wall-clock varies with load: a
clean build ran between 12 and 17 s across runs; the counts do not vary), the
Lighthouse harness (`npm run quality:products` in `code/sites/blog`, median of
five, the same loopback server and Content-Security-Policy as the release gate)
and the tests in this directory. Re-run `stress.ts` to refresh them.

| Measure | Result |
|---|---|
| Clean build (`forme clean` + `forme build`), 21 product records, 15 docs pages, 44 HTML pages | 16.1 s (11.8 s in an earlier, quieter run); `verify.ts` adds 1.0 s |
| Where the time goes | about 6 s is `git grep` for the 353 CLI spec files, the rest is the render stage; it is never cached (it declares `storage:read`) |
| Build with nothing changed | 15.9 s: `source`, `parse`, `route` and `emit` hit the cache, `render` re-runs |
| Incremental build after editing one docs source (`code/specs/cli-builder-v1.1-spec.md`) | 15.6 s. Forme's report: 0 cache hits in all seven stages, `render` consumed 21 and produced 45 pages. So 0 pages are reused and 45 are rebuilt; 3 files change bytes (the edited page and the two build-report files) and 42 come out byte-identical (all 45 files are rewritten on disk) |
| Total pages | 44 HTML pages + `build-report.json`: catalog, 21 products, 2 wayback, 4 prose, 15 docs (2 indexes + 13 pages), build report |
| Page weight | largest 76,731 B (the generated CLI Builder usage page, 353 linked spec files), median 19,235 B, 1,074,099 B in total |
| Link checker (`link-check.ts`) | 44 pages, 1,328 internal links resolved to an emitted file and anchor, 147 links to other GitHub Pages deploys checked against the preserved/deployed route lists, 1,711 external links counted and not fetched; 0 broken. It runs in `verify.ts` after every build and in `product-build.test.ts` |
| Two clean builds byte-identical | yes: `product-build.test.ts` builds twice and compares the sha256 of every file (docs pages and the generated pages included) |
| Lighthouse (performance / accessibility, median of 5) | wayback 0.97 / 1.00 (was 0.95), wayback gate-level zoo 0.98 / 1.00, CLI Builder "Spec format reference" 0.98 / 1.00, Forme "Stages, the DAG and capabilities" 0.98 / 1.00; the catalog, kiln, lessons, playbook and about pages are unchanged at 0.97 to 0.99 and `/factory/` is 0.97 on five of five samples at about 55 KB (it had drifted to 65 KB and 0.96 as the activity feed grew; the compact feed and capped lessons list now have a proved 60 KiB bound) |

Not a Lighthouse target: the generated "Used across the repository" page. Linking
all 353 spec files puts it at 76 KB, 0.95 to 0.96 on a bare probe, which is the
price of the requirement that every file is linked.

### What the stress test found in Forme

1. **A stage that reads files outside its inputs makes incremental builds publish
   stale pages.** The render stage reads docs sources, manifests, spec JSON, prose
   pages and the stylesheet that Forme does not know about; `Stage.externalState`
   is source-only, and the build id ignores them. Editing a spec and running
   `forme build` republished the old page. Worked around here with a digest of the
   repository state in the render stage's configuration (`repo-state.ts`), which
   makes every repository change a full rebuild; the real fix is kernel-level. See
   `lessons.d/a-forme-stage-that-reads-files-outside-its-inputs-makes-incremental-builds.md`.
2. **No source stage takes an explicit file list.** `forme-source-fs` walks a root
   by extension, so docs entries that name files all over `code/` cannot be
   pipeline inputs; `forme-parse-markdown` is therefore called directly instead of
   being scheduled (no per-document cache, no revision ledger). A `source-list`
   stage (explicit paths in config, `externalState` for free) would fix this and
   gap 1 together.
3. **Capabilities disable stage caching entirely**, so a render stage that needs
   `storage:read` is rebuilt on every build however small the change. Forme can
   cache the parse stages but not the page assembly, which is where the time goes.
4. **`emit` rewrites every file** on every build (45 of 45 mtimes change, 42 with
   identical bytes), which means a file-system watcher or rsync cannot tell which pages
   changed without hashing them.
5. **Lighthouse's simulated network makes bytes the lever** (see
   `lessons.d/lighthouse-s-simulated-network-makes-document-bytes-the-performance-lever-collap.md`):
   the wayback page needed its zoo split out and the shared stylesheet sliced.
   Slicing the stylesheet per page here is a hand-rolled copy of what FM06's
   per-page CSS slicer does for StyleIR; the products site does not use StyleIR yet.
