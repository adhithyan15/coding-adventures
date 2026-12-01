# Agent engineering in Coding Adventures

Coding Adventures is a public engineering lab for turning many independent
experiments into systems that can be assembled, tested, and shipped. Agents
work from specifications and scoped tasks. Shared fixtures, required checks,
and a repository of lessons carry decisions from one change to the next.

## Start with two reusable pieces

| Component | Declared input | What reuses it |
|---|---|---|
| CLI Builder | A [JSON CLI contract](../programs/go/benchmark-tool/benchmark-tool.json) defines commands, flags, positional arguments, and help. | The [benchmark runner](../programs/go/benchmark-tool/main.go) embeds that contract and uses the [Go CLI Builder](../packages/go/cli-builder/) to parse it. The library also has a [TypeScript implementation](../packages/typescript/cli-builder/). |
| Grammar tools | Separate [Warrant tokens](../grammars/warrant/warrant.tokens) and [grammar](../grammars/warrant/warrant.grammar) describe lexical and syntactic structure. | The [grammar generator](../packages/rust/warrant-grammar/examples/regenerate.rs) turns those files into Rust grammar data. Shared lexing and parsing feed the Warrant checker, and the [runnable showcase](../packages/rust/warrant-grammar/examples/source-showcase/) emits and checks one definition in six languages. |

