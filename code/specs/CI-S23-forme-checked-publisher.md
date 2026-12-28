# CI-S23: A checked publisher for the Forme sites

## Status

Proposed. Specification only; nothing below is implemented.

It depends on two pieces of work that are not on `main` when this is written:

- **CI-S18**, the fake GitHub Actions runner (`CI-S18-github-runner-simulator.md`);
- the split of the deploy workflows into `refuse-rerun`, `build` and `publish`,
  together with the checker in
  `code/scripts/tests/test_deploy_workflows_drop_checkout_credentials.py`.

Those must merge first. Section, rule and invariant names below refer to them.

The design has been reviewed; the review's decisions are folded in below.

### Prerequisites

| prerequisite | state |
|---|---|
| CI-S18 and the split shape on `main` | not merged |
| full history in the CI job that runs the checker | **already met**: the checker runs in job `contracts` of `ci.yml` ("Repo-wide metadata contracts"), whose checkout sets `fetch-depth: 0` with `filter: blob:none`. It must stay so. |
| `CODEOWNERS` lines (below), in their own small pull request | not merged |
| the `main` ruleset settings of migration step 3, confirmed by the owner | UNVERIFIED |
| a `ci.yml` step in `contracts` that runs `python3 -I .github/scripts/check_deploy.py` (section 5) | not done |
| the adapter accepts the optional `sourceSha` key (section 2) | not done |
| a required CI job for the differential test (section 2) | not done; needs a `ci.yml` change |

### The trust boundary

The boundary is **code-owner review** of the files that decide who can publish
and what checks them. Nothing the pull request runs on itself is a boundary. The
lines in `.github/CODEOWNERS`:

```
/.github/ @adhithyan15
/code/scripts/portfolio_checks.py @adhithyan15
/code/scripts/portfolio_checks.d/ @adhithyan15
/code/scripts/tests/forme_publish/ @adhithyan15
/code/specs/CI-S23-forme-checked-publisher.md @adhithyan15
/code/scripts/tests/test_deploy_workflows_drop_checkout_credentials.py @adhithyan15
/code/scripts/tests/test_deploy_workflow_simulation.py @adhithyan15
/code/scripts/portfolio_checks.d/deploy-workflow-simulation.json @adhithyan15
/code/specs/data/deploy-split/ @adhithyan15
/code/packages/python/github-actions-simulator/ @adhithyan15
```

`/.github/` covers every workflow, including `ci.yml`, and the action. The plan
entry point is `code/scripts/tests/forme_publish/plan.mjs`, so the
`forme_publish/` line covers it.

**Until the `CODEOWNERS` change has merged and the owner has confirmed the
ruleset settings of migration step 3, this boundary is not in force.** Anyone who
can merge to `main` can then change the workflows, the pin and the checker
together. How pull requests opened under the owner's own account get that review
is an open question (section 9), and part of the boundary.

## The problem

Three workflows deploy with Forme: `deploy-root.yml` (deployment owner
`landing`), `deploy-blog.yml` (`blog`) and `deploy-products.yml` (`products`).
Their `deploy` job has `contents: write` and, in that job, checks out the
repository and runs `npm run bootstrap`, which installs and builds every `file:`
dependency. All of that code can reach the write token. The split shape removes
this for the other sites by publishing with a pinned third-party action.

That action cannot replace Forme. Forme deletes the files a site published last
time and no longer produces, and records which site owns which file
([FM08](FM08-forme-deploy-runner.md) section 6.1). The three sites share the
root of `gh-pages`, so "keep everything" leaves dead files forever and "delete
everything" removes the other sites.

So the publisher has to be Forme's own logic, held to the same rule as any other
publisher: **the code that holds the write token is pinned, reviewed earlier,
and is not the code of the run that is publishing.**

```
   build (contents: read)                 publish (contents: write)
   ----------------------                 -------------------------
   checkout, npm, tests      artifact     guard
   site build, audits     ------------->  download-artifact@<sha>
   write-free plan           (data)       forme-publish@<sha>  <- only step
   upload deploy input    manifest hash                           with a token
        |                                          |
        runs the commit's code                     runs old, reviewed code
        no token, cannot write                               treats the artifact as data
```

## 1. Workflow shape

### `refuse-rerun`

Unchanged from the split shape.

### `build`

