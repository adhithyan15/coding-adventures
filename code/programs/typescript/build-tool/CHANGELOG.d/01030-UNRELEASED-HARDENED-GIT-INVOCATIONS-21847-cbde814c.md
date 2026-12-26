## Unreleased - hardened git invocations (#21847)

Ports the reviewed Go, Python and Ruby design. Every git command the build
tool runs now goes through one module, `src/gitexec.ts`.

- **Nothing in the repository can make git start a program.** Every call
  passes `--no-pager --work-tree=.` and turns off `core.fsmonitor`,
  `core.hooksPath`, `core.alternateRefsCommand`, `credential.helper`,
  `core.askPass` and `core.commitGraph` (and silences
  `advice.graftFileDeprecated`). Diffs add `--no-ext-diff --no-textconv --submodule=short
  --ignore-submodules=none --no-color --text --no-relative
  --inter-hunk-context=0`. The environment sets `GIT_NO_LAZY_FETCH=1`, an
  empty `GIT_ALLOW_PROTOCOL`, `GIT_TERMINAL_PROMPT=0`,
  `GIT_OPTIONAL_LOCKS=0`, `GIT_NO_REPLACE_OBJECTS=1`,
  `GIT_GRAFT_FILE=/dev/null` and `GIT_TEST_COMMIT_GRAPH=0`, and stdin is the
  null device. A missing
  object is never fetched, over any transport: repository config would
  choose where the fetch goes and which `http.*` settings it uses.
- **Repository config cannot reshape what the diff says.**
  `--inter-hunk-context=0` stops `diff.interHunkContext` from fusing a
  toolchain-line hunk with a nearby shared `run:` edit, which would make
  the shared edit read as context of a toolchain-only hunk.
  `GIT_GRAFT_FILE=/dev/null` stops `.git/info/grafts` from moving the merge
  base past committed changes, which would drop them from the change list.
  `core.commitGraph=false` stops a planted
  `.git/objects/info/commit-graph` from swapping the tree git uses for a
  commit (git believes the graph without checking its checksum), which made
  the diff between two commit ids list nothing; `GIT_TEST_COMMIT_GRAPH=0`
  stops an inherited value from turning the graph back on. All three were
  found by security review and apply to every port; each has a real-git
  test with a negative control. These cover repository config and info
  files; someone who can rewrite `.git` outright can still make a diff say
  less, though git still starts no program and fetches nothing.
- **The hardening tests hold on newer gits and for non-root users.** Git
  2.56 refuses a lazy fetch under `GIT_NO_LAZY_FETCH` without printing
  "lazy fetching disabled" and reports only the missing object, so the
  fetch tests prove why git failed by a stated refusal or by stderr naming
  the dropped tree. The lazy-fetch layer test skips only when the trap
  actually ran (a git without `GIT_NO_LAZY_FETCH`: before 2.44, unless backported); before, it also skipped silently on
  2.56. The commit-graph forger makes git's read-only file writable before
  writing it, so it works as a CI runner's user, not only as root.
