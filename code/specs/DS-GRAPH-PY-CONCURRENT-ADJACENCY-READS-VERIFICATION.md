# Python ConcurrentGraph adjacency reads: bounded verification

## Lineage and scope

The separately reviewed [DT00V contract](DT00V-python-concurrent-graph-adjacency-reads.md)
was committed at `a360d3d4d94dfa43fb6e97cea3f28a3cfee30273` after P1
planning commit `feb90b7c996498c5b4442bd99a003f9e5962cced`. Its parent is
the independently verified owner stack
`warehouse/python-concurrent-graph-current-main@4587ad18cfe703eb9eee7f9b4664c21d44fed3ec`;
fresh main at selection was `ee48691e18c34f8da1386fcf86b0e6460a726f5b`.
Ordinary `Graph` is unchanged. The owner adds three exact-string-validated,
one-lock read delegates for neighbors, weighted neighbors and degree. Missing
valid nodes retain ordinary `KeyError(node)`; weighted dicts are detached.

## Local evidence

- Direct both-representation tests cover ordinary Graph parity, missing error
  arguments, callback-bearing str-subclass rejection before lock, isolated
  node, zero-weight matrix sidecar, self-loop degree one and caller-dict
  mutation. Independent `SequentialSpec` derives neighbor collections and
  degree from its canonical weighted edge map without calling graph neighbor
  APIs. The test enumerates 729 three-node pair states per representation
  (absent/zero/two, including loops), seeded 64-byte replay, a fixed 64-run
  native fuzz corpus, 16 five-call mixed real-time histories per
  representation and an executed response-before-invocation stale-read
  negative. Positive and skipped/stale model outcomes use one predicate.
- Ordinary CPython 3.13.17 `BUILD` passed Ruff, format, strict mypy, the graph
  tests and 80 concurrent/history pytest cases. Overall source statement
  coverage was 97%, including 100% of `src/graph/concurrent.py`. Exact BUILD
  log SHA-256:
  `fe37f6c37e720e422eab3952e2bfb581f834247f5654e93849d3a5e9758041f6`.
- Actual CPython 3.13.17t reported `Py_GIL_DISABLED=1` and
  `sys._is_gil_enabled()=False`. Its selected gate passed 61 tests, including
  the new mixed real-time and stale-read checks. A non-editable wheel installed
  outside the checkout passed a both-representation API consumer covering
  zero weight, self-loop, detached dict and missing error. Wheel SHA-256 was
  `9d8875973f18a41030af770c7a97128e88889f6f0c51534ce9d2aea21dae9f04`;
  script SHA-256 was
  `415c88b8b65463592af3b4fc812b04605e3b479661b7d29509c8a7cc69fb9a86`;
  exact free-threaded gate/consumer log SHA-256 was
  `bdb17f4c4373af90760a358509e9dfbd0ee918cdc1b67c2a19fd484ea2250fdc`.
- `BUILD_windows` is a separate unchanged recipe reviewed as text on Linux;
  no native Windows execution is claimed. On exact complete-tree feature sim
  `fb7430e8659a1934bbd0f5c324118c0f3174f64f` (tree
  `85a143dff415ea005a53ae9439f73a138ce001b4`), compiled scoped and global
  doc-shard checks passed with empty logs (SHA-256 `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`).
  Boundary sync passed (log SHA-256
  `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`);
  corpus validation passed its 210 cases across 328 files (log SHA-256
  `38b10fbd2ea821e9faaec324666d34cb2885bc6a1fe7713d44bacba1e0f716c5`).
- A normal validated feature-only plan at sim `fb7430e8` against spec parent
  `a360d3d4` discovered 6,535 packages, one changed package and an affected
  closure of 206. Orphan checks passed and all 33 special jobs were false.
  Log/JSON SHA-256:
  `c15b1178d83df6b4868f5c6ab3ca8ad03a547bd8fda75126ab3b5e2e836098ee` /
  `06db47371c5cc2a85313f5d170aff21b5eb74baa61049bb678808b6e8ce6f228`.
  The separate normal combined plan against main `ee48691e` discovered
  6,535 packages, 15 changed packages and an affected closure of 262;
  orphan checks passed and all 33 special jobs were true because the inherited
  owner stack changes the selector registry. Log/JSON SHA-256:
  `8d003cf47c368b1de56cd5e71a1a127f7938c6a72ce8ed4a3499c9457cb502cc` /
  `29169e4e3166d008469cf0d1ed9ffe4b1fe7059bc498533402b32d60e295d1b0`.
  These are plans, not executed package builds or hosted CI.
- The unmerged owner stack lacks the current-main CI-S20 policy and baseline
  files, so CI-S20 was checked only on a disposable clean integration merge:
  commit `9bc422021947de7a01b235b606089ee0349a1d89`, tree
  `f19bfcbcf9678604ae66663588748c1dafed7c9a`, parents exact feature sim
  `fb7430e8659a1934bbd0f5c324118c0f3174f64f` and current main
  `ee48691e18c34f8da1386fcf86b0e6460a726f5b`. The merged tree equaled
  `git merge-tree --write-tree` with no conflict. Current-main CI-S20 reported
  no new violations; its log SHA-256 is
  `f24b86d867f51a801cd29642fb027b4253c8aa65ddfbefc07207022c0c3f1a73`.
  Existing Rust/Mosaic stale-baseline warnings remain in that integration
  output. The release branch still requires a fresh restack after its
  predecessors merge. CI-S19 history/security and warehouse remote
  verification remain pending. Independent correctness/security review passed
  exact staged tree `1146fc51e1ce5711699e5eeb27055f314df4df00`.

The finite model and actual GIL-off schedules are bounded checks, not proof
of all states or schedules. A finite SAT encoding of pair presence, selected
weights and read order is feasible, but no solver ran. No hardware cache
effect, hosted CI, PR, publication or merge is claimed; this branch remains
stacked until predecessor merge and release restack. No second queue request
was made while the Java edge release remains active.