`permissions: contents: read`, and no step is given a token: no
`secrets.*` or `github.token` in any `env`, `with` or `run`. Checkout with
`persist-credentials: false`. (`actions/checkout` and the artifact actions use
the runner's own credentials internally; nothing hands one to repository code.)
It runs, in this order: bootstrap, the site build (which includes `verify.ts`),
tests, audits, the write-free plan, and the upload of the deploy input.

**The write-free plan replaces `deploy:dry-run`.** It runs the publisher's own
planning code, from the run's commit, against the built deploy input:

```
git fetch --depth=1 --filter=blob:none \
    https://github.com/adhithyan15/coding-adventures.git heads/gh-pages
```

anonymously, the same read path as the publisher. It is given no way to push:
the entry point is `code/scripts/tests/forme_publish/plan.mjs`, and the action itself has no dry-run
input. It performs every check of section 2 that precedes the push and prints
the planned additions, changes and deletions. It does not use the REST API, so
the 60-requests-an-hour anonymous limit does not apply; what limits GitHub puts
on anonymous fetches is UNVERIFIED.

This also replaces the products `deploy:check-plan` step: the site table
enforces the same three prefixes (PF-011).

**Known product change: the open pull request list.** The products deploy takes
a snapshot with `gh pr list`, which needs a token. That step is dropped from
`deploy-products.yml`, together with `pull-requests: read`, so **the published
page no longer lists open pull requests**. The step is `continue-on-error`
today, so the build is expected to cope without the file; check that in
migration step 4. **Follow-up, not yet filed:** restore the list from a source
that needs no token.

**The deploy input** is what `forme build --deploy-input` already writes, so no
new manifest format is introduced:

```
.forme/deploy-input/
  deploy-manifest.json        FM08 manifest v1: for every file its portable
                              path, sizeBytes and SHA-256 (canonical base64),
                              with fileCount and totalSizeBytes
  content/<base64url>.bin     one file per distinct digest
```

The existing `CHECKSUMS.sha256` file and its `sha256sum -c` step are removed:
the publisher makes a stronger check, and it rejects any entry it does not
expect. The upload is one `upload-artifact` of exactly
`code/sites/<site>/.forme/deploy-input`, with `include-hidden-files: true`,
`if-no-files-found: error` and `retention-days: 1`, only on the events that
publish.

**The manifest hash** travels outside the artifact. After the last check, an
inline step writes it as a job output:

```yaml
outputs:
  manifest-sha256: ${{ steps.input.outputs.manifest-sha256 }}
steps:
  # ... build, tests, audits, plan ...
  - id: input
    working-directory: code/sites/<site>/.forme/deploy-input
    run: echo "manifest-sha256=$(sha256sum deploy-manifest.json | cut -d' ' -f1)" >> "$GITHUB_OUTPUT"
  # ... upload ...
```

### `publish`

Exactly three steps, in this order:

```yaml
publish:
  needs: [refuse-rerun, build]
  if: github.ref == 'refs/heads/main'
  runs-on: ubuntu-latest
  timeout-minutes: <T>                     # fixed in migration step 1
  permissions:
    contents: write
  concurrency:
    group: gh-pages-deployment
    cancel-in-progress: false
    queue: max
  steps:
    - name: Guard against re-runs          # the existing GUARD_STEP
    - uses: actions/download-artifact@<pinned sha>
      with:                                # current run only: no run-id,
                                           # repository or github-token
        name: forme-<owner>-deploy-input
        path: forme-deploy-input
    - uses: adhithyan15/coding-adventures/.github/actions/forme-publish@<40-hex>
      with:
        deployment-owner: <owner>
        input-directory: forme-deploy-input
        manifest-sha256: ${{ needs.build.outputs.manifest-sha256 }}
      env:
        GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}
```

No checkout, no `setup-node`, no npm, no `run` step other than the guard. The
token appears in one step.

The rule this shape satisfies (invariant I4, section 5):

> Every step in a job with any write permission is either (a) an inline guard
> from the fixed allowlist, or (b) a `uses:` that is either (i) a local action of
> this repository at a 40-hex commit that is an ancestor of `main` and differs
> from `github.sha`, or (ii) a third-party action at a 40-hex SHA on the
> checker's exact reviewed allowlist. The job has no checkout and no `run` that
> executes workspace or artifact content.

"A local action of this repository" means one whose code lives in this
repository, called as `owner/repo/path@<sha>`; a `./` path is not one, since it
runs the checkout's own files. `forme-publish` falls under (i), and
`download-artifact` under (ii). A commit under (i) always differs from
`github.sha`, because the workflow at `github.sha` contains the pin and no commit
can contain its own id.

## 2. The publisher action

### Layout

```
.github/actions/forme-publish/
  action.yml          runs: { using: node24, main: src/main.js }  (no pre, no post)
  src/*.js            hand-written JavaScript, committed as it runs
  src/site-table.js   the frozen site table
  README.md
  package.json        {"type": "module"}, no dependencies
code/scripts/tests/forme_publish/     tests (node:test, Node built-ins only)
  plan.mjs            the write-free plan entry point
```

The action imports only Node built-ins and runs the `git` program on the runner.
It has no `node_modules`, no install, no bundling step and no generated file, so
a reviewer reads exactly what executes. Tests live outside the action directory
and are run by CI from the pull request's own tree, without a token.

`git` and the filesystem are passed into the core as arguments (injected), so
tests substitute fakes without patching anything (CI-S16). `main.js` is the only
file that reads the environment and builds the real ones.

### Content rules for the action directory

The checker applies these to the directory **both at the pinned commit and at
`HEAD`**, listing it with `git ls-tree -r -z`:

| rule | negative test in the plan |
|---|---|
| every entry is a `100644` blob | an executable file, a symbolic link, a submodule |
| `action.yml` has `using: node24`, `main: src/main.js`, and no `pre`, `post` or `pre-if` | one case for each |
| no `action.yaml` and no Dockerfile | one case for each |
| exactly one `package.json` in the whole tree, at its root, with `"type": "module"` and no dependencies of any kind | missing file, a second one in a subdirectory, other type, a dependency |
| every import is `node:*`, or relative and resolving inside the directory, with specifiers resolved as URLs, as Node resolves them | a bare package name, `../` leaving the directory, `./%2e%2e/` |
| no `require`, `createRequire`, dynamic `import()`, `eval` or `Function` | one case for each |

The last two are text checks on the source. They stop accidents and lazy
shortcuts; they are not a sandbox, and code review is still what establishes
what the action does.

### Inputs and fixed values

| value | source | reason |
|---|---|---|
| `deployment-owner` | input, one of `landing`, `blog`, `products` | selects a row of the site table |
| `input-directory` | input, relative, inside `GITHUB_WORKSPACE` | where the artifact was downloaded |
| `manifest-sha256` | input, 64 lowercase hex, from the `build` job output | binds the download to what `build` checked |
| `GITHUB_TOKEN` | step environment | the only credential |
| repository | constant `adhithyan15/coding-adventures`; must equal `GITHUB_REPOSITORY` | never from the artifact |
| ref | constant `heads/gh-pages` | never from the artifact |
| destination | constant `""` | what all three configs say today |
| retry limit | constant 3 (four attempts), as the CLI default | |
| allowed paths | site table in the action | see below |

**The site table** is publisher-side policy, new, and recorded in
[FM08](FM08-forme-deploy-runner.md) section 6.1. It is a frozen constant in
`src/site-table.js`, so it is read from the pinned commit; it is never read from
the run's commit or from the artifact. Because all three sites publish to the
root, ownership records stop a site from *overwriting* another site's file but
not from *creating* a file anywhere unclaimed. A compromised build could
otherwise add `engram/index.html`. The table limits each owner to the paths its
current record uses (read from `gh-pages` at `ff24614e038`):

| owner | workflow | allowed output paths | required index page | files recorded then |
|---|---|---|---|---|
| `landing` | `deploy-root.yml` | `index.html`, `assets/**` | `index.html` | 2 |
| `blog` | `deploy-blog.yml` | `blog/**`, `terminal/**` | `blog/index.html` | 96 |
| `products` | `deploy-products.yml` | `products/**`, `factory/**`, `about/**` | `products/index.html` | 2346 |

Adding a route therefore takes an action change and then a pin bump. A manifest
path outside its row fails the run before the target is read. **So does any path
in this owner's previous record that is outside its row**: the run fails closed
instead of deleting it. A manifest must also be non-empty and contain the
owner's index page, so an empty or truncated build cannot delete a site.

Whatever the table allows, a segment equal to `.git` in any letter case is
refused, in desired paths and in records. A `.github` segment or a `.nojekyll`
name is refused the same way unless the owner's row allows it by name; none does
today.

### Runtime self-checks

Before anything else, the action fails unless:

- `GITHUB_ACTION_REF` is 40 lowercase hex;
- `GITHUB_ACTION_REPOSITORY` is `adhithyan15/coding-adventures`;
- `GITHUB_WORKFLOW_REF` is exactly
  `adhithyan15/coding-adventures/.github/workflows/<owner's workflow>@refs/heads/main`.

These catch a call by tag or branch, a copy called from elsewhere and the wrong
owner in a workflow. They run inside the pinned code, but a caller controls the
job around it, so they are a second check and not the boundary. That the runner
sets these variables as described for a subdirectory `node24` action is
UNVERIFIED until the first deploy; a missing value fails closed.

### Verifying the input

Everything in the input directory is untrusted. Before any network access:

0. The action creates its work directory `RUNNER_TEMP/forme-publish` with mode
   0700, and refuses if it already exists.
1. `input-directory` is resolved and must be a real directory inside the
   workspace; no component of it may be a symbolic link.
2. It contains exactly `deploy-manifest.json` and `content/`. Every entry is
   examined with `lstat`; only directories and regular files with a link count
   of 1 are accepted. Files are opened with `O_NOFOLLOW`.
3. The SHA-256 of the manifest's bytes equals `manifest-sha256`; then the
   manifest is parsed with the rules of `parseDeployManifest`: no duplicate
   or unexpected keys, version 1, counts and totals that match, portable output
   paths (`validateOutputPath`), no duplicate or file/directory prefix
   collision, no `.forme` path.
4. FM08 limits, unchanged: 16,777,216 manifest characters, 100,000 files,
   100 MiB a file, 1 GiB in all, 2048 characters a path, 255 bytes a segment,
   and one size per digest.
5. `content/` holds exactly the set of `<base64url digest>.bin` names the
   manifest refers to, each with the declared size and SHA-256.
6. The manifest has at least one file and contains the owner's index page.

Bytes are written to Git from the buffer whose hash was just checked
(`git hash-object -w --stdin --no-filters`); a file is not reopened between check
and use.

### Ownership semantics, preserved

These are the semantics of `publishGitHubPagesSite` in
`forme-deploy-runner-github-pages-adapter`, matched against the adapter as of
commit `63013c184aeec76f09bde2c35987726f7b8a6d20`. The publisher restates them
in plain JavaScript; where this list and that code differ, the code is right and this
list is a bug.

**The record** is `.forme/deployments/<owner>.json`, serialized as today (same
key order, paths sorted the same way, one trailing newline) with one added key,
`sourceSha`, after `destination`:

```
{"version":1,"owner":o,"destination":d,"sourceSha":40-hex,
 "files":{path:{"sha256":base64,"gitBlobSha":hex},...}}
```

`sourceSha` is the `GITHUB_SHA` whose build was published. It is optional when
reading, so existing records stay valid.

**The adapter must accept it first.** `parseOwnership` in the adapter rejects
unexpected keys, and it reads every owner's record on every run. One record with
`sourceSha` would make every unconverted Forme deploy fail. So an adapter change
that accepts the optional key, and ignores it, merges before the publisher ever
writes. The adapter still writes records without it.

### Publishing only forward

Two controls stop an older build replacing a newer one.

1. Each `deploy-<site>.yml` keeps a workflow concurrency group per site and per
   ref, `forme-<owner>-${{ github.ref }}` with `cancel-in-progress: false`, and
   the checker requires it.
2. If this owner's record has a `sourceSha`, it must match `^[0-9a-f]{40}$`,
   checked before any use in a `git` command; anything else fails closed. The
   run's `GITHUB_SHA` must be that commit or a descendant of it. In a second
   bare repository the action fetches
   `main`'s commits without trees (`git fetch --filter=tree:0`, full history)
   and asks `git merge-base --is-ancestor`. If it cannot tell (the fetch fails,
   either commit is missing) it **fails closed**. It is checked again on every
   retry. The write-free plan on a pull request skips this and says so, since a
   merge commit is not on `main`.

**Reading a base state** (the head of `gh-pages`):

- Every `.json` entry of `.forme/deployments` must be a `100644` blob; at most
  1,024 records, 16 MiB each, 64 MiB together, 100,000 files each. Exact keys;
  the owner must match the file name.
- The target tree has at most 100,000 entries.
- No entry of mode `120000` (symbolic link) or `160000` (submodule) lies at or
  under this owner's allowed paths. This is stricter than the adapter.
- **Every** owner's recorded file, not only this owner's, must be a `100644`
  blob with the recorded blob id. Otherwise the run fails closed.

**Before writing** (all must hold):

- No two records claim the same path, or one claims a file where another claims
  a directory.
- This owner's record, if any, is bound to the same destination.
- No desired path collides with another owner's path in either of those ways.
- No desired path lies below an existing file, or names an existing directory.
- A desired path that is already a file must be in this owner's previous record.
  Equal content does not make an unowned file adoptable.
- The record count and total size after publication stay within the limits, and
  so does the new record itself.

**The change** is exactly: add or replace the desired files as `100644`; delete
the paths in this owner's previous record that are no longer desired; write this
owner's record. Every other entry keeps its mode and blob (some unowned files on
`gh-pages` are `100755` today).

