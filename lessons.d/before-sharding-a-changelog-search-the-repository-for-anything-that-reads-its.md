---
category: Repo policy / workflow reminders
---

# Before sharding a changelog, search the repository for anything that reads its flat CHANGELOG.md

Sharding `forme-plugin-host`'s changelog (PR #22703) passed the doc-shard
check, its round trip and `tests/doc-shard.test.ts`, then failed the
`Forme release (windows)` job. `code/scripts/tests/test_forme_spec_map.py`
globs every `forme-*` package and reads `CHANGELOG.md` directly to confirm the
stable `## 1.0.0 — 2026-10-05` release heading is recorded. Once the flat file
was gone (it is only a generated, ignored view), the test raised
`FileNotFoundError`. The doc-shard tooling knows nothing about such readers.

Fix: the test now reads the changelog through a small helper that takes the
flat file if present and otherwise concatenates every `CHANGELOG.d/*.md` in
name order. This is the same rule `changelog_mentions` in
`code/scripts/release_gate.py` uses. Negative controls: removing the heading
from its shard, or removing `_meta.md`, still fails the test.

Before sharding a package's changelog, search for readers of the flat path:

```
git grep -nE 'CHANGELOG\.md' -- code/scripts .github '*.py' '*.ts' '*.mjs' \
  | grep -E '<package>|<glob that matches it, such as forme-\*>'
```

Also look for globs that match the package (`forme-*`, `chief-of-staff-*`),
not just its exact name. Teach each reader the sharded layout in the same
change, and run that reader's tests locally.
