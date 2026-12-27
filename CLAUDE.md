# Claude Instructions for coding-adventures

## Working Principles

1. **Pull from origin/main first** — Before starting any work, run `git fetch origin && git merge origin/main` to ensure the worktree is up to date. The repo moves fast; reasoning about stale state causes CI failures and merge conflicts.
2. **Always plan first** — Enter plan mode for any non-trivial task. Spec it out in detail.
3. **Ask questions** — Clarify requirements before implementing. Don't assume.
4. **Feature branches for everything** — Never commit directly to main.
5. **Commit frequently** — Small, focused commits with detailed log messages explaining what and why.
6. **Protect files** — Never force-delete. Always ensure files can be retrieved via git.
7. **Check lessons.d/ first** — Before starting ANY implementation work, read
   `lessons.d/_meta.md` and then the categories your work touches. (`lessons.py
   index` lists every lesson; `lessons.py render` rebuilds the old single-file
   view if you want to read in bulk.) Key lessons that recur:
   - BUILD files must install ALL transitive dependencies in leaf-to-root order
   - Elixir reserved words (`after`, `rescue`, etc.) cannot be variables
   - Rust workspace: run `cargo build --workspace` to catch missing exports
   - Ruby require ordering: dependencies must be required before own modules
   - TypeScript: chain-install transitive `file:` deps in BUILD files
   - Go: run `go mod tidy` in ALL transitively dependent packages after adding a new module
   - Every package needs BUILD and README.md in every language, plus a
     sharded CHANGELOG.d/ with a _meta.md entry point (see rule 12)
8. **Document mistakes** — If a mistake is made or a CI failure occurs, record
   it immediately with
   `python3 code/scripts/lessons.py new "<the claim>" --category <category>`,
   then fill in the file it prints. Don't wait until later. One lesson per
   file: that is what keeps concurrent PRs from conflicting, so never
   reintroduce a shared aggregate.
9. **Track backlogs in GitHub Issues** — Do not create new `*-BACKLOG.md` files
   or track mutable task status in shared markdown tables (concurrent PRs
   collide on them just like old `lessons.md`). Look at and update **GitHub
   Issues** (`gh issue list` / `gh issue create` / `Closes #<n>`) for backlog
   items and task tracking. When migrating an existing `*-BACKLOG.md` file to
   GitHub Issues (after in-flight PRs touching it merge), replace the file with
   a short pointer stub linking to its GitHub Issue or label.

## Repo Standards

8. **Specs first** — Specification documents are always committed before any implementation code.
9. **Specs must stay in sync** — After implementing a package, review the spec. If implementation diverged from the spec, update the spec and explicitly call out what changed and why in the commit message.
10. **Publishable packages** — Every package must have a proper pyproject.toml with src layout, ready for PyPI/RubyGems/npm.
11. **>80% test coverage** — Every package must have extensive unit tests. Coverage must WELL exceed 80%. Target 95%+ for libraries, 80%+ for programs.
12. **Changelogs required, and sharded** — Every package must have a sharded
    CHANGELOG.d/ with a _meta.md entry point, updated before pushing with
    detailed accounting of changes. Each change adds its own shard file; never
    append to a shared CHANGELOG.md, because a single append point makes every
    concurrent PR conflict. New packages start sharded. Before adding an entry
    to a package that still has a monolithic CHANGELOG.md, shard it first with
    the repository's `doc-shard-cli` (byte-exact, its own commit), and do not
    commit the rendered CHANGELOG.md view. Pick a shard's rank at push time
    and check for repeated ranks after a rebase. See the
    [changelog sharding lesson](lessons.d/a-package-changelog-must-be-sharded-into-changelog-d-before-you-add.md).
13. **Package READMEs** — Every package must have its own README.md describing what it does, how it fits in the stack, and usage examples.
14. **Literate programming** — All code must use Knuth-style literate programming. Explanations, truth tables, diagrams, analogies, and examples belong inline with the code. Someone new to programming should be able to learn from reading the source.
15. **Linting required** — All Python code must pass ruff. All Ruby code must pass standardrb. All Go code must pass go vet.
16. **Dependency injection and narrow interfaces are the default** — Inject
    services and replaceable collaborators through explicit constructor or
    function parameters. Define small contracts around the consumer's actual
    needs; do not pass a whole service container or create concrete backends
    inside reusable code. Assemble concrete implementations at the application
    boundary, without global service locators or implicit singleton backends.
