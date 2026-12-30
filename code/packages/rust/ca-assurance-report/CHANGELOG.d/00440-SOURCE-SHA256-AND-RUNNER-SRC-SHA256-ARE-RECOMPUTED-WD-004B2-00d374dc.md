- **`source_sha256` and `runner.src_sha256` are recomputed** (WD-004b2).  `lane_loader::source_tree_digest`,
  `runner_root`, `binding_source`, `SourceKind`.  Per-lane rules (python `*.py`, `*.pyi`, `py.typed`; typescript `*.ts`
  except `*.test.ts`; go `*.go` except `*_test.go`), the walk reaches its root under the loader's path rules and
  examines every entry with `symlink_metadata` before its name (links are refused even under a skipped name), skips
  non-regular files unopened, refuses non-UTF-8 names, and is bounded (depth 32, 8 MiB a file, 4096 files, 64 MiB in
  total).  The checked-in digests written by the Python, TypeScript and Go runners are reproduced exactly.  Readiness
  is ten checks (`source-fresh`, `runner-source-fresh` added); the unclaimed list is three.  New load codes
  `source-tree`, `stale-source`, `stale-runner`; the loader's sandbox word is now `absent`.  Still open: the
  check-to-open window (documented), junction and reparse-point tests on a Windows runner, the sandbox.

