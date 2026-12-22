# B06c — A Dependency-Free JVM Coverage Agent (B06a Wave (e))

## Overview

B06a removes Maven from the JVM critical path in waves. Test frameworks
(wave (c)) and JSON libraries (wave (b)) are done outside the Android
apps. Two downloads remain for a pure library package: the Kotlin Gradle
plugin and JaCoCo. This spec covers wave (e): replacing JaCoCo with a
coverage agent we own, written in Java against the JDK alone, so that
measuring coverage downloads nothing.

The cost of waiting is concrete. On 2026-12-19 the parity PR #21975 —
which touches no JVM code — failed its `ADJ and build-tool consumers`
job because Maven Central answered HTTP 429 for
`org.jacoco.agent-0.8.12.jar`. Issue #15490 records the same pattern.
The two `programs/{java,kotlin}/build-tool` builds apply JaCoCo and
rebuild whenever the shared build-tool registry changes, so they put a
Maven download in front of many unrelated PRs.

## What JaCoCo does for us today (measured)

Counts are from `build.gradle.kts` files on `origin/main`
(`grep -l jacoco`, `counter =`, `minimum =`):

- 63 builds apply the `jacoco` plugin. The plugin id `plugin:jacoco`
  is one of the 43 names in `maven-allowlist.json`; the agent and
  report jars resolve from Maven Central at build time.
- Verification rules in tree: `LINE` 52, `INSTRUCTION` 6, `BRANCH` 2.
  Minimums in use: 0.80 (18), 0.95 (5), 0.90 (2). CLAUDE.md asks for
  95% coverage; the 0.80 floors are the recorded debt, and this spec
  does not change any package's floor.
- The standard shape (`code/packages/kotlin/affine2d/build.gradle.kts`)
  disables the stock `test` task, attaches the agent to the
  `runTests` `JavaExec` task with `jacoco.applyTo`, and gates on
  `jacocoTestCoverageVerification`. Reports (XML/HTML) are produced
  but nothing in CI consumes them; the verification verdict is the
  product.

So the replacement must reproduce exactly three things: per-line hit
data for the classes a test run loads, an instruction counter derived
from the same data, and a pass/fail verdict against a per-package
floor. HTML reports are not a requirement.

## Constraints

- **JDK 21 is the CI pin** (`actions/setup-java`, Temurin 21). The
  class-file API (`java.lang.classfile`) is a preview in 22 and final
  in 24, so it is not available. The agent must parse and rewrite
  class files itself, with `java.lang.instrument` as the only JDK API
  beyond `java.base` I/O. No ASM, no ByteBuddy, nothing from a
  repository — that is the point of the exercise.
- **It must be our code in the tree**, built like `test-bootstrap`: a
  package under `code/packages/java/`, zero third-party dependencies,
  consumed through `includeBuild`. Its own tests run on
  `test-bootstrap` from the first commit.
- **Kotlin classes are in scope.** Kotlin compiles to ordinary class
  files with `LineNumberTable`s (plus SMAP for inline functions; see
  Non-goals). Lambda and coroutine classes are ordinary classes to a
  transformer.
- **Android and Compose builds are out of scope** (B06a Tier 3). They
  keep Gradle and Maven regardless.

## Design

### The agent

One package, `code/packages/java/coverage-agent`, producing one jar
with `Premain-Class: com.codingadventures.coverage.Agent` and
`Can-Redefine-Classes: false`. A test JVM opts in exactly as it does
today, minus the plugin:

```
-javaagent:<path>/coverage-agent.jar=<options>
```

Options are a small closed set, parsed strictly (unknown option =
startup failure, never a silent ignore): `out=<file>` (required),
`includes=<prefix;prefix;...>` (class-name prefixes to instrument;
default `com.codingadventures.`), `excludes=<prefix;...>`.

At premain the agent appends its own jar to the bootstrap classloader
search (`Instrumentation.appendToBootstrapClassLoaderSearch`), so the
probe runtime class is visible to instrumented code in every loader,
and registers one `ClassFileTransformer`. On JVM exit (shutdown hook)
it writes the execution data file. It opens no sockets, starts no
threads of its own, and writes only the one output file.

### Probes: stack-neutral insertion, frames preserved by construction

The transformer parses each class file (constant pool, fields,
methods, `Code`, `LineNumberTable`, `StackMapTable`, exception table)
and inserts one probe per **basic block**: a maximal run of
instructions with one entry. A probe is a fixed, stack-neutral byte
sequence that sets one slot in the class's probe array:

