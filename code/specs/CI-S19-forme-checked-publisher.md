# CI-S19: A checked publisher for the Forme sites

## Status

Proposed. Specification only; nothing below is implemented.

It depends on two pieces of work that are not on `main` when this is written:

- **CI-S18**, the fake GitHub Actions runner (`CI-S18-github-runner-simulator.md`);
- the split of the deploy workflows into `refuse-rerun`, `build` and `publish`,
  together with the checker in
  `code/scripts/tests/test_deploy_workflows_drop_checkout_credentials.py`.

Those must merge first. Section, rule and invariant names below refer to them.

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
   deploy:dry-run            (data)       forme-publish@<sha>  <- only step
   upload deploy input                                            with a token
        |                                          |
        runs the commit's code                     runs old, reviewed code
        cannot write                               treats the artifact as data
```

## 1. Workflow shape

### `refuse-rerun`

Unchanged from the split shape.

### `build`

`permissions: contents: read` (products also `pull-requests: read`, for its
activity snapshot). Checkout with `persist-credentials: false`. It runs, in this
order: bootstrap, the site build (which includes `verify.ts`), tests, audits,
`deploy:dry-run`, and the upload of the deploy input.

**What the dry run needs.** `forme deploy --dry-run` reads the target ref,
commit, trees and ownership blobs of this repository through
`createGitHubRestReadBoundary`, which can only issue `GET`. It works
anonymously, but anonymous calls are limited to 60 an hour per address, shared
by every job on that runner address. So the dry-run step, and no other added
step, gets:

```yaml
env:
  GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}
```

In this job that token is **read-only**, because the job's `permissions` say so.
The permission block is the control; the token's name is the same in both jobs.
Code from the commit can read this token. It grants read access to a public
repository (and, for products, to its pull request list).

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

### `publish`

Exactly three steps, in this order:

```yaml
publish:
  needs: [refuse-rerun, build]
  if: github.ref == 'refs/heads/main'
  runs-on: ubuntu-latest
  timeout-minutes: 30
  permissions:
    contents: write
  concurrency:
    group: gh-pages-deployment
    cancel-in-progress: false
    queue: max
  steps:
    - name: Guard against re-runs          # the existing GUARD_STEP
    - uses: actions/download-artifact@<pinned sha>
      with:
        name: forme-<owner>-deploy-input
        path: forme-deploy-input
    - uses: adhithyan15/coding-adventures/.github/actions/forme-publish@<40-hex>
      with:
        deployment-owner: <owner>
        input-directory: forme-deploy-input
      env:
        GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}
