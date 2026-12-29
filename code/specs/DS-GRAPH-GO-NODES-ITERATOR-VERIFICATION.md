# Go graph snapshot node iterator verification

## Source and scope

DT00Q was committed first at `1143c28b` on main `62178406`. The separate
byte-exact Go graph changelog migration is `fedc4bf24`, followed by reviewed
bridge normalization `64863d7a`. The migration rendered the old monolith
byte-for-byte. The normalization moved the old `bridges.md` bullet bytes
(SHA-256 `9dfcedbf60627bae0ccf406f251e4b905ccd33752549e6572fd36437023acd90`)
to rank 140; it removed only the duplicate `# Unreleased` wrapper required by
the strict bullet-shard format. The full old blob `b6efa8c1` remains in its
parent Git tree. This feature adds rank 150 and does not edit `CHANGELOG.md`.

The opt-in `GraphSnapshot.NodesIterator()` copies the representation's node
order into an iterator-owned slice. `Next()` returns `(label, true)` for valid
nodes, including the empty label, and `("", false)` at and after exhaustion.
Each construction owns a cursor; copying an iterator value forks its cursor.
One iterator handle is not safe for concurrent advancement. The sequential
`Graph` API and the existing edge iterator are unchanged.

## Executed checks

- Official Go 1.26.1 Linux toolchain tarball matched the go.dev SHA-256
  `031f088e5d955bab8657ede27ad4e3bc5b7c1ba281f05f245bcc304f327c987a`.
- Linux package `BUILD` completed `go vet`, `go test -race ./... -v -cover`,
  `go build`, all existing bounded native fuzz targets, and 512 executions of
  the new iterator fuzz target. The full log SHA-256 is
  `4030d5f299ba9835bbdbba161da2ca0f1f30f9fa91d106520efa4d8d7804ec85`;
  the race-enabled test reported 95.9% statement coverage.
- An independent registration-order model checked 16 label-presence states per
  representation, 256 seeded 64-operation histories per representation, and
  checked-in replayable fuzz byte seeds. Direct cases covered empty/NUL/Unicode
  labels, list lexical versus matrix registration order, deletion/re-addition,
  copied/fresh cursors, early stop and repeated exhaustion. The same sequence
  acceptance predicate rejects executed skipped-node and stale-order mutants.
  Real goroutines traverse distinct cursors from a detached snapshot while the
  owner mutates; a completed write precedes a later snapshot read.
- An external Go module with a local package replacement compiled and ran
  under `GOWORK=off GOFLAGS=-mod=readonly`; it checked both representations,
  copied cursors, empty labels and owner mutation after snapshot. Consumer
  source SHA-256 `c7ce5f16a426244598b7a4f874ff7ab24ecaa041461c8cd2e5aa1fb6b158decc`,
  module manifest `3f3abb15dc91696f5464c7e9ec50d096b963f16a485076ed534c8b31abe2a682`,
  output log `b77af675daf2aedbfe152ac5b0cfe5858cd3e9b4666deb308fbc74eba67e32c0`.
- Strict compiled scoped/global document-shard checks, CI-S20 changelog policy,
  `sync-boundary --check` and the 210-case/328-file build-tool corpus passed.
  `BUILD_windows` has the same bounded fuzz command, but no native Windows
  execution is claimed.

## Full-tree selector plans and limits

The disposable full-tree source candidate commit `4c46baee` has tree
`812c2bba`, byte-identical to the initially staged eight-path candidate.
Normal orphan and BUILD-file validation remained enabled. The feature-only
plan against bridge normalization `64863d7a` discovered 6,537 packages and
reported one changed package and three affected packages (the prerequisite
closed planning set, not three executed BUILDs). Only
`build-windows-recipes=true` among 33 special jobs; that is expected because
the `BUILD_windows` command text changed. Optional Java/Kotlin/Dart/neutral
build-tool and NN49 conformance remained false. The `feature-plan.log` and
`feature-plan.json` SHA-256 values
are `99e13abd15ea089469145f1c30c39a37759580dad0f7ebf7d1da6d1c8b9a8b36` and
`101669d3e55684a3a283d3c00f71c63bf35a310df559fa3797092d078ad5ee5c`.

The combined plan against refreshed main `d738c664` discovered 6,537 packages,
with two changed and 11 affected. It selected `build-windows-recipes` and
`human-language-corpus` only; all other special jobs, including optional
build-tool/NN49, were false. The refreshed-main `combined-d738-plan.log` and
`combined-d738-plan.json` SHA-256 values are
`744864d15093587d333a9f212332474ede1698ae990f6f1658191c5803ebf3e5` and
`3e98d6f0de2edbf1fea5d517805ddd6c9c3bbcecf5f739360c0d2a090142e9fb`.
Both plans passed normal orphan validation. This receipt-only plan account
changes no package or selector path from the simulated source tree.
Main's change since `4d9506d9` adds unrelated Rust changelog plan/ignore
entries to shared metadata. It has no Go graph, DT00Q or backlog path overlap;
the pending branch and `d738c664` merge cleanly by `git merge-tree`.

Independent correctness/security review passed for exact staged tree
`e2771f83c3426bdeb6d235cda253f846aeea90aa`; the only later edit is this
review-status sentence. CI-S19 and durable remote verification remain pending.
A finite SAT encoding of a cursor and a small immutable slice is
feasible, but no solver was run. Finite model, fuzz and threaded histories do
not prove all schedules or race freedom in arbitrary clients.
