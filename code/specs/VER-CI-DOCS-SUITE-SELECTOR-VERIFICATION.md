# VER-CI-DOCS-SUITE-SELECTOR local verification

## Source and scope

Base: `origin/main@625459e45b2a7abb5336b0d571b3585476303be6`.
The spec-first commit is `b602de5420fdb36217ba2c4b87a93f2f5000887a`
(tree `6867d015e1b12eaf42172a19f193250ee92ea2de`). The candidate changes
the Go build tool's CI gate impact calculation, typed registry validation,
three opt-in gate declarations, tests, registry documentation, and one lesson.
It does not change any package BUILD, workflow, package source, or the emitted
prerequisite-closed `affected_packages` scheduling set. Unmarked gates retain
their previous affected-set match. The registry self-change intentionally
selects every gate on this branch.

## Local source gates

Go 1.26.1 `go test ./...` passed all 21 package rows; exact log SHA-256
`f0005d2a9f0f6068c9a3b65331f59f7c65824cbfcf28120becfd6933e2e7a316`.
`go vet ./...` passed with no diagnostics (empty log). PowerShell Core 7.5.4
was task-owned and verified against the release SHA-256 before the hasher
generator round-trip test. The first full test attempt caught two new
`fmt.Errorf` references via `TestFmtRatchet`; replacing them with ordinary
validation errors made the ratchet and final full run pass. A separate first
attempt lacked `pwsh`; the final run includes it. `lessons.py validate` passed
with 3,437 lesson shards and 15 quirks, zero problems; log SHA-256
`1a80ad828142ddb9cd68c7ecc1469c3082a1e6f8d6838fa5071fd9facfe2a537`.
`build_tool_conformance.py sync-boundary --check` passed (log SHA-256
`7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`),
and `validate-corpus` reported valid, 210 cases and 328 files (log SHA-256
`7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).

## Normal validated full-tree plan controls

Each disposable control was committed only in a task-owned simulation worktree
on the exact seven-path source tree
`d78ddde760f989a411d6cdb35add053945f1a237`, materialized as
`c8afd6b15a69fce163ae45a5e3e1aae976396c37`. Each invocation used the
current-source Go binary with `-root /tmp/selector-impact-sim`,
`-validate-build-files`, and `-emit-plan`, with the named diff base. All five
plans discovered 6,536 packages and passed normal orphan validation (29
recorded BUILD exemptions). Counts are plan-selected packages, not BUILD
executions.

| Control and exact disposable commit | Diff base | Affected | Linux OS / Windows OS / Forme | Plan JSON SHA-256 |
|---|---|---:|---|---|
| Registry self-change `c8afd6b15a69fce163ae45a5e3e1aae976396c37` (tree `d78ddde7`) | pinned main | 16 | true / true / true; all gates true | `c9938084220d98131d4ef19985d95788992eb45ed35cf06ef21941c416324246` |
| `VER-BACKLOG.md` only `7df92b7414730bacf971f2e39449529964dbcc57` (tree `67437e63`) | `c8afd6b1` | 62 | false / false / false | `ccf2c5fd17950f1eb863650322863b23540b1b99158e646c2d545103e528437a` |
| Forme core source `c53ecfa517c84b0f49722d453c99a79ffe7c165b` (tree `70df8b58`) | `c8afd6b1` | 79 | true / true / true | `990a430645648d49044cdf9158fee43fea5a9065a65262e86a0b6020a0666a63` |
| Non-Forme native Windows source `834950018581eed7aff2ea22523e04526a374563` (tree `1c5f3105`) | `c8afd6b1` | 154 | false / true / false | `d904ad409b113158634a7a7d26f3fee8299af572a629e40f9291a2e6dd20fe3a` |
| Direct FM02 spec path `3cc53a5cdb40d303436c684defab47eac1d91b40` (tree `7797eb86`) | `c8afd6b1` | 62 | true / true / true | `0b3109e74ef0a1fbde87c5fbc7f0e8e83289eb8ccd4f7cbfefda3430a7719f4e` |

The docs-only plan still selected `unknown/products` and its build
prerequisites, proving scheduling was retained. The Forme core plan's resolved
affected set contained core, Linux sandbox, Windows sandbox, and `forme-cli`;
the package manifests declare the core-to-sandbox-to-CLI dependency chain.
The native Windows plan selected `rust/chief-of-staff-windows-sandbox`. Unit
controls additionally cover direct Linux and Windows sandbox changes, default
gate prerequisite matching, missing impact/diff, force, registry self-change,
and path selection. FM02 is an existing direct path for all three gates.

## Limitations and release boundary

These are bounded local tests and plan selections. No suite BUILD job, native
Windows run, hosted CI, PR, merge, cache or CPU measurement, or complete proof
of repository dependency selection is claimed. A warehouse upload requires
independent exact-tree review and CI-S19 pre-push checks; this receipt does not
authorize adding a CI workload while the release queue is constrained.

Independent review passed on exact staged tree
`98e5c90c2f08dbb825f71d2d193c90052d681fbf`. The warehouse commit,
upload, and remote verification remain pending at this receipt revision.
