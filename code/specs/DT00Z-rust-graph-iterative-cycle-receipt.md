# DT00Z Rust graph iterative cycle receipt

## Scope and source

The branch starts at `main@93c0da19644d1ab6e2aac18d2c34ccf708b070b8`.
The planning and spec commits precede a separate byte-exact Rust graph
changelog migration at `94f2ddb79285812a5e12403b389eaed2747d1d4e`.
The feature changes `has_cycle`'s private walk to explicit neighbor-index
frames. Public Graph storage and APIs are unchanged. The eight package paths
in the complete-tree source simulation `5f0f5833e82c89be2a761ee8bb89f7acc6a9e022`
have tree `13b15d16d2ec898130ae43ec985cf126b7408bd0`.

## Executed local evidence

- `cargo test --locked -p graph -- --nocapture`: all groups pass, including
  1,024 five-node simple-edge masks per representation, 256 × 16 seeded byte
  histories per representation, direct self-loop/zero/delete-readd cases, and
  the 12,000-edge list chain. Log SHA-256 `ec4419cb4ff4fee22dc804b7ecd892887e12cf83d73e45e5fb244fdca2fe4d0e`.
  The expected answer comes from a test-owned union-find edge model; fabricated
  skipped and extra outcomes fail the same acceptance predicate.
- Clippy `--locked -p graph --all-targets -- -D warnings` passes; log SHA-256
  `2d8d46dab71426f9d73127ad99c934d523f875a7c939c3719bbdac592e93bb49`.
- On Linux with a 256 KiB subprocess stack, the source-pinned recursive
  predecessor aborts (exit 134) and the iterative source completes (exit 0)
  on the same 12,000-edge list chain. Log SHA-256
  `6c7db5d85200374d1d553af4b363851ebbc43a351309d239de22b0186d31c890`.
  This is a controlled depth observation, not a claim about every platform.
- An isolated copied-source crate, consumed by a second Cargo package with
  `--offline --locked`, passes both representations, zero-weight and self-loop
  presence, cycle insertion and deletion. Log SHA-256
  `228aa8ad4c57f75b3fdfdd5d23dd28a539a40caa8afcb13181e722474c5d1930`.
- Compiled scoped and global doc-shard checks pass with empty logs (SHA-256
  `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`).
  CI-S20 reports no new violations, 663 shard directories (log SHA-256
  `434e5fdbc9df6223021a310fa77daeee7554c7346f9a4ce9fa194b7ffa4a504b`).
  Boundary tests pass 45/45 (log SHA-256
  `f45958d98076a0bfdff1e4c374185239caa7413aefde34737bf2465bc1b106cc`).
- A normal validated full-tree feature-only plan against the actual migration
  parent `94f2ddb7` discovers 6,538 packages, 1 changed and 992 affected,
  with orphan checks OK. Eleven of 33 special jobs are selected: Windows OS
  suites, ADJ stdlib, capability cage, D18F/P/Q/T, Mosaic grammar, neural
  conformance, Rust grammar and SAFEX Rust qualification. The VOS/tool
  dependency closure is a current repository input. Neural conformance is a
  known optional-lane package-clause false positive pending the separate NN49
  direct-input fix. Selection is not evidence that those jobs executed.
  Log/JSON SHA-256 are `f738fbd8b938d4a0dc10cf94562b3e792d8549b64bce776380554ec9aa3d5653`
  and `8aa4722b574bb8b4a77845967bcbd45a53263b0a4e8c786f564154ff1a3274c5`.
- A normal validated combined plan against actual main
  `93c0da19644d1ab6e2aac18d2c34ccf708b070b8` discovers 6,538 packages,
  2 changed and 999 affected, with orphan checks OK. Twelve of 33 special
  jobs are selected: the feature-only eleven plus human-language-corpus from
  earlier branch metadata. Log/JSON SHA-256 are
  `6a4237759d42dd71c9a41d619c45f5e7756d9e41ffa9dd8aa0fc7e9e05e007dd`
  and `3b81d78b8338bcd347a5e4925e6816b4e6dbab8f2f0fd4cd2e68e82b31a42379`.
- A separate disposable selector simulation put the reviewed NN49 registry
  blob from `warehouse/neural-conformance-direct-inputs-main@725a41fe` on the
  migration parent (`83764727`), then applied the identical eight package
  feature paths (`ec61fd1f`, tree `371dbe6b`). A normal validated plan versus
  the simulated selector parent still finds 6,538/1/992 and orphan checks OK,
  but NN49 is false and only 10/33 special jobs remain true. Log/JSON SHA-256
  are `4bfb069c7af0bbab2d90a07064b08594514a99c8df06f1ac5c506e447fea119a`
  and `5f185dbc8322404d860aa02bb2a698b591e3b70f9f708b5e4286c8fcef187f6d`.
  This does not replace the exact-stack plan or claim the selector merged.

## Outstanding release evidence

The exact-stack corpus guard fails on the inherited comment-only
`engram-docs` mention (log SHA-256
`9fd0cb2e3aa96f3b27a27749dab24b62df680d228c98059b45822e3105d365df`).
The separately reviewed corpus classifier has not merged into this parent.
In a disposable merge simulation of exact source commit `5f0f5833` and
remote-reviewed corpus fix `62a4ae10`, merge commit `c5bb3797` has tree
`69680cb8`, retains the exact Rust graph source blob, and the corpus guard
passes 6/6 (log SHA-256
`512f194b2a1778388b94f609df0d2f5d8157b060de3ae2937214ab2ae962b125`).
This is integration evidence, not a merged-branch or exact-stack pass.
CI-S19, hosted CI,
PR and merge remain pending. `BUILD_windows` is an unchanged recipe; no native
Windows execution or SAT proof is claimed. This branch is warehouse-only.

Independent correctness/security review passed at exact staged tree
`901ecd898b025885a639fcc01b7de759ea795135`. CI-S19 exact-history/security
review passed for implementation `8c158e07b0f5c3956d10bc7c5c3c6ee045de7a80`;
the generated-author scan hit log SHA-256 is
`1a0a211caa5e869910ae6757460ef608a1a0775397b4eccaa2c6770e9ce49530`.
Independent fresh remote fetch verified the same implementation SHA and reviewed
tree. A disposable docs-only simulation `ecab37fec87ab801fdd2680ca574039aec252cba`
has the implementation as its exact parent and pre-plan tree `685465ee1aa7a7220f49d183f18a22c429d6d988`.
Its normal validated plan finds 6,538 packages, no changed or affected package,
all 33 special jobs false, and orphan checks OK. Log/JSON SHA-256 are
`6d1a54a224054926f6d04d99ad354ce8ca93405b8fa788fcba1c3cdc35be3483`
and `02cbc721d425b4730477890ddf1c34bcb63914a1d89320592e4162330fa8e3d8`.
The final metadata commit and fresh remote check remain pending.

Independent metadata review passed at exact staged tree
`3626fccc3c7ab34927a29d2fef3c947a9acbf762`; final CI-S19 and remote
verification for the metadata commit remain pending.
