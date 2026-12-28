# DS-PUBLISH-GO-MODULE-PATHS verification receipt

**Source:** `origin/main` `79c4c19b584464ba7b8a6a72a719b038bd97a867`. The assigned selection pin `3f6c538bd07474cc64805ee0fc56d3f50b78eb78` advanced by 16 Rust/spec paths; `git diff --name-only 3f6c538b..79c4c19b --` the seven Go package directories and `code/specs/data-structures-backlog.md` returned no paths. The audit reads files only. No `go.mod`, Go import, README, tag or public repository setting changed.

## Manifest and reference checks

`git ls-tree -r --name-only origin/main code/packages/go | rg '/go.mod$'` returns 628 manifest paths. Reading each manifest's `module` line and comparing it with `github.com/adhithyan15/coding-adventures/<manifest directory>` finds the seven paths below. Their exact `go.mod` blob IDs are pinned for review:

| Directory | `go.mod` blob | Distinct files mentioning declared path | Files mentioning monorepo-shaped path |
|---|---|---:|---:|
| `ed25519` | `6998a369f8d71f80a7ab6797fe2106ac8df19455` | 9 | 0 |
| `x25519` | `ae9fe6717eba8a1f750fe9db20f1021a14c12d15` | 7 | 0 |
| `json-rpc` | `039bab03d95b18ca06202d01450c0e4dc86678c7` | 19 | 0 |
| `json-serializer` | `63cf6e12ec2dc0a232656155eb7cc87c5691a903` | 4 | 0 |
| `json-value` | `beed8012688daee96cab93a9c1a0fbd48f987504` | 8 | 0 |
| `ls00` | `017c8dcb80d2e25f0f514bdb3283e3d6064ab6cb` | 3 | 0 |
| `rpc` | `697bffb101b8da5dda694199c4e90085772597ca` | 4 | 0 |

Each count is the number of **distinct matched files**, not the number of imports, from `git grep -l -F '<path>' origin/main -- code/packages/go code/programs/go code/specs`. The `github.com/example/coding-adventures/code/packages/go/{ed25519,x25519}` and `github.com/coding-adventures/{json-rpc,json-serializer,json-value,ls00,rpc}` declarations are searched individually; the negative control substitutes `github.com/adhithyan15/coding-adventures/code/packages/go/<dir>`. The scan excludes other repository areas and cannot prove there are no references outside them.

The source review also read the seven package READMEs, their `go.mod` requirements, and consumer manifests/imports in `chief-of-staff-channel-{crypto,store,epoch-activation}`, `ls00`, `json-serializer`, and `correlation-vector`. Those are internal source/local-replace consumers. The README paths corroborate the current spellings, but neither README text nor local builds establish GitHub namespace ownership, a mirror, a versioned tag, or Go proxy installation.

No Go unit/build/race gate was run: this change is a read-only naming/ownership inventory and changes no Go code or package metadata. Fuzzing and SAT solving cannot decide repository ownership or externally served module paths. The bounded checks are exact-tree manifest/ref inventory plus independent review and CI-S19 secret-pattern scan before the warehouse push; `gitleaks` is unavailable, so no result is claimed for it. Publication and any owner decision remain separate.
