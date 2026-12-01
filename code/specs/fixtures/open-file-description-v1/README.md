# HOS04b open-file-description vectors v1

`descriptors.json` is the shared, language-neutral transition corpus for
[HOS04b](../../HOS04b-open-file-descriptions.md). The current published tree
had no HOS04b fixture to reuse; this is the first corpus at this path. The
existing HOS00 `historical-unix-v1/file-read.json` remains unchanged and does
not contain `dup`, `dup2`, or table inheritance operations.

The vectors contrast opening one object twice with duplicating one open
file-description reference. They also cover target replacement, self-`dup2`,
descriptor-table cloning, shared cursor advancement, reference-count release,
non-reuse of description IDs, failure atomicity, integer-token validation,
range/overflow bounds, and restore-and-continue suffixes. Invalid config and
snapshot examples cover constructor and state-integrity rejection. The fixture
models byte-count advancement only; it has no filesystem or process lifecycle.

The `schema.json` checks the fixture envelope and canonical snapshots. Semantic
validation still follows HOS04b, including operation-to-result counts,
unchanged-snapshot checks on errors, snapshot replay, and restore suffixes.

SHA-256 of `descriptors.json`:

```
1e8492d9d3ed374d4d29b70b03f30ee40bc02d618f0381e098fd336d015126cb
```
