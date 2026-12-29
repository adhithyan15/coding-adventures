# Go GraphSnapshot.NeighborsIterator — bounded local verification

## Source and scope

Base: independently verified `warehouse/go-graph-nodes-iterator-main@8ba0320736e5d7d14b40319ff4dacfe1c5e2d500`.
The reviewed P1 planning commit `de38442b8c1d88703867e0e2b741532aaf6059bf`
and DT00R spec-first commit `9a1b60ae3896771aec978876181f85867c7ecaab`
precede source. Fresh main was `d93943b19d2ac17868d326181dfe52893d71da02`.
`graph.go` blob `072f5f7f02636c1566eed3cbc567343cb478dad0`
remains byte-identical to main. The opt-in snapshot read delegates once to
existing `Graph.Neighbors`, wrapping its owned sorted slice in the existing
copyable `NodeIterator`. Ordinary `Graph` and owner mutation APIs do not change.

## Local evidence

- Official Go 1.26.1 Linux amd64 archive SHA-256:
  `031f088e5d955bab8657ede27ad4e3bc5b7c1ba281f05f245bcc304f327c987a`.
  Focused `go test -run SnapshotNeighborsIterator -count=1 ./...` passed.
  Tests enumerate 8 node-presence × 64 potential edge masks per representation
  over empty, NUL and ordinary labels; some masks collapse to the same graph
  when an endpoint is absent. A separate adjacency map supplies lexical
  neighbor order. There are 256 fixed seeds × up to 64 operations per
  representation, replayable fuzz bytes, and skipped/stale outcomes rejected
  by the same predicate as positive reads. Distinct reader goroutines and a
  writer wait at a shared ready barrier. The prior detached snapshot stays
  stable; the post-response snapshot respects real-time order. One iterator
  pointer is never advanced concurrently. Full Linux `BUILD` passed vet, race, build and all fuzz lanes including
  the new 512x target (log SHA-256
  `c4b34c59dd9463d35760a9ec839653e3903b40a420b64abf1e30bb7baaa08859`).
  An explicit uncached `go test -race -count=1 ./... -v -cover` also passed at
  96.3% graph statement coverage (log SHA-256
  `11f5575209749b82367904588df10e0d121fc5d13afb1471f7646155f3a8f164`).
  `BUILD_windows` contains the same new fuzz command but has not run on
  native Windows.
- The package-owned `verification/check-external-consumer.sh` copies its
  `main.go.txt` fixture into a fresh local module, disables workspace/network module resolution and runs tidy,
  readonly vet and readonly run. It covers both representations, copied
  cursors, pre/post writes and missing-node errors. Fixture source SHA-256
  `0e6d8f8e3419dd6a361d5b3560e73ed66a37674954ce1541bbd4136cdad31374`;
  script SHA-256
  `423ac4a911cc3614a455dbc76650a011d1b158c7fcbc47a748d2a27a5c45420e`;
  PASS output SHA-256
  `4d4f7f21ad194045774d63fabe5a3bc731cb8a50cc44db61704164b1caa4a347`.
- Strictly compiled `doc-shard-cli --check` passed for the Go graph and all
  registered documents. The rank-160 shard filename carries the eight-hex
  SHA-256 of its first heading line (`132d336d`). CI-S20 reported no new
  violations (log SHA-256 `ee6273696508e0ddcb3dea15277288e3655b7f541eb228894f4f4759a6453ab5`).
  `sync-boundary --check` passed (log SHA-256
  `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`);
  `validate-corpus` reported valid, 210 cases/328 files and zero conformance
  runs (log SHA-256 `7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).
- Disposable complete-tree sim commit `be03abb165d47bc8c4fc3f81f7e361ec33490f8c`
  (tree `874f1a34a5a86594fc101c09bea6a4836a5dfd53`) held ten changed
  paths before receipt plan pinning. Normal validated Go `-emit-plan` with
  `-diff-base 9a1b60ae` discovered 6,537 packages, marked one changed/three
  affected, passed orphan checks and selected only `build-windows-recipes`
  among 33 special jobs, because `BUILD_windows` text changed. This is
  package planning, not three BUILD executions or native Windows execution.
  Feature plan log SHA-256 `65173f3b7205e75ea146d603f6d4b0e588b3c77a3361528f0ff9791b21758976`;
  JSON SHA-256 `4bbab43f7141e245d72a166a33b8c7af705e2579b05e7f3bba21ad1f46299a93`.
  With `-diff-base d93943b1` (main reconfirmed after validation), the plan
  discovered 6,537 packages, marked two changed/11 affected, passed orphan
  checks and selected only `build-windows-recipes` and
  `human-language-corpus`; the latter reflects stacked repository-input
  documentation history, not this feature-only diff or an executed corpus
  build. Combined log SHA-256 `837b0317fd5c73d1d3102ab1aec3333174a3799d7a2535c7c4a58b99e60085c9`;
  JSON SHA-256 `a309a9d56f3b891ae21107ef8e505349b893c9bcf9e8b69e8a736f18bb8a9c73`.
  Independent correctness and security review passed at exact staged tree
  `92f7f82b93469fc54d330db370d773661a4fc799`; warehouse upload and
  remote tree/blob verification remain pending.

## Bounds and release state

The finite model, replay and race-enabled schedule are bounded checks, not
proof of all graph states, schedules, fairness or cache behavior. Finite SAT
encoding of edge presence and cursor transitions is feasible, but no solver
has run; the independent model is the executed bound. No native Windows,
hosted CI, PR, publication or merge claim is made. No second release queue
request is made while the Java edge release is active.