**Unchanged.** If this owner's record already equals the desired one
(destination, `sourceSha`, and every file's digest and blob id), the run
succeeds without a commit. When only `sourceSha` differs, the publisher commits
the record alone. Otherwise the record would fall behind `main`, and a build
between the recorded commit and the newest one would be accepted. The adapter
would have made no commit here.

**A missing record** means this owner previously published nothing, as in the
adapter. It can then only create new paths.

**Not carried over: bootstrap adoption.** `--bootstrap-ownership` records
existing unowned files for a first deployment. All three records exist, so the
step does nothing today, and the publisher does not implement it. A lost or
inconsistent record makes the deploy fail closed; section 8 is the repair. The
two `deploy.bootstrap.json` files stay for that runbook.

### Git use and the single publication point

The action works in a new bare repository inside its work directory. It never creates
a working tree from `gh-pages`, so no file of that branch is written to disk and
no symbolic link in it can be followed.

```
fetch --depth=1 --filter=blob:none   head of gh-pages
ls-tree -r -z                        target tree and record blob ids
cat-file                             record blobs only
hash-object -w                       verified site files and the new record
read-tree / update-index             in a private index; mode 0 deletes
write-tree --missing-ok, commit-tree parent = the head just read
(verify the candidate, below)
push --porcelain  <commit>:refs/heads/gh-pages      never '+', never --force
```

The candidate commit is verified before the push: the adapter's checks (records,
shape, desired record present, stale paths gone) and, in addition, that the
difference between base and candidate trees is exactly the planned set.

