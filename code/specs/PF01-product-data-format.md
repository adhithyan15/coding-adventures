# PF01 — Product Data Format (`.product`)

- **Status:** Draft, implemented by `code/scripts/portfolio_claims_lint.py`.
- **Parent:** PF00 (portfolio refresh), sections 2.1, 2.2 and 5.4 (gate 3, claims lint), backlog row PF-002.
- **Purpose:** one machine-checked record per product. The products site renders its pages from these files, so a page cannot say more than the record, and the record cannot say more than the repository can show.

## 1. File

A `.product` file is UTF-8 JSON. The file name is `<slug>.product`; the `slug` field must equal the file stem. The top level is an object with exactly the fields below. Unknown fields are an error, so the schema cannot grow silently.

```json
{
  "slug": "warrant",
  "name": "Warrant",
  "line": "Trust & Security",
  "status": "Prototype",
  "evidence": [
    { "badge": "Cross-language", "path": "code/specs/VER-BACKLOG.d/portable-warrant.md",
      "note": "{{stat:counts.packages}} packages, one shared corpus" }
  ],
  "pitch": "One sentence a visitor can repeat.",
  "why": "The problem it solves.",
  "how": ["First idea.", "Second idea."],
  "demo": { "kind": "none", "href": "", "label": "" },
  "commands": [{ "cmd": "cargo test -p warrant", "expected": "test result: ok" }],
  "limitations": ["Not wired into every lane yet."],
  "timeline": [{ "pr": 19354, "date": "2026-11-12", "note": "Python lane enumerates the corpus" }],
  "paths": ["code/packages/rust/warrant"],
  "builtFrom": ["grammar-engine"],
  "usedBy": [],
  "posts": []
}
```

## 2. Fields

| Field | Type | Rule |
|---|---|---|
| `slug` | string | Lowercase words joined by single dashes; equals the file stem. |
| `name` | string | Non-empty. |
| `line` | string | One of the seven lines (section 3). The Factory is not a line. |
| `status` | string | One of the five statuses (section 3). |
| `evidence` | list | Objects with exactly `badge`, `path`, `note`. Any number, possibly none. |
| `pitch`, `why` | string | Non-empty. |
| `how` | list of string | Non-empty strings. |
| `demo` | object | Exactly `kind`, `href`, `label`. `kind` is `app`, `page`, `video` or `none`; `href` and `label` are required unless `kind` is `none`. |
| `commands` | list | Objects with exactly `cmd` (non-empty) and `expected` (string). |
| `limitations` | list of string | Required non-empty below `Live` (section 4). |
| `timeline` | list | Objects with exactly `pr` (positive integer), `date` (`YYYY-MM-DD`), `note`. |
| `paths` | list of string | Non-empty. Files or directories in the repository. |
| `builtFrom`, `usedBy` | list of slug | The lego-brick links; each entry is a product slug. |
| `posts` | list of string | Blog post identifiers. |

Every path (`paths[]` and `evidence[].path`) is repository-relative with forward slashes: no leading `/`, no drive letter, no backslash, no `..`. It must exist in `git ls-files` (the index, which is complete even in a sparse checkout); a directory exists when it contains a tracked file.

## 3. Closed vocabularies

These mirror PF00 section 2.1 and 2.2. Changing a set is a spec change: edit PF00, this file and the constants at the top of the lint in one PR.

- **Status:** `Live`, `Ready`, `Prototype`, `Research`, `Spec`.
- **Badge:** `Tested`, `Conformance`, `Cross-language`, `Cross-backend`, `Property/Fuzz`, `Kernel-checked`, `Mirror`, `Planned`.
- **Line:** `Developer Infrastructure`, `Trust & Security`, `Languages & Compilers`, `Interfaces & Apps`, `Systems & Data`, `Machines`, `Learn`.

## 4. Lint rules

`portfolio_claims_lint.py` reports each finding as `file: [rule] message` and exits 1 if there is any (2 on a usage error such as git being unavailable).

| Rule | Refuses |
|---|---|
| PC-00 | A file that cannot be read or is not valid JSON. |
| PC-01 | A missing or unknown top-level field, or a non-object top level. |
| PC-02 | A wrongly typed or malformed field, or a slug that differs from the file stem. |
| PC-03 | A `line` outside the seven lines. |
| PC-04 | A `status` outside the five statuses. |
| PC-05 | An evidence `badge` outside the eight badges. |
| PC-06 | A status other than `Live` with no `limitations` entry. |
| PC-07 | `Kernel-checked` evidence whose path does not end in `.pif`. |
| PC-08 | A `{{stat:key}}` token whose dotted key is not a scalar in `code/sites/data/portfolio-stats.json`. |
| PC-09 | An absolute, traversing or backslash path. |
| PC-10 | A path absent from the repository at HEAD. |
| PC-11 | A `{{stat:key}}` token when `portfolio-stats.json` is missing or invalid. The file is read only when some product has a token, so token-free products never depend on it. |

Not yet enforced (PF00 section 5.4 lists them; each needs data that does not exist yet): `Kernel-checked` requiring the claim chain to be on `main` (PC-07 checks only the extension), `Live` requiring a preserved or deployed URL, and README or landing-page numbers equalling the stats file.

## 5. Stats tokens

Any string in a product file may contain `{{stat:counts.packages}}`. The key is a dotted path into `portfolio-stats.json` (PF-003) and must end at a number or string. The site build substitutes the value; the lint only checks the key exists, so a renamed statistic breaks the build instead of printing a stale number.

## 6. Optional `docs` (PF-021)

A product that has a documentation site lists its pages in `docs`. This is an
optional field (the others are `screenshots`, section 7, `showcase`,
section 8, and `measuredAt`, section 9).

