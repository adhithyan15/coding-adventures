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

Create `data/<slug>.product` (JSON; the slug must equal the file name):

```json
{
  "schemaVersion": 1,
  "slug": "kiln",
  "name": "Kiln",
  "line": "developer-infrastructure",
  "status": "Prototype",
  "asOf": { "sha": "c4b6c10cded", "date": "2026-11-30" },
  "evidence": [{ "badge": "Tested", "path": "code/programs/go/kiln/", "note": "1,739 tests" }],
  "pitch": "One sentence.",
  "why": ["Paragraph."],
  "how": ["Paragraph."],
  "demo": { "kind": "commands", "href": "/coding-adventures/products/kiln/#try-it", "label": "Run the tests" },
  "commands": [{ "cmd": "go test ./...", "expected": "ok", "mode": "manual", "recorded": "2026-11-30" }],
  "limitations": ["Required for anything below Live."],
  "timeline": [{ "pr": 19218, "date": "2026-11-12", "note": "KILN00 specification." }],
  "paths": ["code/programs/go/kiln/"],
  "builtFrom": ["grammar-engine"],
  "usedBy": [],
  "posts": [{ "title": "Post title", "href": "/coding-adventures/blog/post.html" }]
}
```

- `line`: `developer-infrastructure`, `trust-security`, `languages-compilers`,
  `interfaces-apps`, `systems-data`, `machines`, `learn`.
- `status`: `Live`, `Ready`, `Prototype`, `Research`, `Spec`.
- `evidence[].badge`: `Tested`, `Conformance`, `Cross-language`, `Cross-backend`,
  `Property/Fuzz`, `Kernel-checked` (refused until its lint exists), `Mirror`, `Planned`.
- `demo.kind`: `live`, `recording`, `commands`, `playground`. `Live` needs a
  `live` or `playground` demo on a deployed route (`claims.ts`).
- Every path must exist at HEAD. Links are root-relative or https. Commands are
  recorded by hand (`mode: "manual"`) until CI runs them.
- `builtFrom` and `usedBy` entries that start with another product's slug link
  to it. They are hand-written for now; PF00 plans to generate them from
  build-tool plan edges.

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

Catalog status/evidence filters, the generated stats strip, Lighthouse gating in
the blog's web-quality target list (that harness mounts a single site root and
needs a products mount, so it is a follow-up), and the post-deploy route check
(PF-011).
