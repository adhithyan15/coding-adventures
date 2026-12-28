---
category: BUILD files & dependency management
---

# A green PR does not show that a TypeScript consumer builds from a clean checkout

A PR build runs in a workspace where other packages' BUILDs have already left
`dist/` and `node_modules/` behind. #23913 pointed `directed-graph`'s plain
`import` entry at `dist/`, passed CI, and broke 102 consumers that link it by
`file:` and never build it (#24070).

Before changing a `package.json` entry point or adding a `file:` dependency, run
`python3 code/scripts/check_ts_file_deps.py` (CI-S24). It reads manifests and
BUILD files only, so leftover output cannot satisfy it. `--report` prints every
finding. After `--write-baseline`, `git add` the shards: only tracked files are
read. To judge a behaviour change, build the consumers after removing ignored
output; the metadata check does not execute anything (#24083 part 2).
