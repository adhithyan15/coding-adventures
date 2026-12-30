# TypeScript file-dependency consumer guard (#24083, stage 1)

## Source and release boundary

The directed-graph source-entry repair is queued at
`claude/directed-graph-src-entry-1798470545@e8127e36666cfac90bc5134df842c448809e7069`
(`directed-graph/package.json` blob `c446cf38`). This item stacks on that
branch without changing it. At spec time, main was
`30d5d81c0afacc8d124755f5527235c928d5cc1e` and still contained the
dist-only entry (blob `03a19336`). Issue #24070 owns that repair. This spec
covers only #24083's static metadata guard. CI-S19 requires the owner branch
to merge and this child to restack onto its squash before release preflight
or queueing; a reviewed warehouse child is not release-ready.

## Metadata graph and BUILD fronts

Inventory tracked `package.json` files under TypeScript packages and programs.
Stage 1 checks the directed-graph provider and every package/program that
reaches it through one or more local `file:` edges, including consumers added
after this guard lands. It does not freeze a list of package names. A wider
repo-wide check remains #24083 follow-up because the first exploratory census
found substantial inherited debt outside this source-consumer closure.
Resolve local `file:` paths in both
`dependencies` and `devDependencies` relative to the declaring package;
require an in-repository tracked target `package.json`. Walk the transitive
closure, report cycles/invalid targets, and use a deterministic order.
Registry dependencies are out of scope. A test dependency still counts.

Inspect each existing `BUILD` and `BUILD_windows` independently. Where no
Windows override exists, `BUILD` is also the Windows front under the build
tool's front selection. Follow only actual command grammar used by these
fronts: lines are independent shells; recognize `npm ci` with `--prefix` or
a shell-local `cd`, including `cd ... && npm ci`. Comments, quoted prose and
`echo` are not installs. Resolve each install to a package directory. Every
transitive local dependency must be installed before the consuming package's
own `npm ci` or first executable load, with each dependency installed before
its dependents. A duplicate late install cannot repair a missing early one.
Unsupported syntax that could affect install/load order produces a stable
violation fingerprint. An unchanged legacy front can remain under the
trusted-base ratchet; a new/changed unsupported form fails until the parser
models it or the front is repaired.

For the directed-graph anchor with a source consumer, resolve its plain ESM entry with
Node's condition priority: an applicable `exports.import`/`exports.default`
takes precedence over `main`, and an unused `main` does not create a
violation. If the selected entry resolves under `dist/` or a literal
package-local `compilerOptions.outDir` in a tracked `tsconfig.json`, every
transitive consumer front must build directed-graph after its prerequisites
and before each intervening dependent's install/load, as well as before the
final consumer's install/load. A name mentioned in a comment or a command
that does not build the provider is insufficient. An inherited `outDir`
alone is not evidence that a selected source entry is build output; stage 1
does not guess it. Unresolvable selected ESM entry syntax is a ratcheted
unsupported-format violation. Type-only, `require` and subpath entries are reported
separately and not silently treated as plain ESM import entries. Test that
`exports.import` pointing to source overrides an otherwise dist-only `main`.

## Trusted merge-base ratchet and CI

Compute the same deterministic violation fingerprints against the exact
trusted merge-base metadata blobs and the candidate tree. Require the base
commit to be an ancestor of the candidate; retain exact object IDs for
input provenance and changed-file inventory, not package-name allowlists.
Semantic missing/order keys remain stable across irrelevant BUILD comments;
unsupported command fingerprints include the command bytes. A new or worsened missing-install, wrong-order or
dist-entry violation fails. Existing violations may remain until separately
repaired, and removing one passes. Missing history, unreadable blobs, path
escape, symlink target, duplicate/ambiguous package directory, or invalid
JSON fails closed. The receipt must show baseline and candidate counts for
Linux and Windows fronts and bound the known legacy debt. No candidate file
or manifest can add its own exception. This first warehouse item compares
against the exact queued owner head; release restack must recompute against
the later trusted main squash.

Register the checker plus tests through `portfolio_checks.d` so the existing
metadata-contracts job executes them. The queued owner branch's CI has an
unconditional contracts job; current main has a metadata selector, which
must require that job for any changed `package.json`, BUILD/BUILD_windows,
checker or registry while top-level prose-only edits retain the fast path.
The portfolio runner does not pass a diff-base environment variable on the
queued owner branch. For a hosted pull request, derive the base from the
GitHub event's `pull_request.base.sha` and require it to equal the checkout
merge commit's first parent. For a push on main, use the event's `before`
commit; for a main schedule or manual run, use `HEAD^1`. Reject missing,
malformed, nonancestor or candidate-selected event bases. An explicit
`--base` is for local exact-tree checks and temporary Git test fixtures;
the registered CI command must not supply it. Test PR, push, schedule and
missing-event cases. Run the normal
validated planner and report actual optional build-tool port flags; do not
edit `ci.yml` or trigger unrelated ports to run this check.

## Verification and limit

Use a clean fixed-tree positive for `directed-graph -> cli-builder ->
unix-tools` on both applicable fronts. Run temporary Git-tree negatives for
omitted transitive install, wrong leaf-to-root order, fake name in a comment,
and a new dist-only ESM entry without a provider build, all through the same
checker. Test repair removes a baseline violation and candidate metadata
cannot self-authorize a new one. Add seeded replayable small DAGs with an
independent topological-order model; bound seeds and graph size in receipt.
Node 22/24 source and installed consumer controls cover only meaningful
package contracts. Run global doc-shard, boundary, corpus, CI-S19/security
and normal plans on the final exact tree. SAT feasibility receives a bounded
note; finite tests do not prove every possible shell command.

Issue #24083 still owns the broader repo-wide metadata and other-provider
dist-entry generalization,
stage 2 (clean ignored output before selected consumer BUILDs and scheduled
census), and the distinct pack-time entry
rewrite before publication. Neither is implemented or claimed here.