- **The repository cannot choose which git runs.** Git was started by
  name, so the first git on PATH ran, and `npm run`, `npm exec` and `npx`
  put `node_modules/.bin` first; a checkout shipping
  `node_modules/.bin/git`, or code that wrote one there, ran in its place.
  `resolveGit` now walks PATH and skips relative entries, entries with a
  `node_modules` segment and entries inside the repository (every work tree
  above cwd), each before and after symlinks, and refuses a git whose real
  path lands in one of them; the build tool starts the absolute path it
  found. With none left the call fails, and callers build more. When not
  root, a directory or git file the process controls is skipped too: one
  it owns or can write, or below an ancestor it owns or can write (a
  sticky ancestor like `/tmp` excepted). So code in the process cannot
  plant a git in node's own toolchain directory (setup-node's toolcache,
  nvm, volta), which precedes `/usr/bin`, even after clearing the write
  bits (rounds 9 and 10). Node's own directory is skipped on every
  platform. As root, and on Windows (no uid), the rest of that case is
  left to the runtime layer (#21879). The answer is the git's real path, so a symlink
  cannot be repointed between check and start, and paths are compared
  after the native realpath (case, Windows 8.3 names). Tested with planted
  gits in each such place and a plain `git` by name as the negative
  control (security review, rounds 8 and 9).
- **Diffs are tree-to-tree only.** `diffCommits` resolves each side with
  `rev-parse --verify --quiet --end-of-options <rev>^{commit}`, takes the
  merge base itself, and diffs the two object ids. A working-tree diff
  would run `filter.<driver>.clean`. Diff options come from an allowlist;
  `runGit` runs only `rev-parse` and `merge-base`.
- **An unreadable `ci.yml` patch forces a full rebuild with every
  toolchain.** Unreadable means git failed, timed out (30 seconds; a FIFO
  `include.path` blocks forever), printed a file header with no hunk
  (binary attribute, mode-only edit), or printed nothing for a file it had
  listed. Before, each of these read as "no toolchain changed" (and a
  failed `ci.yml` diff had no timeout at all). A blocked git costs one
  timeout, not one per step.
- **A full rebuild requested by `ci.yml` now plans and builds every
  package.** Before, the CLI went on to map the other changed files to
  packages; when `ci.yml` changed alone the affected set was empty, and the
  executor skipped every package even though `force` was set.
- `tests/gitexec.test.ts` plants each trap in a hostile repository, checks
  that an unhardened git falls for it (the negative control), then checks
  that the build tool does not; each layer is also tested on its own. A
  ratchet rejects any other way of starting a program outside `gitexec.ts`
  and `executor.ts`. It runs over tokens from a small lexer in the test
  rather than a parser package: TypeScript 7 ships no parser API, and the
  repository admits a new npm dependency only after review. The lexer keeps
  comments, strings (escapes decoded, so `"child\u005fprocess"` is still
  caught), templates and regex literals apart. Since a wrong regex/division
  guess would open a phantom string and hide code, it tells postfix
  `++`/`--`, the non-null `!`, keywords used as properties and the `)` of
  `if`/`while`/`for`/`with` apart (a line break makes `++`/`--`/`!`
  prefix, and a method named `for` is not a condition). It throws (the
  test fails) where it knows it cannot decide: `/` after a `}`, after
  `of`, `let`, `yield` or `await`, and at the start of a line after an
  operand; and on an unterminated literal or an identifier spelled with
  escapes. These are heuristics, so they are not the guarantee. A requirer
  (`require`, or a name declared by `const req = createRequire(...)`)
  counts anywhere but its declaration and a plain `req("string")` call, so
  `(req)(x)`, `req?.(x)` and `const r = req` are hits. `getBuiltinModule`,
  `vm` and `inspector` are launch names too. The guarantee is a second
  check that uses no lexer: raw lines holding launch words, any `\u`/`\x`
  escape, any `require` or `import` other than a static form or prose,
  every `process`, `Reflect` and `global`, `globalThis`, `"process"`, a computed key built by `+`, and
  `Module._load` must match an exact allowlist of lines, so code a
  misread `/` hides from the token rules still shows. Modules load only
  from an allowlist (seven `node:` builtins, the Starlark interpreter and
  relative paths), checked on tokens and raw text, so a builtin that runs
  code (`node:repl`, `node:inspector/promises`, `node:test`) cannot be
  imported unreviewed; a relative path must resolve, through symlinks,
  under `src/` or `scripts/`, so `../../node_modules/...` is refused; every
  line naming a `createRequire`-bound name is raw launch text.
  `process`, `global`, `Reflect` and imports of `executor.ts` (which runs
  arbitrary shell commands) are hits wherever they appear; the fourteen
  uses the tree needs are listed line by line (`TOKEN_ALLOWED`, compared
  as an exact multiset), so a new use, including any write to
  `process.env` that would steer the launchers' PATH, is a reviewed
  change whatever its syntax. Recognising safe shapes failed twice:
  Node adds launching members (`process.execve`), and JavaScript has more
  assignment targets than a rule can list. `constructor` other than a
  class constructor, `prototype` other than `Object.prototype`,
  `__proto__`, and own-key enumeration (`getOwnPropertyDescriptors`,
  `ownKeys` and friends) are hits, as names and as strings, since each
  reaches the Function constructor. A relative import with a query or
  fragment (`./executor.js?fresh`), a percent escape (`exec%75tor.js`,
  `%2e%2e`) or a backslash is refused, since Node reads it as a URL and
  decodes what `path.resolve` does not; specifiers resolve as Node does, executor is matched by the
  file it resolves to, not its spelling, and `@ts-expect-error`,
  `@ts-ignore` and `@ts-nocheck` are raw hits (round 8). `graph-diff.ts` renames two locals
  from `prototype` to `proto`. Known gap: a property key computed in another
  statement (`f[k]` with `k = "constr" + "uctor"`) is invisible to any text
  rule; the static check is friction, not a proof. A
  third fails on any file under `src/` or `scripts/` the
  scan does not read (`.tsx`, `.cts` and the rest are read; JSON is data).

