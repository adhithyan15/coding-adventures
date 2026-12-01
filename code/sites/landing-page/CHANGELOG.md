# Changelog

## Unreleased

### Added (PF-012: wayback machine)

- New "Wayback machine" section between "Try something" and "Pick a thread",
  using the demo-card look: ENIAC, Busicom 141-PF, ARM1, VisiCalc, Macsyma and
  the Unix history simulator, a "See the full collection" link to
  `/products/wayback/`, and one line on the gate-level CPU zoo and historical
  languages.
- The hero intro now carries the owner framing: a place to experiment with
  ideas small and big, a wayback machine for old technology, and reusable
  packages from silicon to distributed systems.
- VisiCalc and Macsyma moved out of "Try something" (now Language Ladder and
  ML Learning Lab) so the two sections do not repeat each other.
- `verify.ts` and the landing tests require every wayback link; the single
  route and the evidence-strip checks are unchanged.

### Changed (PF-012: front-door redesign)

- The hero now leads with the factory: AI agents build validated building
  blocks, from logic gates to compilers, build systems and browsers, in
  generated "N languages". Primary action "Explore the products", secondary
  "How it's built". The multiple-agent-platform sentence names Codex and Claude
  only.
- New top-of-page structure: generated evidence strip, three doors (Products,
  How it's built, Learn), seven product-line cards linking
  `/products/#line-<slug>`, and six featured demos. "Pick a thread", "Live
  labs", "Meet Forme" and "What the lab is building now" follow, unchanged apart
  from copy refreshes; `#main`, `#paths`, `#labs`, `#forme` and every path and
  lab link are preserved.
- The hand-typed "Repository snapshot" and `site.updated` are gone. The
  evidence strip (commits on main, host-language lanes, packages, specs,
  lessons, capability manifests), the "as of <sha>, <date>" stamp, the footer
  date and the numbers inside the meta description and hero text all come from
  `code/sites/data/portfolio-stats.json` through the new `evidence.ts`.
- The Forme status cells no longer carry hand-maintained package counts.
- `verify.ts` proves every strip value, label, stamp and every new link in the
  built HTML, still with a single route and one fingerprinted social image.
- Added `prefers-color-scheme` dark styling, and a layout that holds at 360px.
  No JavaScript was added.

### Added

- `evidence.ts` and tests that pin the strip values to the JSON and the seven
  product-line anchors to the products site.

### Build and deploy wiring

- `code/sites/data/portfolio-stats.json` is read from outside the package
  root, so it is now a declared repository input of `unknown/landing-page` in
  the build tool's `repositoryInputConsumers` table, and `code/sites/data/**`
  is in the `paths` filters of `deploy-root.yml`. A stats refresh alone
  schedules and redeploys the page.

### Notes

- The Mosaic gallery, VisiCalc and Macsyma demo cards link routes that are
  not live yet; they become live with the next deploys of their own PRs.