```
GETSTATIC  <runtime probes field for this class>   // boolean[]
SIPUSH     <block index>                          // (BIPUSH when it fits)
ICONST_1
BASTORE
```

Four instructions, net stack effect zero, no local-variable traffic,
no allocation after class init. Because the inserted bytes never
change the operand stack shape or locals at any existing program
point, the existing `StackMapTable` stays *type-correct*; only its
recorded offsets move. Rewriting is therefore an offset problem, not
a dataflow problem:

- every branch offset, exception-range bound, `LineNumberTable`
  `start_pc`, and `StackMapTable` offset delta is recomputed from the
  old→new offset map;
- `tableswitch`/`lookupswitch` padding is recomputed (it depends on
  the instruction's absolute offset);
- `max_stack` grows by at most 3 (array, index, value) and is raised
  unconditionally by 3 — always safe, sometimes wasteful;
- branch instructions whose 16-bit offset no longer reaches after
  insertion are widened (`goto`→`goto_w`, conditional branches via
  the standard invert-and-`goto_w` pattern). Widening changes sizes,
  so layout iterates to a fixed point, bounded and failing closed
  (class left uninstrumented and recorded, never emitted corrupt).

Anything the parser does not understand — unknown attribute that
carries code offsets, a future class-file version, a malformed pool —
fails closed the same way: the class loads uninstrumented and the
skip is recorded in the exec file. A coverage run that silently
misses classes is worse than one that says so; the report step (below)
treats a skipped in-scope class as a verification failure unless the
package's configuration names it as expected. -Xverify:all stays
clean because frames are preserved, and the test plan runs the whole
suite that way.

`LocalVariableTable` and other offset-carrying debug attributes are
rewritten with the same offset map or dropped; dropping is acceptable
for coverage runs and is the simpler rule. The spec choice: rewrite
`LineNumberTable` (the report needs it), drop the rest.

### What is recorded

Per instrumented class: its internal name, a CRC-64 (or SHA-256
prefix) of the original class bytes, the block table (per block: first
line number from the `LineNumberTable`, instruction count, and the
list of covered source lines the block spans), and the final
`boolean[]` of block hits. From block hits both required counters
derive exactly:

- **LINE**: a line is covered iff any block whose line range contains
  it was hit. (JaCoCo derives lines from instructions the same way.)
- **INSTRUCTION**: sum of instruction counts of hit blocks over the
  total. A block executes wholly or not at all, barring an exception
  mid-block — the same approximation JaCoCo makes with its own probes.

**BRANCH** is not derivable from block hits alone (it needs per-edge
outcomes). Two builds use it. Phase 1 leaves those two on JaCoCo;
phase 2 either adds edge probes at branch targets or converts those
two rules to LINE with the package owner's changelog entry. This spec
does not decide that here.

The exec format is ours, versioned (`CACOV001` magic), and written
with `DataOutputStream` only. It is a build artifact, never committed.

### The report and verification step

The same package ships `com.codingadventures.coverage.ReportMain`:

```
java -cp coverage-agent.jar com.codingadventures.coverage.ReportMain \
  --exec build/coverage/runTests.exec --classes <classes dir> \
  --counter LINE --minimum 0.95 [--xml build/coverage/report.xml]
```

It re-reads the class files (refusing any whose digest differs from
the exec record — a stale exec file must not verify against rebuilt
classes), prints per-class and total ratios in the terse house style,
optionally writes a small XML summary for tooling, and exits 1 below
the floor. This replaces `jacocoTestCoverageVerification` one-for-one
at the same point in each BUILD.

### Gradle integration during the transition

Gradle stays (wave (d) is a separate pilot); only the plugin goes.
Per migrated `build.gradle.kts`:

- remove `jacoco` from `plugins`, the `jacoco { toolVersion }` block,
  `jacoco.applyTo`, and the two `tasks.jacoco*` blocks;
- add `includeBuild("../coverage-agent")` in settings (the
  `test-bootstrap` pattern) and
  `runTests { jvmArgs("-javaagent:...") }` pointing at the built jar;
- add a `coverageVerification` `JavaExec` task running `ReportMain`
  with the package's existing counter and minimum, wired into `check`
  exactly where verification hung before.

Nothing in this list resolves a remote artifact. The
`maven-allowlist.json` name `plugin:jacoco` is deleted in the PR that
removes its last use, per the shrink-only rule.

## Tests

- **Transformer fixtures.** The package's tests compile small Java
  sources in-process (`javax.tools.JavaCompiler`, no network), run
  the transformer, load the result with `-Xverify:all` semantics
  (`defineClass` verifies), execute known paths, and assert the exact
  set of hit lines. Fixtures must include the offset-hostile shapes:
  `tableswitch` and `lookupswitch` with padding at each alignment,
  try/catch/finally, synchronized blocks, loops with backward
  branches near the 16-bit limit (generated padding methods force
  widening), constructors with `this()` chains, static initializers,
  and lambdas (`invokedynamic`).
- **Sabotage controls** (repo principle 20): a flipped probe byte in
  the exec file is detected (digest/count mismatch); an exec file
  from a different build is refused; deleting a line from a fixture
  class drops reported coverage (the gate can go red).
- **Parity run before any migration.** For the two pilot packages,
  run the same test suite under JaCoCo and under this agent and diff
  the covered-line sets. They are expected to be identical; every
  difference is investigated and recorded in the pilot PR, not
  waved through.
- **Hostile input.** The class-file parser is an untrusted-input
  surface (it reads whatever the test classpath contains): truncated
  pools, cyclic references, oversized attributes, and offset tables
  that point outside the code array must all fail closed (skip +
  record), never throw into class loading. Corpus: the repo's own
  Go/Rust `jvm-class-file` fuzz seeds can be reused as parser inputs.

## Sequencing

1. **Slice 1 — the package.** `coverage-agent` with parser,
   transformer, probe runtime, exec writer, `ReportMain`, and the
   fixture/sabotage/hostile tests. No consumer yet. Its own BUILD
   runs its tests with the agent attached to itself (dogfood) but no
   floor until slice 2 proves parity.
2. **Slice 2 — pilots.** One Java package and one Kotlin package
   migrate; the parity diff against JaCoCo is recorded in each PR.
   `programs/java/build-tool` and `programs/kotlin/build-tool` go in
   this slice or immediately after: B06a already flags them as
   disproportionately valuable because registry changes rebuild them
   on unrelated PRs.
3. **Slice 3+ — waves.** Remaining LINE/INSTRUCTION builds in batches
   of about ten, leaf-first, each deleting its JaCoCo blocks. The two
   BRANCH builds wait for the phase-2 decision above.
4. **Last PR** removes `plugin:jacoco` from `maven-allowlist.json`
   (or records why the BRANCH residue keeps it).

Each slice is independently mergeable and leaves CI green: a package
is always covered by exactly one of JaCoCo or this agent, never
neither, never both.

## Non-goals

- HTML reports, branch coverage in phase 1, and method/complexity
  counters JaCoCo offers but no build here uses.
- SMAP-aware line mapping for Kotlin inline functions. Lines are
  attributed by `LineNumberTable` to the file that declares the
  class; an inlined function's lines count toward the caller's file.
  JaCoCo has the same behaviour without its Kotlin filter, and no
  rule in tree depends on the distinction. Recorded so the parity
  diff is not a surprise.
- Replacing Gradle (wave (d)), the offline seed (B06a slice 2), or
  anything in the Android/Compose builds.
- Retransformation of already-loaded classes, and coverage of the
  agent's own runtime class (excluded by prefix; its lines are
  exercised by every probe call and asserted by the fixture tests).

## Risks, stated plainly

- **Frame preservation is the load-bearing claim.** If some compiler
  emits a shape where stack-neutral insertion plus offset rewriting
  is not sufficient (a frame whose verification type depends on an
  instruction we must not move), verification fails loudly at class
  load in the pilot, and the class must be skipped or the approach
  revisited. The pilot exists to find this before any wave depends
  on it. Worst case, the fallback is B06a slice 2's seed (vendoring
  the JaCoCo jar, hash-pinned) — downloads gone, tool not ours.
- **Two counters are approximations of JaCoCo's, by the same
  construction JaCoCo itself uses.** The parity diff in slice 2 is
  the evidence; until it exists, parity is a claim, not a fact.
- **Performance.** A probe is ~10 bytes and one array store per basic
  block; JaCoCo's overhead profile is comparable. The pilot records
  wall time against the JaCoCo run so a regression is visible.
