# PORTFOLIO01 — Explicit no-bytecode Python check children

Work item #22314 under workflow follow-up #22310. This bounded dispatcher repair
starts from actual main6ca5cbe7493cce7179d9d68642ee48e056a7d0e8. Commit this
contract before tests/code. It adds no registry check, executor, dependency,
capability grant, release evidence format or qualification authority.

## 1. Concrete problem and direct-child contract

portfolio_checks.run currently launches registered scripts in isolated Python
mode and unittest discovery in normal path mode. A parent's -B is not inherited,
and isolated children ignore PYTHON* environment configuration. During a local
finite-object source-DATA check, a successful child rewrote four preexisting
shared pyc files. Both states were preserved and exact prior copies restored;
that incident is distinct from a failing functional test or package verdict.

Every direct registered Python child must explicitly receive -B in its argv.
Script execution is [sys.executable, -I, -B, script, ...]; unittest execution is
[sys.executable, -B, -m, unittest, discover, ...]. Retain the current same
interpreter, root cwd, script isolation and unittest import behavior. Do not add
shells, process wrappers, registry options, environment mutation or alternate
backends. Reuse the existing application-owned subprocess boundary.

-B prevents automatic import bytecode writes in that interpreter. It does not
remove existing pyc files, prevent explicit filesystem writes, isolate a hostile
check or configure every descendant process. No sandbox, authority attenuation,
complete effects or source/runtime/origin/F8/F13 qualification follows.

## 2. Preserve the existing dispatcher

Keep registry schema/path/command validation, empty/missing refusal, sorted
check and command ordering, continued execution after failure, return values,
stdout/stderr routing and the existing logical registry-command log text exact.
The only production behavior change is the explicit child flag. Other production
bytes, imports, defaults and command validation must remain exact except a small
comment explaining why the flag belongs here rather than in the caller.
No CI workflow, JSON registry entry, policy count/cap or skip changes.

## 3. Actual owned subprocess controls before implementation

Add separate script and unittest regression controls using only fixed harmless
owned Python files and peer modules. Place the entire fixture under the selected
worktree, and clean it after each control. Use a real outer Python driver with
-I and -B to import the actual dispatcher. Pass explicit child environment data
without PYTHONDONTWRITEBYTECODE; never mutate os.environ or replace imported
functions, subprocesses, modules, standard streams or host services.

Each mode runs through actual registry loading and run. Its child imports its
owned peer, checks sys.dont_write_bytecode and confirms no pyc/cache directory
was created inside the owned scope. The isolated script also keeps its existing
isolated flag; the unittest route retains normal path handling. No shared module
or source factory is executed as a candidate. Source-side parent imports stay
no-bytecode even during the expected failure.

Commit the controls and demonstrate genuine failure on both old launch modes
with the production source unchanged. Then insert the flag and require both
actual routes to succeed. Keep the seven existing safe registry contracts and
the required metadata activation check. Retain their unchanged assertions and
fixtures; do not run or call legacy replacement-dependent methods passed.

## 4. Verification, custody and delivery

Run the two new controls plus eight safe previous contracts, meaningful run
function statement/branch coverage, Ruff and complete scoped policy against the
unchanged whole current ledger. Existing legacy findings remain recorded and
unmigrated. Run full-view documentation/lessons/quirks/whitespace and update the
registry README and one root changelog shard. Independently review the exact
final head and preserve all source/expected-red/green and ownership observations.

Verify all354 preexisting shared ignored entries around execution; owned
regression fixtures may create only their own expected-red cache artifacts.
Preserve any unexpected output before repair and never remove a shared cache as
a shortcut. Require a verified private bundle and clean borrowed restoration.
Active #22301/#22308 failures/conflicts/actual merges retain priority; max two
main PRs. This repair may be prepared locally while CI queues, with fresh-main
integration/checks/review before delivery. No registry publication, device/key,
signing, native SDK/candidate, Q factory/capture or package qualification action.

## Fresh main delivery context

This delivery normally integrates reviewed repair
0dac65237044e4b11277031e306d581173dce214 with actual main
431480563f154f0488e8ea9a707e2dd13132a57d at
1921238b37490dc9bc31a88c12c4587c819fe304. Archive-budget PR #22301 actually
merged as 9d951f65437b545dacb890acb03e4cd35016414a and guard-format PR #22308
actually merged as 431480563f154f0488e8ea9a707e2dd13132a57d, with both required
native exact-head gates independently verified twice. Their old priority clauses
above describe the earlier preparation; the complete original77-line contract
remains this document's exact prefix. No API or direct-child guarantee changed.

All five original non-spec own identities remain exact. Preserve every other
newer-main mode/blob, including both actual merges, all registry JSON commands
and the entire shrink-only policy ledger with its archive-seven to archive-three
update. The preexisting three findings in the portfolio test source remain
separate retained legacy debt and are not exercised by the focused local lane.

Before push, rerun the ten safe controls, measure actual run-function statement/
branch coverage, validate scoped policy without allowance changes, Ruff and full
docs/lessons/quirks/shards/whitespace, then independent exact-head security review.
The production delta remains only explicit -B plus its explanatory comments.
No existing pyc-read, explicit-write, descendant, sandbox, capability, source/
origin/effect/consumer/native/F8/F13 or release qualification follows.
