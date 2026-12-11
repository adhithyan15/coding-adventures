# Changelog

All notable changes to the products site are recorded here.

## [Unreleased]

### Fixed (stale facts, checked against merged PRs)

- Nib: codegen fixes #20601/#20602/#20604/#20605 and fail-closed follow-ups
  #20608/#20612/#20614/#20616 are merged; removed the "not on main"
  limitations and corrected the timeline.
- Wayback: VisiCalc, Macsyma and Unix First Edition are Live (their deploy
  workflows ran green); their routes are now preserved routes.
- Capability security: PF-041 install sandbox (#20610) is on main; capability
  manifest and Rust crate counts now match `portfolio-stats.json`.
- Board VM (#20589), Mosaic gallery (#20592), Nibble-4 (#21025): no longer
  described as open. Lang platform: dropped the stale-header limitation.
- Related posts filled in for Forme, Build tool, Kiln, Capability security and
  Mosaic (only posts dated on or before 2026-12-09).

### Added and changed

- Compile the design tokens from Lattice (FM04 9.7, issue #21011). `tokens.lattice`
  (Lattice variables and one mixin) replaces the `:root` token block and the
  dark-scheme override that opened `products.css`; `site-styles.ts` compiles it
  with `forme-style-lattice` and puts it in front of `products.css`. The emitted
  rules are the same; `styles.test.ts` compares them to the original, selectors
  and order included. A Lattice error fails the build with file, line and column. The style reader only
  opens the configured CSS and Lattice files, and the closing-style-tag guard is
  case-insensitive.

- Declare the Forme delivery article as a cross-site products build input,
  preserving source-backed evidence links under incremental build selection.

- Harden `refresh-diagrams.ts`: 30 s spawn timeout, `$MERMAID_TO_DIAGRAM_IR` must
  be an absolute path to an existing file (no PATH lookup), 64 KiB fence cap, corrupt
  cached envelopes reported as STALE instead of thrown, and cached and written
  envelopes validated with the renderer's `readEnvelope`.

- Draw Mermaid fences in docs pages as build-time SVG images (MD05): `diagrams.ts`
  (committed envelope cache behind the injected `RepoIo`), `diagramFigure` in
  `docs-markdown.ts` (img, caption, relationship text, source, scroll region for
  wide drawings, visible-note fallback), `refresh-diagrams.ts`, diagram routes in
  the route inventory and verifier, `.diagram*` CSS. Pilot: the command-tree diagram
  in `cli-builder-spec.md` section 1.1.

- Optional `screenshots` on a `.product` record (PF01 section 7): reproducible
  images with required `alt` and `caption`, intrinsic `width` and `height`, and
  the `commit` and `command` that regenerate them. `src` must be a PNG, SVG or
  JPEG directly under `data/screenshots/<slug>/`; absolute and `..` paths are
  refused. Each screenshot becomes an Image node, so Forme's resolve-assets and
  load-assets stages copy it under a content hash into `products/assets`, and the
  page renders a `<figure>` with a lazy `<img>` and a caption (styled in
  `products.css`, no inline style). The claims lint, `portfolio_claims_lint.py`
  and `verify.ts` (declared assets only, hashes match, report hashes compared
  with placeholders restored) know the field.
- `figcaption` wraps long unbroken words, fixing page-level horizontal overflow
  at 320 px on the Venture page (a 56-character test name in a command's expected
  output).
- Committed identity sidecars for each screenshot keep two clean builds byte-identical;
  the reproducible-build test now expects the content-hashed assets.
- Venture's page now shows four real captures of its layout engine (imported CSS
  and inline text, inline images, grid areas, positioned content), each captioned
  as a synthetic-font layout check.
- Add the Language Platform `compiler-paths` documentation page (LANG105):
  source-linked Twig, Dartmouth BASIC and Brainfuck IIR routes; separate Rust
  Semantic IR translation and older Python SIR00; explicit checker, annotation,
  backend and execution-evidence boundaries. The page is a source audit, not a
  new matrix run. Existing Products Markdown navigation publishes the page.

- Supply a deterministic activity fixture to package build tests. The Blog
  build waits for the Products output it checks.

### Added

- Optional, validated benefits-first product introductions with responsive
  hero/workflow layouts and plain-text benefit cards. Forme explains static
  delivery, route-specific interactivity, caching boundaries and build evidence.
- A source-backed Forme article about zero-JavaScript delivery, linked from its
  product page. Broader component validation remains explicitly unqualified.

- Pages for the shared virtual machines and IRs, each with a limitations list from checking the repository: `lang-vm` (the interpreter IR, register VM, JIT and AOT core), `semantic-ir`, `paint-vm`, `neural` (the neural graph VM) and `wasm-runtime` (Languages & Compilers, Interfaces & Apps, Machines). Every command was run on the branch. The pages are registered as build-tool source inputs, and the spec files they cite were added to the products repository-input list in the Go build tool.

- Pages for the first four languages of the language track: `brainfuck`, `dartmouth-basic`, `mccarthy-lisp` and `algol-60` (Languages & Compilers). Every command on them was run on the branch; their limitations record the gaps found while checking, including that the shared-IIR BASIC frontend cannot reach the GE-225 backend, that the IBM 704 backend handles constants only, that the Brainfuck "JIT" is a register-bytecode tier, and that the coverage spec's ALGOL row count (292) is stale against the matrix source (557). The four pages and their identity sidecars are registered as build-tool source inputs.

- Initial Forme site (PF00 PF-010): `.product` model and strict validator, claims
  lint, catalog grouped by the seven product lines, one page per product, and
  seed pages for `build-tool`, `kiln` and `lattice`.
- `verify.ts` build verification (report, sha256 manifest against on-disk bytes,
  a route for every data file) and a byte-identical two-clean-builds test.
- `deploy.github-pages.json` target config; deployed by
  `.github/workflows/deploy-products.yml`.

- Pages for `nib`, `nibble-4`, `board-vm`, `adjudication`, `chief-of-staff` and `database`; tests and BUILD checks now follow `data/*.product` rather than a fixed list of three.

- Prose-page pipeline (PF-013, PF-014, PF-017, PF-018): `data/pages/*.page` are declarative JSON documents (`page-model.ts`, a small block vocabulary: paragraphs, lists, tables, code, a step flow, and generated charts and lesson lists) rendered by `render-pages.ts` through the same stage as the catalog. Text carries three inline markups only (code spans, links, `{{stat:...}}` tokens substituted from `portfolio-stats.json`); an unknown stat key, unsafe link or unknown block stops the build. The router template is now `/{slug}/index.html` and product slugs carry their `products/` prefix, so prose pages can live at `/factory/...` and `/about/`.
- Accessible charts: growth and CI-time line charts and the Rust dependency-ladder bars are inline SVG (`role="img"`, title, description, colour plus line style plus marker shape) with a real data table in a `<details>` beside each. No scripts.
- `lessons.ts` counts the lessons per category at build time from `git ls-files lessons.d` and each file's `category:` line, so no lesson number is typed by hand.
- `site-shell.ts` holds the shared document frame; the header and every footer now link `/factory/` ("How it's built") and `/about/`, and the catalog introduction links both.
- `/factory/` "How it's built" (PF-013): workflow diagram with a text equivalent, gates table (`ci-gate` over 26 jobs, build-file validation with `BUILD-EXEMPTIONS`, doc-shard gate, claims and privacy lints, benchmark-content guard, Kiln sandbox gate, Miri), growth and CI charts with the queueing caveat, the build tool to Kiln failure-class table, the nesting-dolls section with the measured dependency ladder, platform independence (Gemini and Muse as "reported, not yet recorded"), and honest limits.
- `/factory/lessons/` (PF-014): generated category counts and a curated Top 25 (title and category read from the lesson files, each linked to the file on GitHub and, where known, to its PR).
- `/factory/playbook/` (PF-018): the agentic engineering playbook, including the stalled closurec loop (#17288 to #19029), the green-but-unmergeable PR (#13815) and the open-model trial as Planned (PF-018c).
- `/about/` (PF-017): the maintainer page, text approved by the owner (2026-12-01).
- Deploy ownership: the products deploy now owns `products/`, `factory/` and `about/`; `route-preservation.ts` allows exactly those prefixes (the dry-run assertion is `assertPlanTouchesOnlyOwnedRoutes`) and refuses them as "preserved" routes. `deploy-products.yml` checks and curls the new pages and triggers on `code/sites/data/**`.
- Web-quality targets for the four prose pages (`quality:products`), with a mount per owned directory.
- Registered the prose pages in the build-tool source-input registry (`typescript-products-site-authored-inputs`, one entry per `data/pages/*.page`, no identity files) and regenerated the boundary with `sync-boundary`.
- "Now building" activity feed (PF-019). `code/scripts/portfolio_activity.py` (stdlib only, ruff clean, tested against a fixture repository history) reads `git log --first-parent` on main for the last 14 days and writes `code/sites/data/portfolio-activity.json`, deterministic for a fixed `--as-of` commit. PR numbers come from squash subjects; spec and backlog IDs link only when a spec file or a unique `*BACKLOG*` row with that ID exists (a known family with an unknown number stays plain text, everything else is dropped); products come from each `.product` file's paths and spec letters; "in progress" rows are backlog rows whose status says so. No author names are written, dependabot commits are grouped into one count, and a title that fails the privacy deny-list is replaced by a placeholder.
- `/factory/` "Now building": the last 14 days grouped by product line (eight per line, the rest counted), the in-progress backlog rows and, when a snapshot exists, the open pull requests with its timestamp. Each product page gets a "Recent activity" block with its last five items. Optional open-PR snapshot (`code/sites/data/open-prs.json`, written by the deploy workflow with the read-only `GITHUB_TOKEN`) is validated, shown as escaped text only (title, number link, branch prefix, never the full branch name) and run through the privacy lint; both feed files are gitignored and a build without them says so on the page.
- "Recently learned" on `/factory/` (newest 20) and `/factory/lessons/` (all in the window): title and category linked to the lesson file, date, PR, "Fixed in the same change" (a summary of the other files that PR touched), and "Applied later" only when a later commit cites the lesson. Headline numbers: lessons added, the share added with a code, config or test change rather than docs only, and later citations.
- `deploy-products.yml`: a daily `schedule` trigger, a feed-generation step and an optional open-PR snapshot step before the build (full history, blobless), `pull-requests: read` on the build job, and deploys on schedule as well as push.
- "Wayback machine" collection at `/products/wayback/`: `data/wayback.collection` (JSON, validated by `wayback-model.ts`, rendered by `render-wayback.ts`) lists 75 entries in five sections: early computers (ENIAC, EDSAC, Busicom 141-PF and the ARM1 as live labs), the gate-level CPU zoo (every tracked `*-gatelevel` package, 44 processors grouped by era), historical languages on the shared platform, historical software (VisiCalc, Macsyma, the Unix history simulator, MYCIN-2026, HOS00, historical games) and the early web (HTTP/0.9, HTML 1992 and 2.0, HTTP/1.0, Venture). Each card has the original year only where a repository file states it (`yearSource` is required with a year), what was rebuilt and the constraint it shows, a PF00 status, source paths, the spec and the demo link. `claims.ts` gains `lintWayback` (every source, spec and year-source path exists at HEAD, `Live` needs a deployed demo route, product links resolve, privacy deny-list); `verify.ts` runs it. No scripts; the cards collapse to one column at 360px.
- Links to the collection: a callout at the top of the catalog, a sentence in `/about/` where it mentions the wayback machine, and every page footer. The page sits under `products/`, which the deploy already owns, so route preservation needs no new prefix (the plan test now includes `products/wayback/index.html`). `deploy-products.yml` checks the built file and the live URL, and `quality:products` audits the page (accessibility 1.00, performance >= 0.95, 192 KB ceiling, no script).
- Registered `data/wayback.collection` in the build-tool source-input registry (`typescript-products-site-authored-inputs`, one file, no identity sidecar), mirrored into every build-tool projection and regenerated the boundary with `sync-boundary` (`--check` passes).

### Changed

- Forme page: the "Cross-backend" evidence row is re-badged "Tested" (the badge means the language execution matrix, not output formats) and points at the terminal renderer's tests.
- Claims lint path check now asks git (`git ls-tree` at HEAD) instead of the filesystem, so sparse and full checkouts agree; a TODO points at the canonical `code/scripts/portfolio_claims_lint.py` (PR #20596) that should replace `claims.ts` once on main.
- Publishes a sanitised build report (`/products/build-report.json` and `/products/build-report/`: stage list, sha256 of every page, content id; no timings, paths or machine data, so builds stay byte-identical). Emitted by the render stage because the deploy input is written before `verify.ts` runs; `verify.ts` checks it against the real report and the bytes on disk. Every page footer now links it.
- Web-quality gate (PF00 §5.4 #1): `npm run quality:products` in `code/sites/blog` reuses the FM-B070 Lighthouse harness (median of five, accessibility 1.00, performance >= 0.95, byte ceilings, no-JS check, strict CSP) on the catalog and a product page; wired into `deploy-products.yml` on Linux with the reviewed Chrome pin. The harness now serves directory routes (`/x/`) as `x/index.html`.
- Registered the site in the build-tool language source-input registry (`typescript-products-site-authored-inputs`), fixing `HASH_PACKAGE_FAILED "unknown/products"`; `products.test.ts` fails with instructions when a `.product` file is not registered.
- Route preservation (PF-011): `preserved-routes.txt` + `route-preservation.ts`. The deploy dry-run plan must touch only `products/` (no updates or deletes elsewhere, 0 deletes, 0 failures) and, after a real deploy, `deploy-products.yml` `curl -sfI`s every preserved route and fails on any non-2xx.

### Notes

- `build-tool` is `Ready`, not the `Live` that PF00 §2.2 lists: it runs all of
  this repository's CI, but there is no tagged release or deployed page, and the
  claims lint requires `Live` to be backed by a deployed route. PF00 §2.2 allows
  a product-page PR to lower a status.

- Wayback page performance margin (PF-020c follow-up). `/products/wayback/` scored Lighthouse performance exactly 0.95 (the gate). Measured cause: Lighthouse's simulated network turns document bytes into first-paint time, and the page was 96 KB; collapsing the zoo into `<details>` per era did not help because collapsed content is still downloaded. Fixes: entry cards are written compactly (status and year share a line, no wrapper lists or per-path `<code>`, link text is the file name or `<lane>/<package>` while the href keeps the full path); the inlined stylesheet is now sliced to the classes a page uses and minified (`site-shell.ts`), which also shrinks every other page; and the gate-level zoo's 44 cards moved to `/products/wayback/gate-level/` (a section's optional `subpage` key), leaving an era index of names on the main page. No entry was removed. The main page is 43 KB (performance 0.99 on the local probe, was 0.96) and the zoo page 41 KB. New quality target `products-wayback-gate-level`.

- Documentation sites (PF-021). A product record may carry an optional `docs` list (`docs-model.ts`; `model.ts` accepts it as the only optional key). `render-docs.ts` renders `/products/<slug>/docs/` and `/products/<slug>/docs/<page>/` with a persistent sidebar, previous/next links, an "On this page" list, stable `#id` heading anchors, language-labelled code blocks, keyboard-scrollable tables, and links rewritten to GitHub or to another docs page (`docs-markdown.ts`). Markdown goes through the `forme-parse-markdown` stage; a docs entry selects sections of a long spec by heading (`"sections": ["## 1. Overview"]`) so the text still comes from the spec file and a renamed heading stops the build. Raw HTML and images are dropped. No JavaScript, usable at 360px.
- `docs-generators.ts`: pages computed from the repository through a `RepoIo` seam (`git ls-files`, `git grep`) with a fixture repository for tests. `cli-builder-usage` finds every project whose manifest has a real CLI Builder dependency line (one rule per manifest type) and every JSON file whose top-level object has string `cli_builder_spec_version` and `name`; `forme-built-with` lists the sites with a `forme.config.ts`, this site's routes by pattern, the docs sites and every `forme-*` package with the first sentence of its README. Counts are computed, never typed.
- CLI Builder docs (six pages) and Forme docs (seven pages) from `code/specs`, the lane READMEs and the site READMEs; `cli-builder.product` and `forme.product` gain their `docs` lists, and each product page links its docs.
- `link-check.ts`: a link checker over the whole built site (every internal `href` resolves to an emitted file and an `id`; links to other deploys must be preserved or deployed routes; external links are counted, not fetched). It runs inside `verify.ts` after every build and in `product-build.test.ts`.
- `repo-state.ts` and the render stage's `repoStateDigest` config: Forme's incremental cache otherwise republished stale pages after an edit to a file the render stage reads outside its inputs (lesson recorded). `stress.ts` re-measures the stress-test numbers in the README.
- Quality targets for two docs pages (`products-docs-cli-builder-spec-format`, `products-docs-forme-stages`); BUILD and BUILD_windows install the new transitive dependencies and check the docs routes; `package-lock.json` gains the four new local packages; the canonical `portfolio_claims_lint.py` accepts and checks `docs` (landed in #20596, not duplicated here); `deploy-products.yml` triggers on the docs sources; the build tool selects the site when a docs source changes (`unknown/products` repository-input consumer, `products_docs_input.go`).

- `/factory/` Lighthouse performance 0.95 to 0.97 (PF-013 follow-up). Measured cause: the page was 75 KB and the gate scores document bytes; the generated "Now building" feed (22 KB) and "Recently learned" list (12 KB) were most of it. The `now-building` block takes an optional `perGroup` cap (`null` = the full lists): `/factory/` shows 3 changes per product line, 8 in-progress rows and 5 lessons; the full feed is the new `/factory/now-building/` (`now-building-page.ts`, a constant rather than a `.page` file so the source-input registry does not change). Chart markers share one `<g class="s1|s2">` and chart numbers drop a trailing `.0`. Result: 53 KB, 0.97 on five of five samples. The Lighthouse `factory` target now requires 0.97 and a 72 KB ceiling, and `factory-now-building` is a new target.

- Package pages (PF-020b, PF-020c), stage 1: the Developer Infrastructure line end to end. `packages-model.ts` loads and validates `code/sites/data/portfolio-packages.json` (written by `code/scripts/portfolio_packages.py` from git objects) and derives built-from, used-by, products and pending items; `render-packages.ts` renders `/products/packages/` (what is computed, the result per check over every lane directory, the licence status, product lines, letters), `/products/package-index/<letter>/` and `/products/packages/<name>/` (what it is, install per lane with "Not published yet" until a CI job records a publication, use from source leaf to root, floor checks per lane, the claim-ladder rung or "not on the ladder yet", pending items, limitations, docs and specs, built from and used by). README Markdown goes through the docs renderer (raw HTML dropped, links rewritten to GitHub). `packages-scope.ts` is the one constant naming the rollout scope, read by the forme config and by `verify.ts`, which also runs the privacy deny-list over every string a page copies from the repository. Product pages gain a "Packages" list under "Built from". `routePattern` groups the new routes in the "Built with Forme" table. `product-build.test.ts` now allows 10 minutes for two clean builds.

- Package pages, stage 2 (PF-020b): every package. `packages-scope.ts` is `null`; 2,073 package pages, 25 letter lists (no package starts with y or a digit) and the index. Measured: the first render was 33.8 MB and `forme-emit-site-fs` refuses a site over 32 MiB of page content, so pages were slimmed until the site is 28.7 MB (package pages median 12.3 KB, p90 15.8 KB, largest 36.8 KB): lanes with the same floor-check results share a row (`floorTable`), lanes with the same dependency order and shape share a use-from-source row, the column legend and boilerplate moved to the index, section ids are shared with their headings, and `document()` takes `social: false` to omit the Open Graph tags on generated pages. `neutralise()` writes the colon of a quoted `forme-asset:` as a character reference, because the emitter rejects the literal. Links between package pages stay root-relative (the link checker refuses relative ones). `product-build.test.ts` expects the package routes; `packages.test.ts` covers row sharing and the placeholder.
- Timing, measured on one machine after the change (the page count went from 55 to 2,144): `forme build` takes about 60 s clean and about 57 s with nothing changed (it was about 16 s before; a CPU profile attributes about 32 s to Forme's TypeScript BLAKE2b, which hashes every page on every build, and 12 s to `git` calls), so incremental builds do not reuse unchanged pages at this scale. Rendering the packages themselves takes under a second.
- Lighthouse targets for the package index, `ct-compare`, `cli-builder` and `logic-gates`.


### Security

- Open-PR snapshot hardening. The deploy workflow now keeps only OWNER, MEMBER and COLLABORATOR pull requests, strips control, bidi and zero-width format characters and truncates titles to 200 characters. `parseOpenPrs` never throws on a title: unsafe text, or text that fails the privacy lint (including the private wordlist, via `loadActivity(dir, wordlist)`), becomes a placeholder and is counted in `withheldTitles`, so the feed cannot block a deploy. Repository-authored activity text still fails the build, and now also rejects `\p{Cf}` format characters.
- `deploymentOwner` must match `[a-z0-9-]+` and is attribute-escaped on the "Built with Forme" page.
- Package data: `registry.url`, `registry.provenance` and every path the pages link (`whatFrom`, `docs[].path`, `specs[]`, `backlog[].file`, `rung.report`) are validated; `backlog[].line` must be a positive integer.
- Markdown nesting is capped at 64 levels (deeper blocks render as escaped text) and a README section that fails to render falls back to escaped text instead of failing the build.
- The docs and lessons readers refuse symbolic links (`safe-read.ts`).
- `portfolio_activity.py`: NUL-delimited `git log` records, `--end-of-options` before the `--as-of` revision, `--days` bounded to 1..3650 with exit 2.
- `deploy-products.yml` path filters now include `code/sites/*/package.json`, `deploy.github-pages.json` and the blog and landing READMEs; the build-tool products row schedules the site for every spec or site path its product and page records name, guarded by a drift test.

- Twig's stale nine-test matrix command was removed. Its cross-backend evidence
  now points to the dated LANG94 run note (79 rows, 535 declared cells, eight
  backends, zero skips) and states that the product page is a static record.
