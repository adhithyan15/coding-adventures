# CI-S19 legacy shard migration gate: bounded verification

## Scope and source

The base is `main@ee48691e18c34f8da1386fcf86b0e6460a726f5b`.
CI-S19 policy blob `091813cd3d250d6ddb64fbe405cb60f2635acd14`
rejected every shard deletion; CLAUDE rule 12 blob
`c35a84db49070f5c6d620a3f9a0c390a7a1b6d11` requires a separate
byte-exact changelog migration. The strict doc-shard source blob
`eea8c3aebd2d8b7d35918d0f188c309190ccac6f` does not recognize
Go graph's old unranked bridge file. Its main Git blob is
`b6efa8c1ce4a2060222ea099d946f3281ede568f`; whole-file SHA-256
`bdf16b4da83fdf7f640ba8f9fc61f1845ae91be7a7b6e5a5fde5989a573218b7`.
The Go release branch's old preflight rejected that deletion (log SHA-256
`2ad5c1787d0b39fe6853b57f6da1af4f0facddfce7576b48353c7c576a073774`).

This P0 item adds a trusted-base migration manifest, a Python validator and
the CI-S19 preflight call. The manifest pins the old bridge path/blob,
duplicate `# Unreleased` wrapper, strict ranked replacement/body, original
monolith digest and newest-first order. A candidate cannot edit the manifest,
validator or CI-S19 policy to approve its own deletion. Ranked, `_meta.md`,
`BACKLOG.d`, unlisted and extra deletions remain blocked. The exception also
requires a separate historical migration commit whose strict shards join
byte-exactly to the original monolith and remain unchanged at the final head.
The migration commit's immediate parent must still contain both exact base
monolith and legacy-shard bytes, so intervening edits cannot be discarded.

## Executed checks

- Seventeen isolated real-Git regression groups passed, covering the valid
  wrapper-only transfer; ranked/meta/BACKLOG/extra deletions; changed old,
  wrapper, monolith and historical bytes; missing intermediate migration;
  wrong, embedded-duplicate and malformed replacement; candidate manifest
  and validator edits; malformed unused approval; an intervening monolith
  edit and an intervening legacy-shard edit; invalid UTF-8; symlink mode;
  and missing Git ref.
  Test log SHA-256
  `42569394853c29b634777fa46ba4fa15f9c5afdc03f08bcfa9ddbd7031105d84`.
- A disposable Go-first merge of the reviewed Go release branch
  `bedd88dbb178fd29e4a770ec9a834e82456efbd8` with simulated trusted
  policy commit `57604a816aa4bafd0f17dfb117214ac418f473f1` produced
  merge `b31f60edaa71a98449723fc64c919e51a8d1adcb`; the validator
  accepted the actual bridge migration and ranked replacement (log SHA-256
  `3ca9ceb5423de97ff977726a49164a9b4ec1d1f06343a5ea1afe51b651ed316f`).
  This sim is not an actual main merge or a release preflight.
- Ruff check and format, Python compilation, and an extracted 97-line
  CI-S19 preflight `bash -n` passed; extracted shell SHA-256
  `048bbaeaa6d483a8d8d9714c4444371d54df8a60f1d90ae1fb7f40a24d7730b3`.
  Node 24 compiled the doc-shard CLI with `npm run build` (log SHA-256
  `3ae55d42003d3c8e3611f99308b79bc65d1ec368cf61263dee7df7dec6b9f825`).
  Its global `--check` passed with an empty log. CI-S20 found no new
  violations (log SHA-256
  `85bcaf022b04623a9831e678ddd37a82242119251f430113ad570027475b9cb4`);
  inherited Rust/Mosaic stale baseline warnings remain. Boundary sync
  passed (log SHA-256
  `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`);
  corpus validation reported 210 cases/328 files and zero conformance runs
  (log SHA-256
  `7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).
- Disposable complete-tree policy sim `57604a816aa4bafd0f17dfb117214ac418f473f1`
  has tree `8c6ce307a2a16632dfc43957ebf58da2e9f73d0c`. The
  normal validated feature-only plan against spec commit `1290686bf47b6c1dd75f4090b7792f61f6556fe0`
  discovered 6,538 packages, found no package files changed, passed orphan
  checks and selected none of 33 special jobs (log SHA-256
  `55ec7dd310b473c87036ac9b8748bf1a1ce0812274a85652c3f64ff235ead2c8`,
  JSON SHA-256
  `5f325d48266ff05e8cc6783100f73082b5dd010b7dbd7b1ddafe2314808d2837`).
  Combined versus main reported repository-wide docs inputs, zero changed
  package files/62 affected, orphan OK and all 33 special jobs false
  (log SHA-256
  `218ec50b1a7f5f3ee549af4dad30f949eec7630aba8ab85e7c0e790a61139ee2`,
  JSON SHA-256
  `95b08c40546c787969584447ca972e32cdf63cda898cc1a5721b8a42ec6e545a`).
  Affected packages are a planning closure, not executed BUILDs.

## Limits and release state

These finite fixtures and one real-branch simulation do not prove all future
migrations safe or execute hosted CI. No SAT/SMT solver was used; a bounded
encoding of the fixture states is feasible, but no proof is claimed.
Independent correctness/security review passed at exact staged tree
`c68c57d53e24a049908f16bdb225e47f9e7e9ef9`. CI-S19 scan, remote
upload and the actual main merge remain pending. The Go Edges branch must
restack after this policy reaches main. The Java edge request still holds
the one-PR queue; this item makes no PR, publication or merge claim.