17. **Host services behind interfaces** — Reusable core code must never depend
    directly on host filesystem/File APIs or other ambient services (network,
    clocks, randomness, environment, standard streams, processes, or platform
    FFI). Declare requirements in `required_capabilities.json` and generate the
    narrow, language-appropriate interfaces from those declarations. Libraries
    accept capabilities; the consumer explicitly links or injects scoped
    implementations at the application boundary. Generated library interfaces
    must not acquire host authority or default to a native backend. Contracts
    must support alternate OSes and file-like backends without requiring native
    paths or descriptors. Follow [VER00 §8.6.4](code/specs/VER00-verified-shipping-program.md#864-libraries-take-capabilities-as-arguments),
    including handle attenuation and sealing; interfaces alone are not a
    sandbox. Record generation gaps explicitly and use narrow injected bridges
    while migrating incrementally. See the [host-service interface lesson](lessons.d/reusable-code-must-receive-host-services-through-narrow-interfaces.md).
18. **Grant the smallest authority** — Capability grants belong to explicit
    bindings, not a process-global permission switch. Scope each grant to the
    needed operations and resources: reading one file grants read access to
    that exact file, not its directory, siblings, or write access. Broader
    targets or wildcards for scopeable resources require a demonstrated need
    and explicit review. A consumer's wider authority must be attenuated before
    delegation; neither an injected provider nor a dependency may widen it.
19. **Capability checks are defense in depth** — `required_capabilities.json`
    drives generated interfaces, independent static analysis and scoped runtime
    validation. Analyze code and adapter/dependency boundaries for undeclared
    operations, out-of-scope targets and direct host-API escapes; an unresolved
    analysis is not a clean pass. Add increasingly stringent tests, observed
    sandbox checks and artifact/release verification. Assume each layer can be
    defeated individually: combine independent checks, test the checks with
    negative controls, and document assumptions, coverage gaps and bypasses.
    The goal is cumulative friction and reviewable evidence, not an absolute
    safety claim. Roll out gates incrementally without calling missing checks
    passed. See [Spec 13](code/specs/13-capability-security.md) and
    [VER00 §8](code/specs/VER00-verified-shipping-program.md).
20. **No monkey patching, in any language** — Code never changes, at
    runtime, a module, class, prototype, global, built-in or another
    package's state that it did not define: no `X.prototype.y =` on an
    imported class, no `vi.mock`/`mock.patch`/`monkeypatch`/`:meck`/
    `mockStatic`, no glob or `CORE::GLOBAL::` overrides, no reopening core
    classes, no `string.x =` in Lua, no tests flipping another module's
    variables or the process environment, no preload injection. Inject the
    collaborator through a parameter and pass a fake or an `fn()` spy;
    make test-only choices options with production defaults; add a missing
    matcher to the framework that owns it or write a standalone helper.
    Owners freeze or seal what they export. `monkey_patch_policy.py`
    enforces this with a shrink-only count ratchet: a fix lowers its entry
    in the same change. See
    [CI-S16](code/specs/CI-S16-no-monkey-patching.md).

## Workflow

- Specs → Tests → Implementation → Changelog → README → Commit
- Each new package or feature gets its own feature branch
- Commits follow the pattern: `type(scope): description` (e.g., `feat(logic-gates): add AND gate implementation`)
- After implementation, verify: tests pass, coverage high, README exists, CHANGELOG updated, spec still accurate
- If implementation diverged from spec, update spec and note divergence in commit message
- Push early and often — create PRs as soon as a branch has meaningful work, keep pushing commits into the same PR as work progresses
- **CI is scarce, so never wait on it: use the warehouse pattern.** Commit everything a PR needs, push early to branches with no PR (which runs no CI), stack on top, and open PRs oldest-base-first only when the queue gate allows. This governs when "create PRs as soon as" above applies. See [CI-S19](code/specs/CI-S19-warehouse-pattern.md).
- Keep the todo list updated — check off items as they're completed, add new items as they're discovered
- **Before opening a PR or pushing to a PR branch, always run `/security-review` to have a sub-agent perform a security code review. Do not push until the review passes.** A warehouse branch (no open PR) needs only the secret scan in [CI-S19](code/specs/CI-S19-warehouse-pattern.md): the owner, 2026-12-26, "You can always push branches up to Github. You just don't have to open PRs." Once a branch has an open PR it takes only reviewed pushes, and reopening a PR is a release.
- **For changes that touch `twig-vm` or its deps**, also run `code/scripts/miri-twig-vm.sh` locally before releasing (opening or pushing to a PR).  Per-PR CI runs Miri on `lang-runtime-core` + `dynval-runtime` (where the unsafe lives) as a blocking check; twig-vm Miri is informational on PRs and runs nightly, so the local script is the canonical verification.  Wallclock ~30-90 min; run in a separate terminal during code review.
- **After creating or pushing to a PR, always run `/babysit-pr` to monitor CI status and merge conflicts until the PR is green**
- **Clean up your worktree once its PR merges (or is closed).** A worktree plus its build output is 1-20 GB, and unreaped worktrees have repeatedly filled the disk. Removing the worktree is the last step of finishing a PR, not an optional extra:
  1. Confirm nothing is lost: `git status --porcelain` is empty and every commit is on a remote branch. Commit-and-push or deliberately discard anything left over first.
  2. From the *main checkout* (not from inside the worktree): `git worktree remove <path>`, then `git worktree prune`, then `git branch -d <branch>`.
  3. Do not use `--force` unless the only dirt is untracked build output you have confirmed is regenerable.
  4. Never remove a worktree whose PR is still open, that is `locked`, or that another session is using.
  5. Keep worktrees under `.claude/worktrees/` or `.codex/worktrees/`; do not scatter them elsewhere on disk.
  6. If you must leave a worktree behind with unmerged work, say why in the PR or hand-off.

## Package release verification

- For a package release, start with [VER31 §5](code/specs/VER31-tiered-release-standard.md#5-minimum-publishable-tier-tested) for the release floor,
  [§7](code/specs/VER31-tiered-release-standard.md#7-the-gate) for the gate and its dry run, and
  [§9](code/specs/VER31-tiered-release-standard.md#9-authorization-and-supply-chain) for owner authorization.
  Check the workflow and gate on `origin/main` for the implemented lane.
  Record the package, candidate commit, dependency closure, evidence generated by
  the package BUILD, and any unresolved gate checks in the release handoff.
  The publish decision comes from the trusted gate for the tagged artifact.
- For a TypeScript package entering the contract-based release work, apply the
  [VER37 package roles and dependency rules](code/specs/VER37-contract-packages-shattering-test-kits-and-action-rebuilds.md#22-the-rules).
  Define interfaces, factories and behavior in Warrant and process them with
  the grammar-generated TypeScript lexer and parser. Generate and drift-check
  the contracts package and test kit. Use Warrant's explicit scaffold command
  for a new implementation package, then supply its implementation logic.
  Collect unit, property, fuzz, injected-fault and applicable SAT-backed
  evidence, with conformance results bound to the candidate revision.
  Consumers and implementations use contracts and receive collaborators through
  factory parameters. Only a `*-composition` package selects and wires concrete
  implementations. Verify composer integration and the affected packages for
  both an interface change and an implementation-only change.
- For `doc-shard` and the other human-languages dependencies, also follow the
  [REPO01 release checklist](code/specs/REPO01-extract-human-languages.md#release-checklist)
  before preparing an npm release or switching the destination to registry versions.

## Web consumers

- **Mobile is a first-class consumer.** Responsive design is a release acceptance
  requirement for **every page**, including landing/product/package pages,
  documentation, blog pages, demos and generated reports, whether or not they
  contain diagrams. Cover navigation, tables, code blocks, forms and media as
  well as prose. Derive coverage from every built HTML route, not sampled pages;
  follow [PF02](code/specs/PF02-every-page-responsive-acceptance.md). Design for
  320 CSS pixels first, then verify wider viewports, zoom,
  keyboard/touch use and light/dark themes. Require readable content, complete
  geometry and no page-level horizontal overflow. Hiding overflow or shrinking
  text until it fits is not a fix. Dense diagrams may use an explicitly labelled,
  keyboard-focusable local scroll region with visible instructions, a full-size
  link and an accessible relationship summary. Follow
  [MD03](code/specs/MD03-static-responsive-diagrams.md) for static diagram output;
  missing mobile evidence must not be reported as a pass.

## Build System

- The primary build tool is the Go implementation at `code/programs/go/build-tool/`
- Build it with `go build -o build-tool .` then run `./build-tool`
- Default mode: git-diff-based change detection (`--diff-base origin/main`)
  - Computes `git diff --name-only <base>...HEAD` to find changed files
  - Maps changed files to packages via path prefix matching
  - Uses directed graph `affected_nodes()` to find all packages needing rebuild
  - No cache file needed — git is the source of truth
- Fallback: `--force` rebuilds everything
- Independent packages run in parallel via goroutines
- Python and Ruby build tools exist as educational implementations

## Project Structure

- `code/specs/` — Specifications for each package (numbered by layer)
- `code/learning/` — Notes and learning materials organized by language/topic
- `code/packages/` — Publishable libraries organized by language, then package
- `code/programs/` — Standalone programs organized by language
