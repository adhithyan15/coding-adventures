# products site

The product catalog and product pages for Coding Adventures, built with
[Forme](../../packages/typescript/forme-cli). It is a sibling of
`code/sites/landing-page` and `code/sites/blog` and reuses their stage DAG,
but is multi-route.

| Route | Page |
|---|---|
| `/coding-adventures/products/` | Catalog, grouped by the seven product lines |
| `/coding-adventures/products/<slug>/` | One page per `data/<slug>.product` |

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

## Commands

```bash
npm run build:clean   # bootstrap file: deps, clean, build, verify
npm test              # model, claims lint, renderer, reproducibility
npx tsc --noEmit
npm run deploy:dry-run   # needs GITHUB_TOKEN; lists writes, touches nothing
```

Set `PORTFOLIO_PRIVACY_WORDLIST` to an untracked file of private words to extend
the privacy lint; if set but unreadable the build fails.

## Not yet done

Follow-up: once PF-002 (`code/scripts/portfolio_claims_lint.py`) and this site
both merge, make `verify.ts` call the Python lint so there is one source of
truth, then delete `claims.ts`.

Catalog status/evidence filters, the generated stats strip, Lighthouse gating in
the blog's web-quality target list (that harness mounts a single site root and
needs a products mount, so it is a follow-up), and the post-deploy route check
(PF-011).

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