The commit message stays `forme deploy: <owner>`, authored as
`github-actions[bot]`.

Rules for running `git`:

- Arguments are passed as an array, never through a shell. The remote URL, ref
  and options are constants; no value from the artifact is ever an argument.
  Paths reach `update-index` only on NUL-separated standard input.
- The child gets a minimal environment: `GIT_CONFIG_NOSYSTEM=1`,
  `GIT_CONFIG_GLOBAL=/dev/null`, `GIT_TERMINAL_PROMPT=0`, no inherited `GIT_*`
  variables, hooks disabled with `core.hooksPath=/dev/null`, and
  `protocol.allow=never` except `https`.
- The token is passed as an `http.https://github.com/.extraheader` value through
  `GIT_CONFIG_COUNT`/`KEY`/`VALUE` variables: never in an argument, a URL or a
  file. The encoded header is registered with `::add-mask::`. Only the `git`
  children that talk to the network get it.
- Text from `git`, the artifact or the branch is untrusted when logged. It is
  printed only between `::stop-commands::<token>` and `::<token>::`, where the
  token is random for the run. It is also stripped of control characters, `::`
  is neutralised where it starts a line after trimming white space, and `##[` is
  neutralised anywhere.

### Failures and retries

| outcome | action |
|---|---|
| push rejected as not a fast-forward | **fetch again**, re-read every record and the tree, and plan again; four attempts in all. No earlier base state is reused |
| push rejected for another reason (rule, permission) | fail, no retry |
| push ends ambiguously (connection lost, server error) | fetch; succeed only if this owner's record now equals the desired one, else fail as `INDETERMINATE` |
| fetch fails transiently (429, 502, 503, 504, connection) | bounded backoff, at most 30 s a wait |
| 401, 403, 404 | fail, no retry |
| any validation failure | fail, nothing pushed |

