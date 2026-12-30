# Python Graph NaN self-loop removal verification

Status: independent receipt-inclusive exact-tree review passed at `f025136a`;
release preflight pending. This is the main-rooted fix for
[#24352](https://github.com/adhithyan15/coding-adventures/issues/24352),
specified in `DT00-python-graph-nan-self-loop-removal.md`. Base is
`main@a9625f6f09e6bf73f5b7962adbda078a85f8a2dd`. The spec and byte-exact
legacy changelog migration are separate commits `c40c04bb` and `59a2af87`.

The adjacency-list `Graph.remove_edge` now checks both stored adjacency
buckets before mutation and deletes a same-bucket self-loop once. The matrix
path and public API are unchanged. Edge properties are removed after a
successful deletion, so a later re-add cannot recover an old tag. The source,
test, and rank-00180 shard blobs in the exact source tree `b5f8704e` are
`dd34c5b6`, `830008d1`, and `72b7a7b2`, respectively. Rank 00180 was free
in current main, relevant warehouse branches and open PR file lists at review
time; it must be rechecked before push.

## Bounded package evidence

- A test-owned integer-slot edge/property map, separate from either Graph
  representation, checks 1,024 four-label edge masks in each representation,
  removal and re-add without stale properties, and 128 seeded 64-action byte
  histories. Direct cases include `None`, a reused NaN, distinct NaNs,
  equal-key labels and equal-rendering labels. The same acceptance predicate
  rejects fabricated extra/stale edges and stale properties. Missing-edge
  `KeyError` tests snapshot nodes, graph/node properties and edge state before
  and after the call.
- Official graph BUILD and coverage passed 175/175; log SHA-256
  `34c2058b8c9fc665bbac528e1350d678cb9d9d01784cc2ab5212c2fec75b7b36`.
  Coverage was 96% total and 97% for `graph.py` (report SHA-256
  `e84de0405e3f571ec72ae3cb0536e76e15a4a605e4354bcdd15d45438bf56598`).
  Ruff check/format and strict source MyPy passed.
- Replacing only `graph.py` with old-main source fails three new
  adjacency-list tests, including the finite and replay models (log SHA-256
  `532cd23987bd22666145cab4e241831a46a7125062a0af287145c1d0e89c3c23`).
  A separate executed old-source probe shows the partial deletion and stale
  tag reappearing on re-add (log SHA-256
  `3bd298315a4ce8ab4feb3e867a64b94c399c3c80922775eb5ead1003a110de8a`).
- A noneditable wheel SHA-256
  `f9a3c14b7368027739e53693e03660d0ccb958153f7f3efa2a4637a4740ebf26`
  installed in an isolated environment passes an external consumer for both
  representations, imported from site-packages with `PYTHONPATH` unset
  (consumer log SHA-256
  `b2a8f1e120f5cc01f263335557c458f92e18cf6b3a9e20ae615ef8bce6051069`).

This finite evidence covers the specified Python key behaviors, not every
hashable label or concurrent access. SAT encoding was not useful for dynamic
Python hash/equality and property objects; no solver proof is claimed.

## Exact-tree repository and release evidence

The clean complete-tree source sim `ae0a8653` has tree `b5f8704e`.
Compiled global doc-shard check passed with empty log SHA-256
`e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`.
CI-S20 passed with no new violations and inherited baseline warnings (log
SHA-256 `556f548f7c9a490226bb3cca08afc3f907882a9244fca351d3ee45461766cb71`).
The canonical `build_tool_conformance.py sync-boundary --check` passed (log
SHA-256 `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`).
The exact-main corpus guard has one inherited engram-docs comment-only
classification failure among four tests (log SHA-256
`4798dada292cc7b46862967eb6608018aefc40627529ccffb6cb769af1175450`).
The reviewed `warehouse/corpus-comment-only-main@62a4ae10` is a release
prerequisite: disposable clean merge `950f90db`/tree `8f1506ef` passed six
corpus tests (log SHA-256
`55704131812256c43d676e16d4ba1c238780e1d1df67582f344b16102c5e47be`).
That is integration evidence, not a merge claim.

Normal validated feature-only planning against migration parent `59a2af87`
found 6,539 packages, one changed and 206 affected; orphan checks passed and
all 33 special jobs were false (plan/log SHA-256
`9f6aefbf62d4e0f7c38d113a9ee3a3de25fa65393bc1be073ef5362e887ef9dd` /
`ebf3c89de27bb0fcaff7ce50f76d4ceecd4292cfc611d8b38f1ab23b3f41d51c`).
The combined plan against original main found 6,539/two changed/214 affected,
with only human-language-corpus true (plan/log SHA-256
`40c2f0acc5eb1d495578112418e8836ef083c21eb79b0ad57e68b0ef469867de` /
`d276d71a5fa16757ba514878413c96328021cf1752528db239f38185181b78e7`).
The disposable corpus-fix combined plan found 6,539/two changed/271 affected,
with contracts-adj-stdlib and human-language-corpus true; the other 31
special jobs were false (plan/log SHA-256
`1f9668fc33bdd7f1869ac865770387641aed1ee52ccb8a6af7ce0328e92c6ec0` /
`23687f5da7f94c4f527c4e9fae8998cee36ea3bff037e688573ec53c5073c1a6`).
These plans describe CI selection, not execution of those jobs.

Independent source+shard merge-tree checks with queued Python cycle
`648d171b`, articulation `07e1144b` and corpus `62a4ae10` returned clean
trees `6b002674`, `50df16fa` and `8f1506ef`. The release request should
name the corpus and Python cycle branches as `after:` prerequisites; no PR
or hosted CI result is claimed here.
