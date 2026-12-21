# KILN19 — The source-control port

**Status:** Draft, implemented with `go/source-control` (the port) and
`go/source-control-git` (the first adapter), issue #21780.
**Parent:** KILN18 §3.1 (the `SourceControl` port and "a change set can only
add work"), proposed in PR #21768.
**Consumers:** the Go build tool's change detection (issue #21781), and Kiln.

## 1. Why

Both build tools ask git "what changed?" by running `git` themselves and
parsing its output inline. That causes four problems:

- **The question is tied to one storage system.** Kiln should not care
  where the data comes from. It might be git, Mercurial, a version-control
  system that does not exist yet, or something that only pretends to be
  version control while storing files in a cloud drive. Supporting any of
  them should mean writing one adapter, not editing Kiln.
- **Callers come to depend on the details (Hyrum's Law).** "With enough
  users, every observable behaviour of a system will be depended on by
  somebody." If the interface shows git's revision syntax, git's change
  kinds, git's output format or git's error text, some caller will rely on
  them. After that, no other adapter can be a drop-in replacement.
- **The repository's own configuration can run commands.** `.git/config`
  can name an fsmonitor hook, external diff drivers or textconv filters. An
  earlier build step with write access to the checkout could plant one, and
  the next `git diff` would run it with the build tool's authority.
- **It cannot be tested without a real repository.**

## 2. Leave nothing to depend on

The port is built so that nothing about any adapter is observable through
it.

| Rule | How it is enforced |
|---|---|
| **Revisions are opaque** | A `Revision` is a bounded, single-line token with no whitespace, control or invisible format characters. The port never parses it. Each adapter decides its own syntax and refuses what it cannot handle safely. |
| **Three kinds of change** | `Added`, `Modified`, `Deleted`. Renames, copies and type changes exist in some systems and not others. Adapters translate them: a rename becomes deleted-old plus added-new, a copy becomes added-new, and a type change becomes modified. |
| **One canonical answer** | `NewChangeSet` is the only constructor. It validates every path, sorts bytewise and merges duplicates (same kind twice keeps that kind; any two different kinds become modified). Two adapters that see the same history return identical values, whatever order their store reports in. |
| **Hidden fields** | `ChangeSet` has unexported fields. Its accessors return copies, so callers can neither depend on nor alter its storage. |
| **Outcomes, not messages** | Fallbacks are reported as a closed `Outcome` enum. Refusals are `*Error` values that carry a closed `Problem` enum plus an index. Error text never includes paths or revisions, which come from outside. Callers branch with `errors.Is(err, ProblemOutOfOrder)`, never on text. |
| **Adapters live apart** | The port imports no adapter. Each adapter is its own Go module (`go/source-control-git`), imported only by the composer at the application boundary. A consumer that imported one would be visible in review. |
| **One neutral exchange format** | Answers computed elsewhere arrive as a `kiln.change-list/1` document (§4), which names no storage system. |

## 3. The contract

```go
type ChangeProvider interface {
    Changes(ctx context.Context, q Query) (ChangeSet, error)
}

func ChangesOrEverything(ctx, p ChangeProvider, q Query, l Limits, rec Recorder) (ChangeSet, Outcome)
```

- `Query{From, To}` asks: which paths differ on `To` compared with the
  point it shares with `From`? For a store with ancestry, that point is the
  common ancestor. For a store without ancestry, it is `From` itself. So it
  is when the two revisions' histories share no point at all (an orphan
  base, an unrelated import): the answer compares `To` with `From` directly
  (issue #21781).
- **Paths are validated** before anyone sees them. Each must be:
  - non-empty;
  - at most `MaxPathBytes`;
  - valid UTF-8;
  - relative, with `/` separators;
  - free of empty, `.` and `..` segments, backslashes, colons and control
    characters;
  - **portable** (`ProblemNotPortable`), meaning the same file on every
    operating system a build might check the tree out on. So no segment:
    - ends in a dot or a space;
    - is a Windows device name (`NUL`, `con.txt`, `COM1`, …);
    - contains `< > " | ? *`;
    - contains `~` followed by a digit (a possible Windows short name);
    - contains a combining mark, an invisible format character, Hangul
      jamo, or a compatibility character that normalizes to a different
      character (OHM SIGN, CJK compatibility ideographs). These are signs
      that a name is not in NFC, or that macOS would ignore part of it.

    Windows device names include `CONIN$`, `CONOUT$`, `CLOCK$` and the
    superscript forms `COM¹`–`COM³` and `LPT¹`–`LPT³`. Trailing spaces
    before the extension are ignored when matching them.

  An answer holds at most `MaxChanges` paths. Refusing a path is safe: the
  port turns it into "everything changed".
- **Letter case, and full Unicode normalization, are the consumer's job.**
  The portability table is a cheap screen, not a normalizer. Two paths that differ only in case
  are both valid. Whether they name one file depends on the host. A consumer
  that maps changed paths to packages must therefore compare without case on
  a case-insensitive host. Comparing without case everywhere is also
  acceptable, since selecting extra packages is safe. Otherwise an added
  `Code/pkg/x_test.go` could land inside `code/pkg/` on disk while selecting
  nothing (issue #21781).
- **Fail closed means rebuild.** `ChangesOrEverything` is the only path from
  a provider to code that skips work. It returns `EverythingChanged` when:
  - there is no provider;
  - the query is incomplete;
  - the limits are invalid;
  - the provider returns an error;
  - the context ended before the answer arrived;
  - the answer exceeds the caller's own limits.

  A change set can only add work, never remove it.

## 4. The change list (`kiln.change-list/1`)

```text
kiln.change-list/1
from <revision>
to <revision>
added code/new.go
deleted code/old.go
modified docs/a b.md
```

When the producer could not tell what changed, the body is the single line
`everything` instead.

There is exactly one spelling for each answer:

- every line ends with a single LF;
- there are no CRs and no blank lines;
- the header is exactly three lines, in the order shown;
- a change line is a kind word, one space, then the path. The path may
  contain spaces.
- paths appear in strictly increasing byte order, so none repeats.

Decoding refuses anything else. Encoding a decoded list reproduces the same
bytes, which a fuzz target checks.

The `from` and `to` lines bind the list to one query. A list presented for
another query is refused with `ProblemQueryMismatch`, so a stale list cannot
be reused.

## 5. No formatting and no inline text in the library

Some hosts, such as a browser running WebAssembly or a small runtime, may
not offer Go's `fmt`. They may also want diagnostics to go somewhere other
than a text stream. So the libraries do no text formatting at all:

- **No fmt.** Errors are values (`Problem`, `*Error`). A test checks every
  shipped file's imports against an allowlist that excludes `fmt`, `os`,
  `io`, `net`, `time` and `syscall`.
- **Diagnostics go to an injected `Recorder`.** `ChangesOrEverything` hands
  one structured `Event` (outcome, problem, change count, the provider's
  error) to a `Recorder` that the composer supplies. That could be a log
  collector, a structured store, a test double, or `Discard`.
  `RenderEvent` gives one `key=value` line using only `strconv`, for
  composers that want text.
- **Every string has one home.**
  - `tokens.go` holds stable machine tokens: format keywords, kind words,
    problem and outcome codes, and git's arguments. These are never
    translated, and changing one is a format change.
  - `messages.go` holds every sentence a person reads, in a `Messages`
    catalog. To add a language, copy `English()` and replace its entries.
    `MessagesComplete` checks that the copy has no gaps.
  - A test fails on any sentence-like string literal outside these two
    files.

## 6. Adapters

| Adapter | Module | Answers from |
|---|---|---|
| `ChangeList` | `go/source-control` | a `kiln.change-list/1` document someone handed over |
| `simulated.Provider` | `go/source-control` (subpackage) | a scripted answer, error, hang or late answer; tests only |
| `gitadapter.Git` | `go/source-control-git` | a `git` binary run through an injected `Runner` |

Adapters for Mercurial, cloud-drive stores and others are future modules.
They need no change to the port. A shared conformance suite (backlog) will
run the same histories through every adapter and require identical
`ChangeSet` values.

### 6.1 How the git adapter runs git (KILN18 R6-3)

- **The library starts no process.** It builds each `Command` and hands it
  to a `Runner` that the composer injects. Each `Command` names its `Step`.
  Two always run, in order: the shallow check (`StepShallowCheck`), then
  the diff (`StepDiff`). Three more run only after the diff exits
  non-zero, each only if the one before it gave the answer below:
  the shared-point check (`StepSharedPoint`), the readable-history check
  (`StepReadableHistory`), and the direct diff (`StepDirectDiff`). The
  Runner must:
  - run that absolute program;
  - in that directory;
  - with exactly that environment, inheriting nothing;
  - fail rather than return more than `MaxStdoutBytes`;
  - return the output whatever the exit status (still bounded), so that
    "printed nothing" is a fact about git and not about the Runner;
  - and set `Result.Quiet` only when it watched standard error and git
    wrote nothing to it. A Runner that does not watch leaves it false, and
    the adapter then never treats histories as unrelated.

  For both diffs, `MaxStdoutBytes` is `MaxInput + 1`. For the shallow
  check it is one byte more than `false\n`; for the shared-point check, one
  byte more than a SHA-256 object id and a newline (66); for the
  readable-history check, one byte more than a 19-digit count and a
  newline (21). The adapter refuses output that fills it, so a Runner that
  silently truncates instead of failing cannot yield a precise but
  incomplete answer.
- **The environment** contains only:
  - `GIT_CONFIG_NOSYSTEM=1`;
  - `GIT_CONFIG_GLOBAL=/dev/null` (Git for Windows maps this spelling to
    `NUL`);
  - `GIT_OPTIONAL_LOCKS=0`;
  - `GIT_TERMINAL_PROMPT=0`;
  - `GIT_PAGER=cat`;
  - `LC_ALL=C`;
  - `GIT_NO_LAZY_FETCH=1` and an empty `GIT_ALLOW_PROTOCOL`. A repository
    that claims to be a partial clone, and is missing an object, would
    otherwise make `git diff` fetch it. A fetch runs programs that the
    repository's config names, such as `remote.*.uploadpack`,
    `core.sshCommand` and credential helpers. Either variable alone stops
    this. Repository config cannot override the empty allow-list, and older
    gits honour it too. The missing object then becomes a git failure, and
    the port falls back;
  - `GIT_NO_REPLACE_OBJECTS=1`, so that `refs/replace/*` cannot swap which
    trees are compared;
  - `GIT_GRAFT_FILE=/dev/null`, so that `.git/info/grafts` cannot give a
    commit new parents. A graft can make a commit on the branch look like
    an ancestor of the base. The merge base then moves past it, and its
    changes drop out of `FROM...TO` while git still exits 0;
  - `GIT_CEILING_DIRECTORIES` set to the parent of `RepoRoot`, so that git
    fails rather than climbing to an enclosing repository. Git ignores a
    ceiling that is not a true ancestor, so `RepoRoot` must already be
    clean. The adapter refuses as configuration any `RepoRoot` that:
    - is a filesystem root;
    - ends in a separator;
    - has an empty, `.` or `..` segment;
    - contains `:` or `;` after the drive (both separate ceiling lists).
- **The arguments:**
  - global options: `--no-pager -c core.fsmonitor=false -c core.hooksPath=/dev/null -c core.commitGraph=false -c advice.graftFileDeprecated=false`.
    - `core.commitGraph=false` ignores `.git/objects/info/commit-graph`
      (and split graph chains). Git reads the parents of commits it reaches
      by walking from that file, without checking its checksum. A forged
      graph therefore moves the merge base exactly as a graft does.
    - `advice.graftFileDeprecated=false` keeps the hint that
      `GIT_GRAFT_FILE` would otherwise print off stderr.
    - The environment is built from nothing, so an inherited
      `GIT_TEST_COMMIT_GRAPH` cannot turn the graph back on;
  - diff options: `--no-ext-diff --no-textconv --no-color --no-renames --no-relative --ignore-submodules=none -O/dev/null --name-status -z`;
  - then `--end-of-options FROM...TO --`.
- **The shallow check.** `.git/shallow` lists commits whose parents git
  must pretend do not exist, and no setting or variable turns it off. A cut
  can make a commit on the branch look unrelated to the base. Git then picks
  an older merge base (or none), and committed changes drop out of
  `FROM...TO` while git exits 0. An honest shallow CI clone can do this by
  accident.
  - Before the diff, the adapter runs the same global options and
    environment with `rev-parse --is-shallow-repository`.
  - Only the exact answer `false\n` lets the diff run.
  - `true\n` is `ProblemShallowRepository`.
  - Anything else is `ProblemMalformedOutput`, including an older git that
    echoes the unknown option back.
  - Git treats even an empty `.git/shallow` as shallow, and fails on a
    malformed one.
  - The check and the diff are two reads. Only something writing `.git`
    between them could split them, and that writer is already outside
    what these settings cover (below).
  - A caller that wants a diff from a CI checkout must fetch full history
    (for example `fetch-depth: 0`), or accept the fallback to building
    everything.
- **Unrelated histories.** Git refuses `FROM...TO` when the two revisions
  have no merge base. Only then, the adapter asks
  `merge-base --end-of-options FROM TO`, with the same global options and
  environment.
  - Exit 1 with no output and nothing on standard error (`Quiet`) is git's
    "no merge base". It is not yet proof. Before git 2.45, merge-base that
    cannot read a commit it walks (a deleted loose object, a damaged pack)
    treats it as having no parents, prints `error: Could not read …`, and
    also exits 1. The direct diff would then silently drop the changes `To`
    shares with `From`'s later commits.
  - So next the adapter walks both histories in full:
    `rev-list --count --end-of-options FROM TO --`, with the same global
    options and environment. A commit it cannot read makes git exit 128
    (`Failed to traverse parents`). Only exit 0, a bare decimal count and a
    newline, and `Quiet` count as proof. The walk reads every commit
    reachable from both revisions; it runs only on this rare path.
  - Only after both answers does the adapter run the direct diff: the same
    diff options, with `--end-of-options FROM TO --` in place of the range.
    It answers §3's "compare with `From` itself".
  - Any other answer to either check (a merge base exists, exit 128 for an
    unknown revision or a missing object, any output, anything on standard
    error, a run failure, anything but a count) keeps the diff's own
    failure, and the port falls back.
  - The shallow check has already run, so a cut history is refused before
    this step. The direct diff reads only the two commits' trees, which
    `core.commitGraph=false` makes git read from the commit objects.
- **What these settings cover.** With the shallow check, they cover what
  repository configuration and info files can do. A `.git` rewritten outright can still make an
  answer say less: refs, packed-refs, loose objects, pack `.idx` files,
  `multi-pack-index` and alternates. What holds even then is that git
  starts no program and fetches nothing. A caller that must trust the
  answer against such a repository needs the objects verified some other
  way.
- **Revisions** must start with a letter or digit, use only letters,
  digits and `. _ / ~ ^ -`, contain no `..`, and be at most 255 bytes.
  Reflog syntax (`@{…}`), paths (`a:b`) and globs are refused. Git resolves
  a ref name before an abbreviated object id, so callers should pass full
  object ids or fully qualified `refs/...` names. A tag named like a short
  hash would otherwise be read in its place.
- **The parser** reads `--name-status -z` strictly:
  - `A`, `M`, `D` and `T` stand alone;
  - `R` and `C` carry a score from 0 to 100 and two paths;
  - `U`, `X`, `B` and unknown letters are refused;
  - the final NUL is required.

  Statuses then become the three neutral kinds (§2). Both parsers (this one
  and the change-list decoder) read one field or line at a time and stop at
  `MaxChanges`. Their memory use is therefore bounded by the limits, not by
  the input size. Tests measure this on 16 MiB of hostile input.
- **Integration test with a negative control.** A real repository plants
  `diff.external`, `core.fsmonitor` and a textconv driver in `.git/config`,
  each pointing at a script that leaves a marker file.
  - A plain `git diff A B` must leave the marker. This proves the trap is
    live.
  - The adapter's command must then answer correctly and leave no marker.

  Two more real-git tests use the same pattern:
  - **Partial clone.** A partial clone with a missing object and a planted
    `remote.origin.uploadpack`: the adapter's command, with the fetch
    blockers removed, runs the program. With either blocker present, nothing
    runs.
  - **Ceiling.** A `RepoRoot` inside a repository: without the ceiling, git
    climbs out and answers; with it, git fails.

## 7. Non-claims

- The flags close the configuration hooks git runs during `diff`. They do
  not make `git` itself trustworthy. Pinning the binary by digest belongs
  to KILN18's `Tools` port.
- The integration test's trap is a POSIX shell script, so it skips on
  Windows. The arguments and environment are identical on every platform
  and are checked by unit tests everywhere.
- The import allowlist and inline-text checks are tests over this
  package's own files. They are not yet the repository-wide stdlib ban in
  KILN18 §3.5.

## 8. Changes from the first draft

The first draft of this spec exposed several git specifics:

- a git-shaped revision pattern;
- six change kinds with an old path for renames;
- a change list in git's `--name-status -z` format;
- error text built with `fmt`.

All four would have let callers depend on git (§2). This revision makes
revisions opaque, reduces the kinds to three, makes `ChangeSet` canonical and
opaque, and replaces the git-format list with `kiln.change-list/1`. It also
moves the git adapter into its own module and removes all formatting and
inline text from the libraries (§5).

## 9. Changes for the build tool (issue #21781)

Moving the Go build tool's change detection onto the port settled the one
question §7 left open: what to answer when the build tool's old two-dot
fallback would have run.

- The build tool retried any failed `BASE...HEAD` as `BASE HEAD`. Its
  purpose was a shallow clone that lacks the merge base. The adapter
  already refuses a shallow repository (§6.1), so that case now falls back
  to "everything changed", which is the safe answer.
- What remained was a base with no shared history. §3 now defines the
  answer for it (compare with `From`), and §6.1 says how the git adapter
  confirms that the histories really are unrelated before it gives it. Any
  other failure is no longer retried.
- Security review found that git's "no merge base" alone is not that
  confirmation: before git 2.45 an unreadable commit produces the same
  answer. §6.1 therefore adds the readable-history check
  (`StepReadableHistory`, `rev-list --count`, `MaxStdoutBytes` 21), a
  `Quiet` flag on the Runner's result, and the requirement that a Runner
  return output whatever the exit status.