The push is the only publication point, and it is one ref update: the site
changes completely or not at all. The publisher never forces and never "undoes"
with a second push. Telling these cases apart from `git` output is text
matching, unlike the HTTP status codes the adapter uses; anything unrecognised
is treated as ambiguous.

### Tests

In the repository, run without network or token:

- unit tests with at least 95% line and branch coverage;
- property tests with a seeded generator: serialize/parse round trips; whatever
  the records and manifest, no file of another owner changes and only previous
  paths of this owner are deleted;
- fuzzing of the manifest, the records and `git` output;
- fault tests: each `git` call failing, and the ref moving between read and push;
- tests against a real local bare repository as the remote, including a
  concurrent writer;
- **differential tests** against the TypeScript core and adapter (below);
- negative controls for symlinks, hard links, extra files and escaping paths.

**The differential test is a required CI gate.** On generated states the two
implementations must accept or refuse alike and produce the same tree and record
bytes; the intended differences (site table, previous paths outside the row,
empty or index-less manifest, reserved names, tree modes, `sourceSha` and its
ancestry rule, no bootstrap) are listed in the test and nowhere else. The job runs whenever
`.github/actions/forme-publish/**`, its tests,
`forme-deploy-runner-core/**` or `forme-deploy-runner-github-pages-adapter/**`
changes, and `ci-gate` depends on it. A change to the adapter's behaviour
therefore cannot merge until the publisher matches, and updates the commit named
above. It runs without a token.

## 3. Changing the pin

The pin is the trust decision, so it moves on its own. **A pin may only change
in a separate, pin-only pull request**, and the checker enforces this:

1. A pull request changes the action and its tests. No pin changes.
2. After it merges, a second pull request changes only the 40-character value in
   the `uses:` lines, in every workflow that calls the action, and no other line
   of any file. It names the old and new commits and links the diff of
   `.github/actions/forme-publish` between them.

Checker rules:

- The reference is exactly
  `adhithyan15/coding-adventures/.github/actions/forme-publish@<40 lowercase
  hex>`. Tags, branches, short ids and `./` paths are refused. `uses:` values are
  **matched case-insensitively** when the checker looks for calls, since GitHub
  resolves owner and repository names without regard to case; a call that
  differs in case is found, and then refused.
- The commit is on `git rev-list --first-parent origin/main`, not merely an
  ancestor of it, so a commit from inside a merged branch cannot be pinned. A
  clone too shallow to decide **fails**; the `contracts` job already fetches full
  history. This also covers fork commits, which GitHub would resolve through the
  repository's fork network.
- A new pin is a descendant of the old one. A pin never goes back.
- **All calling workflows use the same pin.**
- The current pin is the latest value any of these workflows had on `main`, even
  if no workflow calls the action now. So removing a call and adding it again
  with another value is still a pin change.
- Against the merge base with `origin/main`: if a pin differs from the current
  pin, every changed line in the whole diff must be such a pin value. Otherwise
  the check fails.
- A pull request that introduces a first call (a workflow conversion) uses the
  current pin, if there is one, and may not change the action directory.
- The action directory passes the content rules of section 2 at the pin and at
  `HEAD`.

The commit to pin is the one that is on `main` after merging, which differs from
the branch commit when a pull request is squashed.

The checker runs from the pull request's own tree, so it catches mistakes, not
an author who also edits the checker. Code-owner review (the trust boundary
above) is the boundary.

## 4. Pull request validation

Each site gets `.github/workflows/forme-<site>-pr.yml`: `pull_request` only, the
same path filters as today, `permissions: contents: read`, checkout without
persisted credentials, and the same bootstrap, build, test, audit and plan
commands. The products one may also take the pull request snapshot, with
`pull-requests: read`; its output is never deployed. It uploads only reports. It has no `publish` job and uses no
`deploy-*` concurrency group. `deploy-<site>.yml` keeps `push`,
`workflow_dispatch` and, for products, `schedule`.

The two files must run the same build steps; a test compares them so that a
check added to one is not silently missing from the other.