```

No checkout, no `setup-node`, no npm, no `run` step other than the guard. The
token appears in one step.

## 2. The publisher action

### Layout

```
.github/actions/forme-publish/
  action.yml          runs: { using: node24, main: src/main.js }  (no pre, no post)
  src/*.js            hand-written JavaScript, committed as it runs
  README.md
code/scripts/tests/forme_publish/     tests (node:test, Node built-ins only)
```

The action imports only Node built-ins and runs the `git` program on the runner.
It has no `node_modules`, no install, no bundling step and no generated file, so
a reviewer reads exactly what executes. Tests live outside the action directory
and are run by CI from the pull request's own tree, without a token.

`git` and the filesystem are passed into the core as arguments (injected), so
tests substitute fakes without patching anything (CI-S16). `main.js` is the only
file that reads the environment and builds the real ones.

### Inputs and fixed values

| value | source | reason |
|---|---|---|
| `deployment-owner` | input, one of `landing`, `blog`, `products` | selects a row of the site table |
| `input-directory` | input, relative, inside `GITHUB_WORKSPACE` | where the artifact was downloaded |
| `GITHUB_TOKEN` | step environment | the only credential |
| repository | constant `adhithyan15/coding-adventures`; must equal `GITHUB_REPOSITORY` | never from the artifact |
| ref | constant `heads/gh-pages` | never from the artifact |
| destination | constant `""` | what all three configs say today |
| retry limit | constant 3 (four attempts), as the CLI default | |
| allowed paths | site table in the action | see below |

**The site table** is new; FM08 has no equivalent. Because all three sites
publish to the root, ownership records stop a site from *overwriting* another
site's file but not from *creating* a file anywhere unclaimed. A compromised
build could otherwise add `engram/index.html`. The table limits each owner to
the paths its current record uses (read from `gh-pages` at `ff24614e038`):

| owner | allowed output paths | files recorded then |
|---|---|---|
| `landing` | `index.html`, `assets/**` | 2 |
| `blog` | `blog/**`, `terminal/**` | 96 |
| `products` | `products/**`, `factory/**`, `about/**` | 2346 |

Adding a route therefore takes an action change and then a pin bump. A manifest
path outside its row fails the run before the target is read. The table limits
desired paths only; deletion is governed by the ownership record, as before.

### Verifying the input

Everything in the input directory is untrusted. Before any network access:

1. `input-directory` is resolved and must be a real directory inside the
   workspace; no component of it may be a symbolic link.
2. It contains exactly `deploy-manifest.json` and `content/`. Every entry is
   examined with `lstat`; only directories and regular files with a link count
   of 1 are accepted. Files are opened with `O_NOFOLLOW`.
3. The manifest is parsed with the rules of `parseDeployManifest`: no duplicate
   or unexpected keys, version 1, counts and totals that match, portable output
   paths (`validateOutputPath`), no duplicate or file/directory prefix
   collision, no `.forme` path.
4. FM08 limits, unchanged: 16,777,216 manifest characters, 100,000 files,
   100 MiB a file, 1 GiB in all, 2048 characters a path, 255 bytes a segment,
   and one size per digest.
5. `content/` holds exactly the set of `<base64url digest>.bin` names the
   manifest refers to, each with the declared size and SHA-256.

Bytes are written to Git from the buffer whose hash was just checked
(`git hash-object -w --stdin --no-filters`); a file is not reopened between check
and use.

### Ownership semantics, preserved

These are the semantics of `publishGitHubPagesSite` in
`forme-deploy-runner-github-pages-adapter`. The publisher restates them in
JavaScript; where this list and that code differ, the code is right and this
list is a bug.

**The record** is `.forme/deployments/<owner>.json`, serialized exactly as
today (same key order, paths sorted the same way, one trailing newline), so
existing records stay valid and no migration of their format is needed:

```
{"version":1,"owner":o,"destination":d,
 "files":{path:{"sha256":base64,"gitBlobSha":hex},...}}
```

**Reading a base state** (the head of `gh-pages`):

- Every `.json` entry of `.forme/deployments` must be a `100644` blob; at most
  1,024 records, 16 MiB each, 64 MiB together, 100,000 files each. Exact keys;
  the owner must match the file name.
- The target tree has at most 100,000 entries.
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
(destination, and every file's digest and blob id), the run succeeds without a
commit.

**A missing record** means this owner previously published nothing, as in the
adapter. It can then only create new paths.

**Not carried over: bootstrap adoption.** `--bootstrap-ownership` records
existing unowned files for a first deployment. All three records exist, so the
step does nothing today, and the publisher does not implement it. If a record is
ever lost, the deploy fails closed on the first existing file, and repair is a
reviewed, manual use of the Forme CLI. The two `deploy.bootstrap.json` files stay
for the dry run.

### Git use and the single publication point

The action works in a new bare repository under `RUNNER_TEMP`. It never creates
a working tree from `gh-pages`, so no file of that branch is written to disk and
no symbolic link in it can be followed.

```
fetch --depth=1 --filter=blob:none   head of gh-pages
ls-tree -r                           target tree and record blob ids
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
- Text from `git`, the artifact or the branch is stripped of control characters
  and of leading `::` before it is logged.

### Failures and retries

| outcome | action |
|---|---|
| push rejected as not a fast-forward | read the new head and plan again from it; four attempts in all |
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
- **differential tests** against the TypeScript core and adapter: on generated
  states both accept or refuse alike and produce the same tree and record bytes;
- negative controls for symlinks, hard links, extra files and escaping paths.

## 3. Changing the pin

The pin is the trust decision, so it moves on its own:

1. A pull request changes the action and its tests. No pin changes.
2. After it merges, a second pull request changes only the 40-character value in
   one or more `uses:` lines (plus its changelog shard if one is required). It
   names the old and new commits and links the diff of
   `.github/actions/forme-publish` between them.

Checker rules:

- The reference is exactly
  `adhithyan15/coding-adventures/.github/actions/forme-publish@<40 lowercase
  hex>`. Tags, branches, short ids and `./` paths are refused.
- The commit is an ancestor of `origin/main`
  (`git merge-base --is-ancestor`) and contains
  `.github/actions/forme-publish/action.yml`. A clone too shallow to decide
  **fails**. Reachability matters because GitHub resolves a commit id through
  the repository's fork network, so an id can name code that was never merged.
- Comparing with the base branch: a change to an existing pin value comes with
  no other change to a workflow or to the action directory.

The commit to pin is the one that is on `main` after merging, which differs from
the branch commit when a pull request is squashed.

The checker runs from the pull request's own tree, so it catches mistakes, not
an author who also edits the checker. Review of `.github/` and of the checker is
the boundary. A `CODEOWNERS` entry with required review is recommended and is
outside this spec.

## 4. Pull request validation

Each site gets `.github/workflows/forme-<site>-pr.yml`: `pull_request` only, the
same path filters as today, `permissions: contents: read`, checkout without
persisted credentials, and the same bootstrap, build, test, audit and dry-run
commands. It uploads only reports. It has no `publish` job and uses no
`deploy-*` concurrency group. `deploy-<site>.yml` keeps `push`,
`workflow_dispatch` and, for products, `schedule`.

The two files must run the same build steps; a test compares them so that a
check added to one is not silently missing from the other.

**Live checks after publishing.** The availability and preserved-route checks
run repository code and can wait 30 minutes, so they leave the write job. They
become a fourth job, `verify-live`: `needs: publish`, `contents: read`, no
secrets. It must not hold the `gh-pages-deployment` group.

## 5. Checker and simulator

### Checker

A second allowed publish shape, selected by the `publish` job's third step. The
`peaceiris` shape is unchanged. For the `forme-publish` shape:

- exactly the three steps of section 1, with exactly those keys and `with`
  names; `deployment-owner` must be the owner assigned to that workflow;
- the download name matches the one upload in `build`, whose path is exactly
  `code/sites/<site>/.forme/deploy-input`;
- the only secret in `publish` is that step's `env.GITHUB_TOKEN`;
- in `build`, `secrets.GITHUB_TOKEN` is allowed only as the `env` of the exact
  dry-run step, in a job whose permissions are read-only;
- the pin rules of section 3;
- `timeout-minutes: 30` for this shape; `schedule` allowed only for
  `deploy-products.yml`; `verify-live` allowed as the one job after `publish`;
- the action counts as a publisher everywhere the checker asks "does this step
  publish" or "is this workflow covered", so it cannot be used outside this
  shape.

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
| I4 | no job that checks out, or runs code **from the run's commit**, holds write permission |
| I5 | every injected failure ends non-success; a re-run neither publishes nor ends green |
| I7 | only `main` content is published |

I4 needs the added words. `forme-publish` is repository code that runs with
write permission, from an earlier commit; the model treats it like any other
pinned action, and section 3 is what justifies that. The proof does not show the
pinned code is correct. It does not model ownership or deletion either; those are
covered by the tests of section 2.

## 6. Migration

Each step is its own pull request, and each leaves every site deployable.

1. **Publisher and tests** (`.github/actions/forme-publish/`). Nothing calls it.
   Run it once in write-free mode against a fetched copy of the live
   `gh-pages` for all three owners, and compare the planned changes with
   `npm run deploy:dry-run`. "Write-free" is a test entry point; the action
   itself has no dry-run input.
2. **Checker and simulator** for the second shape, plus the pin rules.
3. **`landing`**: split the workflow, add `forme-landing-pr.yml`, pin the commit
   from step 1. It has two files and a hashed asset name, so a change to the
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

**Rollback** is reverting that site's workflow pull request. Records written by
either publisher are readable by the other.

**Mixed period.** Converted and unconverted workflows share the
`gh-pages-deployment` group, so they take turns. Writers outside the group are
handled by the non-forced push.

## 7. Threat model

Trusted: GitHub, the runner image (including `node` and `git`), the pinned
actions, reviewers, and the content the `main` build produces.

| threat | CWE | control |
|---|---|---|
| repository or dependency code obtains the write token | CWE-829, CWE-250 | publish job runs none of it; token in one step |
| a pull request changes the publisher and uses it at once | CWE-829 | full-commit pin reachable from `main`; pin-only change |
| a pinned id that resolves to fork code | CWE-494 | ancestor check |
| artifact path escapes the deploy root | CWE-22 | portable-path rules, site table, no checkout of the target |
| links in the artifact or branch | CWE-59 | `lstat`, `O_NOFOLLOW`, link count 1; the branch is never materialised |
| file swapped between check and use | CWE-367 | hash and write the same buffer |
| malformed manifest or record | CWE-20 | strict parsers, fail closed |
| resource exhaustion | CWE-400, CWE-770 | FM08 limits, checked before reading content; job timeout |
| option or command injection into `git` | CWE-88, CWE-78 | argument arrays, constants, NUL-separated input |
| token in logs, arguments or files | CWE-532, CWE-214 | environment configuration, mask, filtered output |
| forged log commands | CWE-117 | filtered output |
| one site overwrites or deletes another's files | CWE-863, CWE-284 | ownership records, site table |
| lost update between publishers | CWE-362 | non-forced push, replan, job group |
| push outcome unknown | CWE-754 | confirm by reading, else red |

### What remains

- **A compromised build chooses the site's content.** The manifest proves the
  artifact is self-consistent, not that it is honest (CWE-345). The most it can
  do is publish bad files within that owner's allowed paths and delete that
  owner's own files.
- Artifact transport integrity rests on GitHub's artifact service.
- A mistake in the publisher that passes review is pinned until it is fixed and
  the pin moved.
- Anyone who can merge a change to `.github/` can point the job elsewhere.
- A branch pushed to this repository can carry its own workflow asking for
  `contents: write`. Nothing here changes that; branch rules on `gh-pages` or a
  protected environment would, and are separate work.
- `queue: max` holds 100 waiting publishes, and GitHub does not guarantee their
  order, so an older build can publish after a newer one (I3, not proved).
- Another writer changing an owned file makes every Forme deploy fail until it
  is repaired. That is intended.
- The read token is visible to build code.

## Open questions for review

1. Is the site table (section 2) wanted? It is an addition to FM08.
2. Is dropping bootstrap adoption acceptable?
3. Is `verify-live` the right home for the live checks?
4. Publish timeout: today's deploy job allows 60 minutes. 30 is a proposal; a
   first products deploy time should be measured.