The distinction matters. A language can reuse a grammar contract without
sharing a binary. For example, [JSON’s token and grammar definitions](../grammars/json/)
are used by the [Go parser](../packages/go/json-parser/),
[Python lexer](../packages/python/json-lexer/), and
[Rust parser](../packages/rust/json-parser/). Each implementation has its own
tests. A practical example of product
composition is [Trestle](../programs/mosaic/task-app/), which ships with a
[manifest and checksums](https://github.com/adhithyan15/coding-adventures/releases/tag/task-app-v0.5.12).

## What can I run or download?

| Showcase | What to try | Evidence boundary |
|---|---|---|
| Warrant | [Generate and run six native functions](../packages/rust/warrant-grammar/examples/source-showcase/). | All eight Boolean inputs ran in each language for one fixture. |
| Adj-Lang | [Run a rulebook and replay its evidence](../packages/rust/adj-lang-cli/). | Re-execution and source quotation verification have separate verdicts. The fixture below replays two steps and has no pinned quote snapshots. |
| Venture | [Download the v0.9.1 prerelease](https://github.com/adhithyan15/coding-adventures/releases/tag/venture-v0.9.1) or follow the [generated-shell acceptance path](../programs/mosaic/venture-browser/#build-every-backend). | The prerelease supplies checksums, generated projects, and Linux, macOS, and Windows native libraries. Build a generated host project for a desktop app. |
| Trestle | [Download a released artifact](https://github.com/adhithyan15/coding-adventures/releases/tag/task-app-v0.5.12). | The release manifest distinguishes downloadable and CI-only targets. |
| Kiln | [Inspect the sandbox and trace contracts](../programs/go/kiln/). | Linux execution evidence and an active migration backlog. |

Adj-Lang ships a synthetic [eligibility fixture](data/adj-language-expansion/examples/eligibility.adj)
with a ruleset, an observation, and a query. It demonstrates the reasoner and
verifier on versioned input. It is an engineering fixture.

```sh
cargo run --quiet --locked --manifest-path code/packages/rust/Cargo.toml \
  -p adj-lang-cli --bin adj-lang-cli -- code/specs/data/adj-language-expansion/examples/eligibility.adj
cargo run --quiet --locked --manifest-path code/packages/rust/Cargo.toml \
  -p adj-lang-cli --bin adj-verify -- code/specs/data/adj-language-expansion/examples/eligibility.adj
```

## How the workflow evolved

| When | Change and public evidence |
|---|---|
| March 2026 | The [initial repository](https://github.com/adhithyan15/coding-adventures/commit/f5bc074e31) recorded working instructions. A [dependency-aware build and CI](https://github.com/adhithyan15/coding-adventures/pull/9) and the [first saved lesson](https://github.com/adhithyan15/coding-adventures/commit/42e40fb358) followed on March 18. By March 23, the repository had explicit [PR monitoring](https://github.com/adhithyan15/coding-adventures/pull/202) and [separate pre-push review](https://github.com/adhithyan15/coding-adventures/pull/205) instructions. |
| April 2026 | The [IRC design](irc-architecture.md) made the “Russian Nesting Doll” pattern explicit: stable interfaces let an application retain its protocol logic while swapping deeper transport implementations. The design places transport wiring at the application edge. |
| September 2026 | [The lessons log moved to one file per lesson](https://github.com/adhithyan15/coding-adventures/pull/15145) after a shared file created conflicts between simultaneous branches. The [index and validation commands](../../lessons.d/_meta.md) preserve discoverability. |
| October 2026 | [Forme’s three-host release gate](https://github.com/adhithyan15/coding-adventures/pull/16729) bound evidence to a single revision. [Authoritative PR CI](https://github.com/adhithyan15/coding-adventures/pull/16763) clarified which run governs merge decisions when duplicate builds exist. |
| November 2026 | [Warrant](https://github.com/adhithyan15/coding-adventures/pull/18890) made evidence contracts explicit. [Kiln](https://github.com/adhithyan15/coding-adventures/pull/19218) added a build-migration design around action keys and execution boundaries. A [measured build-planner optimization](https://github.com/adhithyan15/coding-adventures/pull/20466) used byte-identical exports to compare behavior while reducing planner time. |

### How lessons change subsequent work

- [Make a security test drive the consuming path](../../lessons.d/security-boundary-tests-must-drive-fail-closed-branches-through-the-consuming-pa.md).
  The lesson records how constructed errors missed whether the real consumer
  refused an invalid input. The [Kiln sandbox assertions](../programs/go/kiln/ci/assert_sandbox_tests.py)
  apply the same principle to CI evidence: a skipped workload or missing trace
  marker cannot count as a passing run.
- [A tool version probe does not establish a working oracle](../../lessons.d/a-c-compiler-version-probe-does-not-prove-the-round-trip-oracle.md).
  The [Warrant showcase verifier](../packages/rust/warrant-grammar/examples/source-showcase/verify.py)
  follows through by compiling and executing generated code. It reports a failed
  compile or missing tool as a verification failure.
- The [working instructions](../../CLAUDE.md) tell agents to read the relevant
  lesson categories before implementation. The [lesson validator](../scripts/lessons.py)
  checks the corpus, and the [PR monitoring skill](../../.claude/skills/babysit-pr/SKILL.md)
  distinguishes the reviewed revision and required checks. These records show
  how the system is designed and provide examples of application.

## Supply-chain boundaries

The IRC architecture uses nested, replaceable layers to make dependency
choices explicit. Build and publication controls put different limits on
authority:

1. The [Go build tool](../programs/go/build-tool/) identifies affected work.
   [Kiln's Linux sandbox](../programs/go/kiln/README.md#sandbox-kiln-sandbox-exec-internalsandbox-kiln04-stage-3b)
   constrains the host files and network available to one execution step.
   The checkout and configured state may still be visible to that step.
2. Kiln’s [trace classifier](../programs/go/kiln/internal/traced/classify.go)
   records observed inputs and incomplete evidence. Blocking publication for
   every visible but undeclared read remains an exploration. Confidential
   inputs belong outside the visible mounts.
3. [Forme’s deployment workflow](../../.github/workflows/deploy-root.yml)
   transfers a checksummed build artifact to a separate write-capable job and
   scopes deployment ownership on the shared Pages branch.
4. [Warrant assurance](../packages/rust/ct-compare/ASSURANCE.md) records what
   tests and bounded proofs support about a source artifact, including open
   assumptions and a report-only release verdict.

These examples span architecture, execution, evidence, and publication. Each
control has its own implementation scope and accountability.

## History and project categories

A path-based pass over the full public-main history reachable from
[`2a44571f62`](https://github.com/adhithyan15/coding-adventures/commit/2a44571f62)
counted 18,550 commits, including merges, with commits in every month from the
March start through the November snapshot. The same tree contains 2,385
individual lesson files, 6,016 tracked package directories, and 228 tracked
program directories. Directory counts include independent ports and mirrors.

The categories below are overlapping path histories. Counts are non-merge
commits touching the listed paths. They measure activity in the named areas
and serve as a project map.

| Area | Commits | Representative paths |
|---|---:|---|
| Agent workflow and lessons | 1,328 | `AGENTS.md`, `CLAUDE.md`, `.claude/skills`, `lessons.md`, `lessons.d` |
| Build and CI | 982 | `.github/workflows`, `code/programs/go/build-tool`, `code/programs/go/kiln` |
| Grammar and CLI components | 1,031 | `code/grammars`, `:(glob)code/packages/*/grammar-tools*/**`, `:(glob)code/packages/*/cli-builder*/**` |
| Warrant and assurance | 330 | `:(glob)code/specs/VER*.md`, `:(glob)code/packages/*/warrant-*/**`, `:(glob)code/packages/*/ca-assurance-report/**` |
| Compiler execution | 1,089 | `code/packages/rust/lang-aot`, `code/packages/rust/interpreter-ir`, `:(glob)code/packages/rust/iir-to-*/**` |
| Live products and authoring | 344 | `code/sites`, `code/programs/mosaic/task-app`, `:(glob)code/packages/typescript/forme-*/**` |
| Curriculum | 2,161 | `code/learning` |

Reproduce the overall count and one category from a full clone:

```sh
git rev-list --count 2a44571f62
git log --full-history --no-merges --format=%H 2a44571f62 -- \
  AGENTS.md CLAUDE.md .claude/skills lessons.md lessons.d | wc -l
```

Commit history can establish dates, changed paths, and recorded decisions.
It cannot independently establish who performed every step or how much time
an agent spent. Follow the linked implementation and PR evidence for the
claims above.