**Live checks after publishing.** The availability and preserved-route checks
run repository code and can wait 30 minutes, so they leave the write job. They
become a fourth job, `verify-live`: `needs: publish`, `contents: read`, no
secrets, no concurrency group. It starts with the same re-run guard, so a re-run
cannot end green without having published.

A `verify-live` failure turns the run red. It does not hold the publish queue,
and it does not roll anything back: the publish already happened, and recovery
is a new commit.

## 5. Checker and simulator

### One entry script

The deploy checker, the writer-list rule and the pin rules run from a single
entry script, `.github/scripts/check_deploy.py`, invoked from the repository root
as:

```
python3 -I .github/scripts/check_deploy.py
```

`-I` keeps the script's directory, the current directory and the user's site
directory off `sys.path` (and ignores `PYTHON*` variables), so a file planted in
the tree cannot shadow a module the gate imports. The script is self-contained:
standard library and the installed PyYAML only, and **nothing from
`code/scripts/tests/`** or elsewhere in the repository. It is covered by the
`/.github/` owner line. The existing test module may test the script; the gate's
result is the script's exit status.

Planned negative test: with a `yaml.py` planted in `code/scripts/tests/` and
another in the repository root, each of which would make every check pass, the
script's result does not change.

### Checker

A second allowed publish shape, selected by the `publish` job's third step. The
`peaceiris` shape is unchanged. For the `forme-publish` shape:

- the I4 rule of section 1, with the guard allowlist holding the exact
  `GUARD_STEP`;
- exactly the three steps of section 1, with exactly those keys and `with`
  names; `deployment-owner` must be the owner assigned to that workflow;
- `manifest-sha256` is exactly the `needs.build.outputs` expression, and
  `build` has exactly that output and the inline step that sets it;
- the download name matches the one upload in `build`, whose path is exactly
  `code/sites/<site>/.forme/deploy-input`; the download has no `run-id`,
  `repository` or `github-token`;
- the only secret in the workflow is the publish step's `env.GITHUB_TOKEN`;
  `build` and `verify-live` have none;
- the pin rules of section 3;
- the workflow concurrency group of "Publishing only forward";
- the split shape's strict allowlists of workflow keys and job keys are kept,
  and extended only by what this shape needs (`schedule`, the `build` output,
  `verify-live`);
- the `timeout-minutes` value fixed in migration step 1; `schedule` allowed only
  for `deploy-products.yml`; `verify-live` allowed as the one job after
  `publish`;
- the action counts as a publisher everywhere the checker asks "does this step
  publish" or "is this workflow covered", so it cannot be used outside this
  shape.

**Reviewed writer list.** Independently of shape, and failing closed:

- A workflow **not** named in `code/specs/data/deploy-split/writers.json` must
  show that it cannot write. Either it declares `permissions` at workflow level
  with no write scope and no job widens it, or every one of its jobs declares
  its own read-only `permissions`. It also does not run `git push`.
- A workflow or job with **no `permissions` block** counts as a potential
  writer: it inherits the repository default, which may be write. `write-all`,
  any scope set to `write`, and a value the checker cannot read count too.
- Such a workflow fails the checker until it is made read-only or added to the
  list, which needs code-owner review.

The list starts with what `main` has at the time,
`retire-language-ladder.yml` and the release workflows included. When this was
written, 37 of 60 workflows had a write scope or a `git push`, and none of the
others lacked a `permissions` block.

Planned negative tests, each for a workflow that is not on the list and must
fail: no `permissions` anywhere; one job with no block and no workflow-level
block; read-only at workflow level with one job widening it to
`contents: write`; `permissions: write-all`; and a `git push` step under
read-only permissions.

**Residual risk:** a push made from a script, or through an API call or another
credential, is not visible in the workflow text. Only owner review of
`/.github/` catches it, and a script outside `/.github/` can change without
that review.

**Follow-up, to be filed as an issue:** some listed release writers run
repository scripts in a job with `contents: write`. The list records them; it
does not make them safe.

Each rule gets a test that breaks it and expects a failure.

### Simulator

- A new step kind for the pinned action. An action of the same name with any
  other reference stays `UNRESOLVED`.
- The deploy input is an artifact whose contents are the checked build output.
  The build counts as checked when `npm run build` (which ends in `verify.ts`)
  and the tests have succeeded and no later step writes into the deploy input.
- The publish step's faults: verification failure, ref moved, ambiguous push,
  permission refused, lost runner.
- The publish step is one atomic ref update: success changes the site's published
  version, every other outcome leaves it, and `INDETERMINATE` may be either but
  is never green.

Invariants, to be proved by SAT as for the split sites:

| | statement for this shape |
|---|---|
| I1 | publish only if `build` and its verification succeeded in the same run for the same commit |
| I4 | every step in a job with any write permission is either (a) an inline guard from the fixed allowlist, or (b) a `uses:` that is either (i) a local action of this repository at a 40-hex commit that is an ancestor of `main` and differs from `github.sha`, or (ii) a third-party action at a 40-hex SHA on the checker's exact reviewed allowlist; the job has no checkout and no `run` that executes workspace or artifact content |
| I5 | every injected failure ends non-success; a re-run neither publishes nor ends green |
| I7 | only `main` content is published |