Each entry has:

- `slug`: lowercase words joined by dashes. It must be unique within the list
  and must not be `index`.
- `title`: a non-empty string.
- `source`: one of
  - a tracked `.md` path;
  - a non-empty list of parts `{path, heading?, sections?}`;
  - `{ "generated": "<generator id>" }`.
- `description` (optional).
- `sections` (optional): headings to select from the source.

The lint refuses all of the following:

- a malformed entry or a duplicate slug;
- a non-`.md` source, or a source that is not tracked;
- `..` in a path.

The page text always comes from repository files, so agents keep it current by
editing those files.

## 7. Optional `screenshots`

A product whose behaviour can be shown as a picture lists real captures in
`screenshots`. This is an optional field; omitting it renders nothing. Each
entry is an object with exactly:

| Field | Type | Rule |
|---|---|---|
| `src` | string | Repository-relative path to a tracked `.png`, `.svg`, `.jpg` or `.jpeg` file under `code/sites/products/data/screenshots/<slug>/` (the products site's asset root plus `screenshots/<slug>/`, where `<slug>` is the product's own slug). No leading `/`, no backslash, no `..`. |
| `alt` | string | Required, non-empty. What the picture shows, for readers who cannot see it. |
| `caption` | string | Required, non-empty. Says what is shown and any caveat (for example a synthetic font). |
| `width`, `height` | integer | The image's intrinsic size in pixels, so the page reserves space before it loads. |
| `commit` | string | Git commit (7 to 40 lowercase hex digits) the capture was made from. |
| `command` | string | Non-empty. The exact command that regenerates the picture at that commit. |

A screenshot must be reproducible: `commit` plus `command` is the recipe, and a
caption never claims more than the capture shows. The site build hands each
`src` to Forme's asset stages, which copy the file under a content hash, so
the page never links to an unhashed or external image. Each image carries a
committed identity sidecar `.<file>.id.json` (`{"logicalId": "<uuid-v7>"}`, as
for `.product` files) so two clean builds stay byte-identical. The page renders each
entry as a `<figure>` with `<img src alt width height loading="lazy">` and a
`<figcaption>`, scaled with `max-width: 100%; height: auto` from the site
stylesheet (no inline style, so a strict Content-Security-Policy holds).

The lint refuses all of the following:

- a malformed entry, or a missing `alt`, `caption`, `commit` or `command`;
- an absolute, backslash or `..` `src`, or one outside the allowed directory;
- an extension other than `.png`, `.svg`, `.jpg` or `.jpeg`;
- a `src` that is not tracked;
- a `commit` that is not 7 to 40 lowercase hex digits;
- a duplicate `src` within one product.

## 8. Optional `showcase`: a benefits-first landing page

A product may opt into a designed introduction without replacing its evidence,
limitations, documentation, commands or source sections. `showcase` is a closed
object with non-empty plain-text `eyebrow`, `headline` and `summary` fields,
plus `benefits` and `workflow` arrays. Each array has two to six entries; every
entry is exactly `{title, body}` with non-empty plain-text strings. Unknown
fields, wrong types and unbounded arrays fail both product validators. All
showcase strings participate in privacy/claims checks and forbid stat tokens,
as other authored product copy does. The renderer escapes all text.

The introduction keeps one page h1, adds accessible benefit cards and an
ordered build-to-delivery diagram, and uses the existing product demo/docs
links as calls to action. It adds no JavaScript, remote fonts or external
assets. CSS must remain scoped and responsive, retain visible keyboard focus,
and support the existing light/dark and reduced-motion behavior.

Forme is the first consumer. Explain static HTML, zero JavaScript by default,
route-specific interactivity, delivery from static hosts/CDNs, typed stages,
incremental work and inspectable artifacts. Scope zero-JS claims to static
output; optional islands can add scripts. Cache behavior depends on the host's
HTTP policy. Publish no speedup, cache-hit ratio or fresh Lighthouse score
without a measurement. Preserve the distinction between shipped output,
existing test infrastructure and future exhaustive release validation.

The first accompanying article explains this delivery contract with a
reproducible source-checkout build/check. Further articles and validation work
are separate, tracked increments and do not block this landing-page change.

## 9. Optional `measuredAt`: when the record's numbers were checked

A product page prints "As of <commit>, <date>" above its evidence and in the
At a glance strip. Until this field existed the stamp was site-wide: every
page printed the seed snapshot (`c4b6c10cded`, 2026-11-30, PF00 Appendix A),
including pages written two weeks after it.

`measuredAt` is an optional object with exactly two string fields:

| Field | Rule |
|---|---|
| `sha` | 7 to 40 lowercase hex digits: the commit on `main` the record's counts, statuses and limitations were checked against. Use the merge commit of the pull request that wrote or fully re-checked the record. |
| `date` | `YYYY-MM-DD`, that commit's date on `main`. Not earlier than the seed snapshot date, which is the stamp a record without the field falls back to. |

| Record | Stamp printed |
|---|---|
| has `measuredAt` | its own `sha` and `date`; the `sha` links to the commit |
| has none | the seed snapshot |

Rules for authors:

- Set or move the stamp only when the whole record was re-checked. Adding a
  `usedBy` link or a blog post does not re-measure anything.
- A record whose `timeline` cites a pull request dated after its stamp was
  edited without being re-measured; the products test suite refuses it.

Both validators (`model.ts` and `portfolio_claims_lint.py`, rule PC-02) check
the shape, the hex id, the date format and the seed lower bound. Neither
checks that the commit exists: CI checkouts can be shallow, so the id is
format-checked only.
