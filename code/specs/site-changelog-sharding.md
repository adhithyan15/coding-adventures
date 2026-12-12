# Sharding the Site Changelogs (products, landing-page, blog)

## Goal

Three site changelogs, using the mechanism from
[`lang-aot-changelog-sharding.md`](lang-aot-changelog-sharding.md), the bullet
entry shape from [`doc-shard-bullet-entries.md`](doc-shard-bullet-entries.md)
and the batch rationale from
[`remaining-changelog-sharding.md`](remaining-changelog-sharding.md) (every
sharding PR edits the same registry and guard lists, so they go in together).

Content PRs (a new product page, a landing-page change, a blog post that touches
the harness) each add a bullet or a section to one shared file, so four open PRs
against `code/sites/products/CHANGELOG.md` all conflict on the same lines. After
this change a PR adds one new file under `CHANGELOG.d/` and edits nothing
that exists.

## The three, measured

`newestFirst` and the mode come from where commits actually insert
(`git log -p` on each file), not from a neighbouring plan:

| document | mode | entries | recent inserts (hunk start line) | lines |
|---|---|---:|---|---:|
| `sites/products/CHANGELOG.md` | bullet | 57 | 7, 7, 7, 36, 81 (last five PRs) | 115 |
| `sites/landing-page/CHANGELOG.md` | heading 3 | 7 | 5, 5 (then the initial 60-line add) | 86 |
| `sites/blog/CHANGELOG.md` | bullet | 7 | none yet: created whole in one commit | 44 |

### products: bullet, not heading 3

The file is one `## [Unreleased]` over four `###` groups (`Added`, `Changed`,
`Notes`, `Security`) and 57 top-level bullets, with the newest 7 bullets sitting
directly under `## [Unreleased]` before the first group heading. A heading-3
split would give four shards, and the last five PRs would have kept editing the
same `### Added` shard (line 36) or `### Notes` shard (line 81): the contention
would be unchanged. Bullet mode makes every bullet an entry, so a PR's new bullet
is a new file. The `##` / `###` headings are not entries; they ride along at the
end of the preceding bullet's shard and return to the same place on rejoin.

`newestFirst: true`: three of the last five PRs insert at line 7, the top of the
list. The other two inserted under a group heading, but the headings are frozen
(nobody adds a group), so the top-of-list convention is the one a new shard
follows; a new bullet renders above the group headings, as lines 7-33 already do.

### landing-page: heading 3

Authors add whole `### <Kind> (<topic>)` sections, each with several bullets, at
line 5 (the top, twice in a row). Heading 3 matches that exactly: a new section
is a new shard that begins with its own heading. Bullet mode would split each
section's bullets into separate files and make an author write a heading-less
fragment. `newestFirst: true` from the two inserts at line 5.

### blog: bullet

One `## [Unreleased]` / `### Added` group of 7 bullets, no history beyond the
commit that created it. Bullet mode for the same reason as products (a single
heading group, so heading 3 yields one shard). The sample is the weakest of the
three: there is no insertion history, so `newestFirst: true` is the repo-wide
convention rather than a measurement.

### Below the usual floor

`MIN_SHARDABLE_ENTRIES` (10) says a document with fewer entries should not carry
a plan, and landing-page (7) and blog (7) are below it. They are included
because the request is explicitly to take these sites out of the shared-file
business and because all three are the same site family edited by the same
content PRs, but the floor test now takes a documented per-document override
(`SMALL_DOCUMENT_FLOORS`, 5) rather than being lowered for everyone, so a
document that is too small to matter still fails by default.

## Readers checked first

Every committed reference to each path was searched with `git grep` against
`HEAD` over the whole repository, in the short forms (`products/CHANGELOG.md`,
`landing-page/CHANGELOG`, `blog/CHANGELOG`) and the full `code/sites/...` form,
plus a sweep of `CHANGELOG` across `code/scripts`, `.github`, every site's
BUILD/BUILD_windows, verifier and README, and the build tool.

- No file names any of the three paths: zero hits for the three short or full
  forms outside the changelogs themselves.
- `code/scripts/portfolio_packages.py` and `release_gate.py` check
  `CHANGELOG.md` **or** `CHANGELOG.d/_meta.md` for packages under `code/packages`;
  sites are not packages, and both forms are already accepted.
- `code/scripts/portfolio_activity.py` ignores any path named `CHANGELOG*` and
  anything under `CHANGELOG.d/`, so activity counts do not change.
- `code/sites/data/portfolio-packages.json` only carries the generic string
  "missing CHANGELOG.md or CHANGELOG.d/_meta.md".
- The site `BUILD` / `BUILD_windows` files and `verify.ts` files do not read the
  changelogs. The build tool treats `CHANGELOG.md` and `CHANGELOG.d/*.md` as
  package-local metadata (no rebuild of dependents), so the move changes nothing.
- `products/data/*.product` and `pages/*.page` mention "CHANGELOG" only as prose
  about other packages.

So nothing reads a file that becomes generated and gitignored.

## Changes

- Three rows in `DOC_SHARD_PLANS` (`doc-shard-cli.ts`).
- The three monoliths added to `doc_shard_globs` (as `CHANGELOG.d/*.md`) and
  `tracked_doc_monoliths` in `.github/workflows/human-languages-books.yml`, and to
  the root `.gitignore`.
- `CHANGELOG.d/_meta.md` in each site telling authors to add a new numbered file
  and never edit an existing one.
- The per-document floor override described above.
