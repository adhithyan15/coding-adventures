# go/source-control-git — the git adapter

Answers the [source-control port](../source-control/README.md)'s question,
"what changed?", from a git repository. It's a separate module. Code that
consumes change sets imports only `go/source-control`. The composer imports
this module at the application boundary and passes the adapter in as a
`ChangeProvider`.

Specified by [KILN19](../../../specs/KILN19-source-control-port.md) §6.1.

## What it does

The adapter runs git with an environment and options that switch off every
way a repository's `.git/config` could make git run a program:

```text
git --no-pager -c core.fsmonitor=false -c core.hooksPath=/dev/null
    -c core.commitGraph=false -c advice.graftFileDeprecated=false diff
    --no-ext-diff --no-textconv --no-color --no-renames --no-relative
    --ignore-submodules=none -O/dev/null --name-status -z
    --end-of-options FROM...TO --
```

Before that diff it runs `git rev-parse --is-shallow-repository`, with the
same options and environment. It refuses to answer for a shallow
repository. `.git/shallow` cuts history in a way no setting turns off, and
the cut can make committed changes vanish from `FROM...TO`. A CI checkout
with a fetch depth is shallow too, so fetch full history to get a diff.

If the diff fails, the adapter checks whether the two revisions share any
history at all, with `git merge-base --end-of-options FROM TO`. Git
answers "no merge base" with exit 1, no output and nothing on standard
error. That alone is not proof: before git 2.45, merge-base that cannot
read a commit gives the same answer (after an `error: Could not read`). So
the adapter then walks both histories with
`git rev-list --count --end-of-options FROM TO --`, which exits 128 on a
missing commit. Only when that walk exits 0, quietly, with a bare count,
does it compare the two directly, with the same diff options and
`--end-of-options FROM TO --`. The port's question is "what changed since
the point the two share?", and two unrelated histories share no point but
From itself. Any other answer keeps the diff's own failure.

It then translates git's statuses into the port's three neutral kinds:

| git status | port changes |
|---|---|
| `A` | added |
| `M` | modified |
| `D` | deleted |
| `T` | modified |
| `R` | deleted old, added new |
| `C` | added new |
| `U`, `X`, `B` | refused |

## It starts no process

The adapter builds a `Command`, and a `Runner` that you inject runs it. The
Runner must run the program exactly as given: same directory, complete
environment, nothing inherited, and output bounded. It returns the output
whatever the exit status, and sets `Result.Quiet` only when it watched
standard error and git wrote nothing there (a Runner that does not watch
leaves it false, and unrelated histories then fall back instead of being
answered). `gittest.Runner` scripts git's output for tests.

```go
provider := gitadapter.Git{
	Program:  "/usr/bin/git", // absolute: no PATH lookup
	RepoRoot: "/work/repo",
	Runner:   myRunner,       // the composer's, scoped process authority
	Limits:   sourcecontrol.DefaultLimits(),
}
set, outcome := sourcecontrol.ChangesOrEverything(ctx, provider, q, limits, recorder)
```

## The environment, for other git questions

`Environment(repoRoot)` returns a fresh copy of the exact environment every
adapter command carries: the hardened variables, built from nothing, plus
`GIT_CEILING_DIRECTORIES` set to the repository root's parent. A composer
that still has to run git for a question the port cannot ask yet (the Go
build tool's BUILD-front `-G` pass, CI-workflow patch and `ls-files`
validators, issue #22197) starts that git with this environment, so it is
not redirected by an inherited `GIT_DIR`, `GIT_INDEX_FILE` or
`GIT_CONFIG_*`. The root must be absolute and clean, as for `Git.RepoRoot`;
anything else is a `ProblemInvalidConfig` error.

```go
env, err := gitadapter.Environment("/work/repo")
// GIT_CONFIG_NOSYSTEM=1 … GIT_GRAFT_FILE=/dev/null GIT_CEILING_DIRECTORIES=/work
```

## No formatting, no inline text

Like the port, this module never imports `fmt`. Failures are `*Error` values
that carry a closed `Problem` enum. Git's arguments and status letters are in
`tokens.go`, and sentences are in the `messages.go` catalog. Tests enforce
both rules.

## Testing

```sh
go test -count=1 -coverpkg=./... -cover ./...
```

`TestRealGitHostileConfig` builds a real repository and plants
`diff.external`, `core.fsmonitor` and a textconv driver, each pointing at a
script that leaves a marker file.

1. As a negative control, a plain `git diff` must trip the trap.
2. The adapter must then answer correctly without tripping it.

The test skips on Windows, because the trap is a shell script, and skips
when git is not installed.

`ancestry_test.go` covers files that rewrite which commits git thinks are
ancestors: `.git/info/grafts`, a forged `.git/objects/info/commit-graph`
and `.git/shallow`. Either one can move the merge base past a
commit on the branch, so that commit's changes drop out of `FROM...TO`
while git exits 0. Each test runs the adapter's own command minus one
setting (for `.git/shallow`, the bare diff), which must be fooled. The test
then requires the adapter to report every change, or, for a shallow
repository, to refuse.
