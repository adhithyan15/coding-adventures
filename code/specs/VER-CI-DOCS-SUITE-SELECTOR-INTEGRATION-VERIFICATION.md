# DS/VER backlog and selector warehouse integration — local verification

## Exact source and scope

This local stack starts at fresh `origin/main@493759559135b6e7918a314e9dc0a46404a3f1ed`,
one unrelated wasm-types commit after the prior main pin `625459e4`. The
task-owned branch carries four separate commits in order:

| Integrated commit | Source and exact preservation |
|---|---|
| `5a4ff79efa4e561556de41ea321526f0a098cc83` | The three docs blobs from reviewed `warehouse/ds-ver-backlog-reconcile-latest-main@80c3a53189ad6677d690a13b69a363ef4cc5e5b9` are byte-identical. |
| `daee5fccec6de943a07b281c0270ebd47282e2aa` | The spec blob from reviewed selector spec `b602de5420fdb36217ba2c4b87a93f2f5000887a` is byte-identical and precedes implementation. |
| `8b6777e8c80ef49c7d06d4878935b1e221d2d385` | All eight implementation/test/lesson/receipt blobs from reviewed selector implementation `381716063b5c44a12c74d8a53ed008ca7700b717` are byte-identical. |
| `d7d0998a1eaf3fbf537e9066e377b3222c53a065` | The sole metadata conflict was resolved as one `VER-CI-DOCS-SUITE-SELECTOR` row at durable warehouse status, retaining both corrected TypeScript rows. |

The four corrected graph DS/VER rows remain unique, and their receipt links
resolve. The docs reconciliation receipt remains historical evidence of the
pre-fix selector: its docs-only plan selected the three suites on old main.
The integrated selector's original receipt remains historical evidence for its
source branch. This receipt records the combined behavior on new main.

## Exact local gates

The clean integrated tip before this receipt was
`d7d0998a1eaf3fbf537e9066e377b3222c53a065` (tree `3d4fb1ed`).
Task-owned Go 1.26.1 and PowerShell Core 7.5.4 were verified against official
release SHA-256 values. From `code/programs/go/build-tool`, `go test ./...`
passed 21 package rows (log SHA-256
`451ec17ef4e9b5e683585fb47210ab2b5d190511ed43d93302cb9203bd43b691`),
and `go vet ./...` passed with no diagnostics. `lessons.py validate` passed
3,437 lesson shards and 15 quirks, zero problems. Boundary sync `--check`
passed, and corpus validation reported 210 cases and 328 validated files;
their log SHA-256 values are respectively
`7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`
and `7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`.
A separate status/link check found exactly one each of the four corrected rows
and the durable selector row, plus four present local receipt targets.

The current-source Go build tool ran normal orphan validation and emitted two
full-tree plans, with no skipped BUILD validation. Both discovered 6,536
packages and passed the 29 recorded BUILD exemptions:

| Control | Exact source/diff | Affected | Gate result | Plan JSON SHA-256 |
|---|---|---:|---|---|
| Integrated branch against new main | `d7d0998a` vs `49375955` | 78 | All 33 special jobs true because `ci-gates.json` itself changed. | `3d31e6bccf290bd6b4dc81417c3ca2718e829be65dbe7044f160e6f62572c864` |
| Docs-only incremental change | Disposable `4c760c9208ea918537566d60acb70e97a8e4aa2e` (tree `d7a0cdfc`) vs integrated `d7d0998a` | 62 | `unknown/products` and prerequisites remain affected; Linux OS, Windows OS, Forme release, optional Java/Kotlin/Dart build-tool conformance, and neural conformance false. | `719996dade8b77f02ec2b0d41f417601c143885db8fbe651dbf0676eaba2f2dd` |

The second control appended only a disposable comment to `VER-BACKLOG.md` in
a separate task-owned worktree. The source branch's earlier full-tree Forme
core, non-Forme Windows, FM02 direct path, and registry-self-change controls
remain pinned in its [bounded verification](VER-CI-DOCS-SUITE-SELECTOR-VERIFICATION.md).

## Boundary

These results establish local source identity, tests and plan selection at the
named commits. A selected job did not necessarily execute. No hosted CI,
native Windows run, SAT/global proof, PR, merge, or public release is claimed.
The integrated branch remains a warehouse item until separately released.

Independent review passed on exact staged integration receipt tree
`2d9f0c42ed82cffa2e44b757aaf663599bebd2dd`. The warehouse commit,
remote upload, and remote verification remain pending at this receipt revision.
