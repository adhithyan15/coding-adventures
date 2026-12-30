# Optional build-tool direct-input selector verification

Status: independent correctness/security review passed exact staged tree
`462964a85c75582c815e973da7628cecb5a441d6` for warehouse-only
delivery. Implementation `7a72a6d827a917ce0affcb08dc4690cdc023f572` passed exact-history CI-S19 review and independent fresh remote verification; its scan SHA-256 `0ea9c2a439040f72e96a3911af9d4564e880350cbbf8ecf0ce16c1334c877131` contained only six generated Codex author/committer mail hits. Docs-only durable pin review passed exact staged tree `589bdb136cf4fbc0d5f75e252c4a49be72edea32`; metadata CI-S19/upload and final remote remain pending. Hosted CI and merge are unrun.

## Source and scoped change

The branch `warehouse/optional-build-tool-direct-inputs-current-main` is based
on `main@cd25f1c959038d253d99e8a5962073ce7cfae4cd`. Current registry
and test parent blobs are `8e8d6a34` and `eb68784f`; historical reviewed
source `warehouse/optional-build-tool-gates-main@672ebd9760e71a243b7311ac0d14b1dbbf498623`
is based on `6921e6017f0286f4c586b0ccbb96105e22ff87c2`.

The candidate deletes only the three optional Java, Kotlin and Dart
`packages` clauses in `ci-gates.json`. Their direct `paths` clauses and every
other registry entry remain unchanged; BUILD scheduling and workflows are not
edited. The current-context production `Evaluate` test checks a shared
source-input boundary and Java graph-only path with affected port packages,
empty-closure direct-port positives, and a copied historical-clause registry
that reproduces the old false positive through the same predicate.

## Executed local gates

Task-owned Go 1.26.1 and PowerShell Core 7.5.4 were pinned to upstream
SHA-256 `031f088e5d955bab8657ede27ad4e3bc5b7c1ba281f05f245bcc304f327c987a`
and `1fd7983fe56ca9e6233f126925edb24bf6b6b33e356b69996d925c4db94e2fef`.
On a complete nonshallow disposable source sim
`d132e4dc9d06b9f7556f34aa6ab03ae93f41dfad` (parent spec
`2c18e3d4928ea545455ac6c5d7f1ee7ce1ca4e17`, tree
`ab7fa059cffd7c5bcef229f0c8a1f15b25bc9293`), focused production
selector tests passed (log SHA-256 `9d506003`), full `go test ./...`
passed 21 package rows (log SHA-256 `cfe9c7b4`), and `go vet ./...`
passed (empty log SHA-256 `e3b0c442`).

The compiled global doc-shard check passed (log SHA-256 `66dbf6cd`), CI-S20
reported no new violations with inherited stale warnings (log SHA-256
`fc88cad2`), and build-tool source-input boundary sync passed (log SHA-256
`7f18a34b`). The exact-stack human-language corpus guard failed on the
inherited engram-docs comment-only mention (log SHA-256 `c1c2d85a`); this is
a release hold. A *disposable simulation only* merged source sim `d132e4dc`
with reviewed corpus fix `62a4ae10442c7fea45c9475d327f90254108954f`.
It resolved the two independent VER backlog rows without changing either
parent's selector or detector blob. Integration commit `d5b2cce048a4eff73479799836adc9b6a4111a3e`
(tree `6d26341b979e41978ca868d6d0680d46d9a72b7d`) passed all six corpus
tests (log SHA-256 `4e4c54e2`). This is not a merged fix or exact-stack pass.

## Normal validated planner controls

Every plan used the complete nonshallow tree, the normal Go build tool dry-run
and a direct `-diff-base` parent; all discovered 6,538 packages, passed orphan
checks and reported no fallback. The source sim's registry self-change plan
selected all 33 special jobs, with one changed/16 affected packages (log/JSON
SHA-256 `191bae79` / `94dcd28a`). A synthetic Java `Graph.java` source-only
commit `1c284d98` on the source sim found one changed/87 affected packages,
including Java graph and optional-port build prerequisites, but selected none
of the 33 special jobs; Java/Kotlin/Dart optional conformance were all false
(log/JSON SHA-256 `7a7a243b` / `980c1421`).

Direct Java source commit `5184e2f5` found one changed/10 affected and selected
only Java optional conformance (log/JSON SHA-256 `27be1ddc` / `b78ec198`).
Direct Kotlin source commit `e01e53d6` found one changed/11 affected and
selected only Kotlin optional conformance (`f4a1c75f` / `4e3e2058`). Direct
Dart source commit `5dbb89de` found one changed/four affected and selected
Dart optional conformance plus six existing Unicode17 conformance jobs
(Dart, Elixir, Haskell, Lua, Perl and Swift), with Java/Kotlin optional false
(`e5418700` / `73340f75`). These are planner selections, not executed port
BUILDs or native Windows runs.

A receipt-inclusive disposable sim `425a455146dc901933d589471be7d7c981d3983a`
(parent source sim `d132e4dc`, tree `6b33bcd233d955688c34b630e770c0ed03b76423`)
repeated the normal registry self-change plan: 6,538 packages, one
changed/16 affected, all 33 special true, orphan OK and no fallback
(log/JSON SHA-256 `b5ac2db4` / `94dcd28a`). The selector and test blobs
are identical to the full-Go-tested source sim.

Independent review passed the exact staged tree above. The implementation
warehouse ref was independently fetched at the SHA above, with exact source
blobs and trailers. The docs-only metadata sim
`c674013bd621c12c272c8182eb3b363cc6534fcc` has exact implementation
parent `7a72a6d827a917ce0affcb08dc4690cdc023f572` and staged tree
`71a7e48fd95e293305b01042668b1a897c7dbe07`. Its normal validated
plan found 6,538 packages, no changed package files/62 affected through
`unknown/products`, all 33 special jobs false, orphan OK and no fallback
(log/JSON SHA-256 `2c837384` / `22cb3104`). This is planner selection,
not an executed BUILD. Metadata CI-S19/upload and final remote remain
pending. No hosted CI, PR, queue request or merge is claimed.