I4 is worded this way because `forme-publish` is repository code that runs with
write permission, from an earlier commit; the model treats it like any other
pinned action, and section 3 is what justifies that. Ancestry is a fact the
model is given by the checker, not one it proves. The proof does not show the
pinned code is correct. It does not model ownership or deletion either; those are
covered by the tests of section 2.

## 6. Migration

Each step is its own pull request, and each leaves every site deployable.

1. **Publisher, plan entry point and tests**, with the differential gate and
   the adapter change that accepts `sourceSha`. Nothing calls the action. Run the plan against the live `gh-pages` for all
   three owners and compare with `npm run deploy:dry-run`. **Measure the publish
   time** on an `ubuntu-latest` runner: the whole run for the real products
   input, pushing to a local bare repository seeded from `gh-pages`. The run
   includes the treeless fetch of `main`. Set `<T>` to about three times that,
   in this spec and the checker. The measurement
   leaves out the push to GitHub, so compare again after step 4.
2. **Checker and simulator** for the second shape, plus the pin rules.
3. **`landing`**, the first real site. **Hard precondition:** the `CODEOWNERS`
   change has merged, and the owner has confirmed that the ruleset on `main`
   requires code-owner review **and** either "dismiss stale pull request
   approvals when new commits are pushed" or "require approval of the most
   recent reviewable push", and has confirmed the ruleset's bypass list.
   Then split the workflow, add
   `forme-landing-pr.yml`, pin the commit from step 1. It has two files and a hashed asset name, so a change to the
   page exercises stale deletion at the smallest size. After the first deploy
   check the commit on `gh-pages` (only `index.html`, `assets/**` and
   `.forme/deployments/landing.json` differ), the live page, and that GitHub
   Pages rebuilt.
4. **`blog`**, then **`products`** (largest, scheduled, preserved routes). Watch
   one scheduled products run.
5. Remove the exemptions for the three workflows. Remove `npm run deploy` only
   if nothing else uses it.

**Existing records** are not rewritten. The first run through the new publisher
reads them as they are.

**Rollback** in the mixed period is reverting that site's workflow pull request.
That restores the old write-job shape, in which repository code can reach the
write token, and needs its exemption entry back. The adapter reads records with
`sourceSha` once it has the change from step 1, and writes them without it, so
the forward-only check starts again at the next publish by the action.

**Old runs.** GitHub allows a run to be re-run for 30 days, with the workflow of
that run. Re-running a run from before the conversion therefore uses the old
write-job shape, and its repository code holds the token. What it does next
depends on its commit:

- **Before the adapter change:** its adapter rejects a record that has
  `sourceSha` and fails closed.
- **Between the adapter change and the conversion:** its adapter accepts the
  record, publishes that older build, and writes the record **without**
  `sourceSha`. Newer content can be replaced, and the forward-only check is off
  until the next publish by the action writes the key again.

Both exposures end 30 days after the last pre-conversion run.

**Mixed period.** Converted and unconverted workflows share the
`gh-pages-deployment` group, so they take turns. Writers outside the group are
handled by the non-forced push.

## 7. Threat model

Trusted: GitHub, the runner image (including `node` and `git`), the pinned
actions, reviewers, and the content the `main` build produces.

**The token is visible to every action in the publish job**, not only to the
step that is given it: an action can read `github.token`. `download-artifact`
runs there too. Trusting both pinned actions with the write token is an
assumption of this design.

| threat | CWE | control |
|---|---|---|
| repository or dependency code obtains the write token | CWE-829, CWE-250 | publish job runs none of it |
| a pull request changes the publisher and uses it at once | CWE-829 | first-parent commit pin; pin-only change; content rules |
| a pinned id that resolves to fork or branch code, or an old flawed publisher | CWE-494 | first-parent check; pins only move forward |
| a weakened checker, workflow or action is merged unseen | CWE-693 | code-owner review, once in force |
| another workflow is given write access, explicitly or by default | CWE-250, CWE-276 | reviewed writer list, fail closed |
| an older build replaces a newer one | CWE-362 | workflow concurrency; `sourceSha` ancestry, fail closed |
| an empty or broken build deletes a site | CWE-20 | non-empty manifest with the index page |
| artifact path escapes the deploy root | CWE-22 | portable-path rules, site table, no checkout of the target |
| links in the artifact or branch | CWE-59 | `lstat`, `O_NOFOLLOW`, link count 1; the branch is never materialised |
| file swapped between check and use | CWE-367 | hash and write the same buffer |
| artifact replaced or taken from another run | CWE-345 | manifest hash as a job output; download limited to the current run |
| work directory planted by an earlier step | CWE-377, CWE-379 | fresh, mode 0700, refused if it exists |
| writing `.git`, `.github` or `.nojekyll` | CWE-22, CWE-73 | reserved names, any letter case for `.git` |
| link or submodule already under an owner's paths | CWE-59 | modes `120000` and `160000` refused |
| action called by tag, from elsewhere or for the wrong owner | CWE-829 | runtime self-checks |
| malformed manifest or record | CWE-20 | strict parsers, fail closed |
| resource exhaustion | CWE-400, CWE-770 | FM08 limits, checked before reading content; job timeout |
| option or command injection into `git` | CWE-88, CWE-78 | argument arrays, constants, NUL-separated input |
| token in logs, arguments or files | CWE-532, CWE-214 | environment configuration, mask, filtered output |
| forged log commands | CWE-117 | `stop-commands` around untrusted text, plus filtering |
| one site overwrites or deletes another's files | CWE-863, CWE-284 | ownership records, site table |
| lost update between publishers | CWE-362 | non-forced push, replan, job group |
| push outcome unknown | CWE-754 | confirm by reading, else red |

### What remains

- **A compromised build chooses the site's content.** The manifest and its hash
  prove that what is published is what `build` produced, not that it is honest.
  The most it can do is publish bad files within that owner's allowed paths and
  delete that owner's own files.
- Artifact transport integrity rests on GitHub's artifact service.
- A mistake in the publisher that passes review is pinned until it is fixed and
  the pin moved.
- Anyone who can merge a change to `.github/` can point the job elsewhere.
- A push made by a script that a listed or read-only-looking workflow runs is
  caught only by owner review of `/.github/`, not by the writer list. That
  review sees the workflow, not a later change to a script outside `/.github/`.
- A branch pushed to this repository can carry its own workflow asking for
  `contents: write`. Nothing here changes that; branch rules on `gh-pages` or a
  protected environment would, and are separate work.
- `queue: max` holds 100 waiting publishes, and GitHub does not guarantee their
  order. An older build that arrives after a newer one is refused and goes red.
  This holds only while the record carries `sourceSha`, and it assumes `main`'s
  history is not rewritten.
- Another writer changing an owned file makes every Forme deploy fail until it
  is repaired. That is intended.
- **History growth.** Every publish adds a commit to `gh-pages`, in this
  repository. GitHub's published limits are: published sites no larger than
  1 GB, a recommended 1 GB for the source repository, and a 10-minute Pages
  deployment timeout. The current sizes are not measured here. The publisher
  never rewrites history; any squash of `gh-pages` is a separately reviewed
  force-push procedure with every deploy stopped, outside this spec.

### Other writers of `gh-pages`

22 workflows publish with `peaceiris/actions-gh-pages` at `84c30a85c199` (v4.1.0),
every one with `keep_files: true` and a non-empty `destination_dir`. From that
commit's `src/git-utils.ts`: with `keep_files` true, existing files in the
destination are not removed; new assets are copied into the destination
directory; a `.git` directory in the publish directory is deleted first; the push
is not forced unless `force_orphan` is set. So they do not reach the root
`.forme/`, and none of their `destination_dir` values overlaps a path in the
site table. Not verified: where the action writes `.nojekyll`, and that no
publish directory contains a `.forme` directory (it would land under
`destination_dir`, not at the root). `keep_files` preserves files; it does not
stop a writer replacing a file of the same name inside its own destination.

`retire-language-ladder.yml` also writes: it clones `gh-pages` at depth 1, runs
`git rm -r language-ladder`, commits and pushes without force, in the
`gh-pages-deployment` group. It touches nothing in the site table or `.forme/`.

## 8. Runbook: repairing an ownership record

For a deploy failing with "does not match its recorded Git blob" (a recorded
file changed or vanished) or "would overwrite an unowned target blob" (the record
is missing or behind). This is manual work by a maintainer with their own
credentials. No workflow does it.

1. Disable the three Forme deploy workflows and let running publishes finish.
2. Fetch `gh-pages` with history. Find the cause with
   `git log --stat -- .forme/deployments/<owner>.json <failing path>`. Fix the
   writer that caused it before repairing.
3. **A recorded file was changed or removed:** restore it from the last commit
   where it matched the record.
4. **The record was deleted or damaged:** restore it from the last good commit,
   and confirm each file it lists has the recorded blob id at the head
   (`git ls-tree`).
5. Commit steps 3 or 4 as an ordinary commit and push without force. If the push
   is rejected, start again from step 2.
6. **No good record exists:** write a `deploy.bootstrap.json` listing the exact
   files and digests to adopt, have it reviewed, run
   `forme deploy --bootstrap-ownership` with `--dry-run`, then without. The
   second command records ownership and then publishes the given build.
7. Run the publisher's plan for all three owners; all must pass.
8. **A run refused because `sourceSha` is not an ancestor of its commit** is
   normally correct: run the newest commit. If `main`'s history was rewritten,
   remove the `sourceSha` key from the record in an ordinary reviewed commit.
9. Re-enable the workflows and start a new run (`workflow_dispatch` or a new
   commit). Re-runs are refused.

## 9. Open questions

**How do pull requests get owner approval?** The only code owner is
`@adhithyan15`, and agents open pull requests under that account. GitHub does not
let an author approve their own pull request. So a required code-owner review
needs either a bypass for the owner or a second account (for the agents, or as a
second owner). The choice is the owner's, and it is part of the trust boundary: a
bypass that any session acting as the owner can use leaves no independent review
of that session's changes.
