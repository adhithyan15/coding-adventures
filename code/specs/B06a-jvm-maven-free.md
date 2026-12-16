# B06a — JVM Lanes Off the Maven Critical Path

## Overview

B06 describes how the monorepo stops depending on third-party package
ecosystems. It covers npm, Python, Ruby, Rust, Go and Elixir. It says nothing
about Java and Kotlin, which is a gap: the JVM lanes are the ones whose CI
fails most visibly on somebody else's infrastructure. Issue #15490 records the
pattern: Gradle resolves jars from Maven Central, Maven Central answers HTTP
429 or 403 to a busy CI fleet, and an unrelated PR goes red.

The repo owner's goal, in their words: "Drop the dependency on Maven slowly.
Start with dropping all the JSON libraries. Also drop the need for external
unit testing libraries and use our own test bootstrap for Java and Kotlin. Why
do we need Gradle?" And the clarification: "We can use things like Maven to
publish our own packages. But we shouldn't rely on them in our critical path."

This spec turns that into a sequence of small, checkable steps. Like B06 it is
organised so the cheap and total parts come first and the expensive and
partial parts come last, and it is explicit about what is not achievable.

## Scope: the critical path, not publishing

"Maven-free" is ambiguous in the same way "zero dependencies" is in B06, so
the definition comes first.

**The critical path** is everything that has to succeed for a developer or CI
to build, test, measure coverage of, or run code in this repo: resolving a
library, downloading a Gradle or Kotlin plugin, fetching a test framework,
fetching a coverage agent. The goal of this spec is that **no download from
Maven Central, the Gradle Plugin Portal, or Google's Maven repository is on
that path** for packages that can reasonably reach it.

### Publishing is not the critical path

Publishing our own packages to Maven Central (or any registry) as a
distribution channel stays allowed and is out of scope for removal. A release
job that signs and uploads `com.codingadventures:*` artifacts is a *consumer
of the registry's write path*, not a build-time dependency on it: nothing
needs to succeed there for a PR to be green. Concretely:

- Build and test steps must not contact a Maven repository except for the
  Tier 3 set below, which is recorded and shrinks.
- Release-time steps (sign, stage, upload, `maven-publish` or equivalent) may
  contact one, run only from release workflows and never from the PR gate, and
  are tracked separately by the enforcement section.
- Third parties installing our published artifacts from Maven Central is a
  feature, not a violation.

## The measured inventory

Measured at `85dd536f7ccf6` (the head of branch `claude/jvm-spec`, based on
`origin/main`). The worktree is sparse, so the commands read tracked blobs with
`git grep --cached`. `G` below stands for the pathspecs
`'code/**/build.gradle' 'code/**/build.gradle.kts'`.
There are 323 tracked `build.gradle*` files (`git ls-files 'code/**/build.gradle*' | wc -l`),
across 152 packages under `code/packages/java` and 150 under `code/packages/kotlin`.

| Artifact | Builds | Scope | Command |
|---|---:|---|---|
| `org.junit.platform:junit-platform-launcher` | 184 | test | `git grep --cached -l 'org.junit.platform:junit-platform-launcher' -- G` |
| `org.junit.jupiter:junit-jupiter` | 183 | test | same, with `org.junit.jupiter:junit-jupiter` |
| `kotlin("test")` | 93 | test | `-E 'kotlin\("test"\)'` |
| `kotlin("jvm")` plugin | 155 | build (plugin; 146 builds pin 2.1.20, 2 pin 2.3.21) | `-E 'kotlin\("jvm"\)'` |
| `com.fasterxml.jackson.core:jackson-databind` | 33 files, 34 occurrences | 30 `testImplementation`, 4 `implementation` | `git grep --cached -n 'jackson-databind' -- G \| grep -v testImplementation` |
| `org.jetbrains.kotlinx:kotlinx-serialization-json` | 2 | `code/packages/rust/{mosaic-app-bindings,task-mosaic-app}/conformance/compose/build.gradle.kts` | `git grep --cached -l kotlinx-serialization-json -- G` |
| `net.java.dev.jna:jna` | 2 | runtime | listing of all `group:name:version` strings, below |
| JaCoCo plugin (`jacoco`) | 65 | coverage | `git grep --cached -l jacoco -- G` |
| `com.android.application` | 3 | Android Gradle Plugin | `-l 'com.android.application'` |

Notes on the table:

- The 34-vs-33 difference is `code/packages/kotlin/microbenchmark/build.gradle.kts`,
  which names jackson twice. Of the 34 occurrences, 30 are `testImplementation`.
  The four `implementation` users are `code/packages/java/cli-builder`,
  `code/packages/java/microbenchmark`, `code/packages/kotlin/cli-builder` and
  `code/packages/kotlin/microbenchmark`. Those four ship jackson to anyone who
  depends on them, which makes them the real "shipped dependency" case in B06's
  terms; the other 30 are development-only.
- The listing of every pinned `group:name:version` that is not our own
  (`git grep --cached -h -o -E '"[a-zA-Z0-9_.-]+:[a-zA-Z0-9_.-]+:[0-9][^"]*"' -- G | grep -v codingadventures | sort | uniq -c | sort -rn`)
  shows, beyond JUnit and jackson: `kotlinx-coroutines-core` and `-test`
  (1 each), `robolectric` 4.13, `androidx.*` (core-ktx, activity-compose,
  compose-bom, wear, wear-compose, test core), `org.mosaic.flux:mosaic-flux-compose`
  (an in-repo artifact published under another group) and one stray
  `junit-jupiter:5.10.0`. These all live in the Android/Compose apps.
- Remaining JUnit builds by area, from
  `git grep --cached -l junit -- G | sed -E 's#(code/[a-z]+/[a-z]+)/.*#\1#' | sort | uniq -c`:
  89 `code/packages/java`, 91 `code/packages/kotlin`, 3 `code/programs/java`,
  5 `code/programs/kotlin`. That is 188 builds; the 184/183 counts above differ
  because some builds name only one of the two artifacts, and the Kotlin ones
  may use `kotlin("test")` instead.
- Repository declarations: `mavenCentral()` appears 224 times in build files
  plus 30 `repositories { mavenCentral() }` one-liners; `gradlePluginPortal()`
  and `google()` appear in the 10 `pluginManagement` blocks and in Android
  settings. Each is a place a download can originate.
- Earlier waves have already moved packages off JUnit: Java waves 1 to 6
  (#20659 to #20667) and Kotlin waves 2 to 6 (#20669 to #20674), found with
  `git log --oneline -i --grep junit | grep -i wave`. The pattern is visible in
  `code/packages/java/avl-tree/build.gradle.kts`: `testImplementation` is
  `com.codingadventures:test-bootstrap`, resolved through an `includeBuild`,
  and a `JavaExec` task `runTests` runs the package's test `main`, with the
  stock `test` task disabled. The specs for the bootstrap are
  `code/specs/TF01f-java-test-bootstrap.md` and
  `code/specs/TF01g-kotlin-test-bootstrap.md`.
- Java and Kotlin have `json-lexer` and `json-parser` (grammar-driven AST) but
  no `json-value` or `json-serializer`. That is why jackson exists: there is no
  in-repo way to turn text into a tree or a tree into text. D20 specifies the
  missing packages language-agnostically.

### What the dependency policy sees

`code/specs/data/third-party-dependencies/` has allowlists for npm, Python,
Ruby, Rust, Go and Elixir (plus `-tool-` variants and a `ruby/` Gemfile
directory), but **nothing for Maven or Gradle**. `grep -n -i 'gradle\|maven\|junit\|jvm' code/scripts/third_party_dependency_policy.py`
returns no matches. So today the JVM set is not frozen: nothing stops a new
package from adding any artifact. B06's Phase 0 ("freeze first") has not been
done for this lane, and doing it is the first step below.

## Why do we need Gradle?

Honestly: for less than it looks like, and for one thing we cannot yet replace.
Here is what Gradle does for us today, what the JDK already does, and what the
repo's own build tool already does.

**What Gradle does today**

1. *Composite builds.* Packages find each other with `includeBuild("../x")`
   (for example `includeBuild("../test-bootstrap")` in avl-tree). This is the
   in-repo dependency mechanism for the JVM lanes.
2. *Compiling Java.* The `java` plugin drives `javac` (with `--release 21`).
3. *Compiling Kotlin.* The `kotlin("jvm")` plugin, pinned at 2.1.20 in 146
   builds, downloads the Kotlin Gradle plugin and then the Kotlin compiler
   embeddable from Maven/the plugin portal. This is the largest single reason
   a Kotlin PR touches Maven.
4. *Running tests.* A `JavaExec` task, or the stock `test` task for builds not
   yet migrated (which downloads JUnit).
5. *Coverage.* The `jacoco` plugin, in 65 builds, downloads the JaCoCo agent
   and report classes.
6. *Packaging* for the Android and Compose desktop apps.

**What the JDK alone provides.** `javac` compiles; `java` runs, including
single-file source launch; `jar` packages; `jlink` and `jpackage` build runtime
images and installers. `javax.tools.JavaCompiler` lets a program drive `javac`
in-process. None of these needs a network once the JDK is installed, and CI
already installs a pinned Temurin 21 (`actions/setup-java` in
`.github/workflows/ci.yml`).

**What the repo's own build tool already provides.** The build tool
(`code/programs/go/build-tool/`) derives the package dependency graph from
`BUILD` files, runs independent packages in parallel and computes the affected
set from `git diff`. Look at `code/packages/java/avl-tree/BUILD`: its first
line is `# build-tool: deps=java/test-bootstrap`, and its command is a
`gradle ... test check` invocation wrapped in a `mkdir`-based lock. So the
dependency graph and parallelism that Gradle composite builds provide are
already known to the build tool; Gradle is being run underneath as a per-
package compiler driver, and the lock exists because concurrent Gradle runs
collide.

**Where the Kotlin compiler can come from without Maven.** JetBrains publishes
a standalone `kotlinc` release zip on GitHub (the `kotlin-compiler-<version>.zip`
asset on the `JetBrains/kotlin` releases). It can be pinned by version and
SHA-256 checksum, fetched once per CI image or cache key, and invoked as
`kotlinc -jvm-target 21 ...`. That moves the Kotlin toolchain from "N Maven
downloads per build" to "one verified archive per toolchain version", the same
trade B06 makes when it pins `node` or `rustc`. The asset name, archive
layout and checksum source are not yet verified; the pilot below must
establish them.

Whatever the source, a fetched toolchain archive follows one rule: its
SHA-256 is committed in the repository, the archive is checked against it
before extraction or use, and a mismatch fails the build. Any cache of the
archive is keyed on that committed checksum, not on the version alone, so a
restored cache is never trusted on a version string. The same rule covers any
vendored jar (decision 5 below).

**What has no replacement yet**

- *Coverage.* JaCoCo instruments bytecode at class-load time through a
  `-javaagent`. The JDK has no equivalent. We would have to write one (a
  `java.lang.instrument` agent using the class-file API, standard in recent
  JDKs, or a bytecode rewriter). It is feasible and on-theme for the repo, but
  it is real work.
- *Android Gradle Plugin and the Compose compiler.* Building an APK needs AGP,
  the Android SDK, R8, AAPT2, Room/KSP and the Compose compiler plugin. None
  of that has an in-repo or JDK substitute and writing one is out of
  proportion to the benefit. These apps keep Gradle and Maven/Google
  repositories.

So the answer to "why do we need Gradle?" is: for pure library packages, we
mostly do not. It is a compiler driver plus a download client. For Android and
Compose apps we do, until someone accepts the cost of replacing AGP.

## The three tiers

**Tier 1 — Cheap and total.** Everything that is a library we can write and a
test framework we have already written. JSON libraries (jackson,
kotlinx-serialization-json) and JUnit / `kotlin("test")` / the junit-platform
launcher. After this tier, the only jars Gradle fetches for a pure library are
the Kotlin plugin and JaCoCo.

**Tier 2 — Write our own.** A coverage agent replacing JaCoCo, and a
`javac`/`kotlinc` driver in the build tool replacing Gradle for pure library
packages. This tier removes the remaining critical-path downloads for
packages that do not build Android or Compose code.

**Tier 3 — Irreducible for now.** Android and Compose apps
(`com.android.application`, Compose, KSP/Room, Robolectric, androidx). These
keep Gradle, and keep Maven Central, Google Maven and the Gradle Plugin
Portal. The goal for them is only to keep the set recorded and not growing.

## Sequencing

Small waves, each independently mergeable.

**Phase 0 — Freeze.** Add a Maven allowlist to the third-party dependency
policy (see Enforcement) seeded with exactly today's set, so every later
phase is monotone.

**Wave (a) — Java `json-value` and `json-serializer`**, per D20, with tests on
`java/test-bootstrap` from their first commit. Kotlin consumes the Java
packages, as `test-bootstrap-kt` does for the Java bootstrap. These two
packages must themselves have no third-party dependency, which is the point.

**Wave (b) — Replace jackson.** First the 30 test-only users, since a
mistake there cannot reach a consumer; then the four runtime users
(`java/cli-builder`, `java/microbenchmark`, `kotlin/cli-builder`,
`kotlin/microbenchmark`), which are published dependencies and so need a
changelog entry each. The kotlinx-serialization users are Compose conformance
builds under Rust packages and fall under Tier 3 unless the Compose host is
reworked; they are recorded, not scheduled.

**Wave (c) — Finish JUnit.** About ten packages per PR, leaf-first, following
the existing wave pattern (`git log --grep "off JUnit"`). Include
`code/programs/java/build-tool` and `code/programs/kotlin/build-tool`. These two
are rebuilt whenever the shared build-tool registry changes, which means they
hit Maven on many PRs that have nothing to do with the JVM, so they are
disproportionately valuable even though they are only two of the 188
remaining builds. Do them early, not last.

**Wave (d) — Evaluate and pilot a Gradle-free build.** Pick one pure Java
package and one Kotlin package. Teach the Go build tool to run `javac` (or
`kotlinc` from the pinned zip) over `src/main` and `src/test`, build the
classpath from the same `deps=` lines it already reads, and run the test
bootstrap's main class. Compare wall time, determinism and failure modes
against the Gradle build. The pilot decides whether the driver becomes the
default; it is an evaluation, not a commitment.

**Wave (e) — Coverage replacement.** Specify and build the coverage agent,
then remove `jacoco` from the 65 builds that use it. This can start any time
after wave (d)'s classpath handling exists, because a coverage agent only
needs a `-javaagent` flag on the test JVM.

Waves (a) to (c) are independent of (d) and (e), and can run concurrently across
PRs. Wave (b) depends on (a).

## Enforcement

B06's rule applies unchanged: a per-name allowlist that may only shrink, with
stale entries rejected so the final use of a name must remove it from the list
in the same change. The mechanism is the one the npm tool allowlist uses
(`code/specs/data/third-party-dependencies/npm-tool-allowlist.json` has
`schema_version`, `ecosystem` and `allowed_dependency_names`).

JVM needs two lists, because the owner's clarification creates two classes of
use:

1. **`maven-allowlist.json`** — build, test and runtime dependencies resolved
   from a Maven-style repository: every `group:name` named in a `build.gradle*`
   `dependencies` block, in a `plugins` block (plugin ids and
   `kotlin("jvm")`-style shorthands), and in version catalogs. In-repo
   `com.codingadventures:*` and `includeBuild` edges are local and are not
   listed. Seeded with today's set; the target for the Tier 1 and 2 names is
   zero. Names leave the list in the PR that removes their last use, and the
   policy test fails otherwise.
2. **`maven-release-allowlist.json`** — publishing steps only: `maven-publish`,
   signing plugins and upload tasks, and the repository URLs they write to.
   These are allowed, are not required to shrink, and are checked only to be
   confined to release workflows, so a publishing plugin cannot be applied in
   a build that the PR gate runs.

Additionally, the policy should record `repositories` and `pluginManagement`
declarations: a build with no allowlisted external dependencies should not
declare `mavenCentral()` at all. Removing the declaration is what makes a
future accidental dependency fail loudly offline, instead of quietly
downloading.

The policy script (`code/scripts/third_party_dependency_policy.py`) parses
Gradle Kotlin DSL (Groovy `*.gradle` is refused) without executing it,
accepting only literal coordinate strings and rejecting dynamic ones, in the
same spirit as the Ruby Gemfile rule in B06. Once the JVM set reaches the Tier 3
residue, Dependabot's Gradle entry should be narrowed to those apps rather than
left configured against nothing.

**Status and threat model.** Slice 1 has landed: `check --ecosystem maven`
enforces `maven-allowlist.json` (43 names today: 32 `group:name` coordinates,
9 `plugin:<id>` entries and 2 `gradle-dist:<version>` entries, 8.11.1 and
9.1.0) and is wired into the same CI step as the other
ecosystems.

Waves (b) and (c) are complete outside the Android apps. When the last Java
package moved its tests to `test-bootstrap` and `json-value`
(`java/microbenchmark`), the gate reported four names as no longer declared
anywhere, and each was deleted from the allowlist:
- `com.fasterxml.jackson.core:jackson-databind`;
- `org.junit.jupiter:junit-jupiter`;
- `org.junit.platform:junit-platform-launcher`;
- `org.jetbrains.kotlin:kotlin-test`.

The JUnit names still listed (`junit:junit`, `androidx.test.ext:junit`,
`androidx.compose.ui:ui-test-junit4`) are JUnit 4 instrumentation dependencies
of the Android programs, which belong to the Tier 3 residue. The inventory
tables above record the starting point and are left as history.

What this gate is: a fail-closed inventory of **declared** dependencies. It
never executes Gradle. Inside `plugins { }`, `dependencies { }` and
`repositories { }` blocks it accepts one small, strict subset of the Kotlin DSL
and turns every other spelling into an error naming file and line. Code
outside those three block kinds is accepted unless it hits the ban list, so
accidental drift is stopped and every addition is reviewable. On top of that
it carries a best-effort ban list of well-known ways to add dependencies or
change resolution from code.

What it is not: a boundary against a deliberately hostile build script. A
`build.gradle.kts` is a Kotlin program and Gradle Kotlin DSL is Turing
complete, so no static reader of the text can promise to see everything it
does (this follows CLAUDE.md principle 19: capability checks are defence in
depth, never an absolute claim). Known residual gaps:

- arbitrary code in task bodies (a task can download or run anything);
- reflection and other spellings the ban list does not name;
- the allowlist is name-only: it does not pin versions (including the JaCoCo
  `toolVersion` literal, which is only checked to be a literal);
- plugins and DSL helpers can add artifacts the inventory cannot see (an
  applied plugin's own dependencies, `kotlin-dsl`, the foojay resolver); only
  the plugin id is recorded;
- `gradlew` and `gradle-wrapper.jar` contents are not inspected; only the
  wrapper properties are (URL, required `distributionSha256Sum`);
- code outside the `plugins`/`dependencies`/`repositories` blocks is checked
  only by the ban list;
- local `com.codingadventures:<name>` names are repo-global: a name made local
  by one settings tree is treated as local everywhere, not scoped to the
  including tree;
- no offline or verification-metadata backstop.

Documented usability limits (spellings the ban list rejects even though they
are usually harmless, so they must be rewritten or a reviewed exception
added): lambdas and `->`, `for` loops, `fun`/`object`/`class`, `uri(`, `exec`,
`the<...>()`, `configurations.*`, `extensions.configure` (except the JaCoCo
forms), `java.net.URI`, `google { content { ... } }` repository forms,
`enableFeaturePreview("TYPESAFE_PROJECT_ACCESSORS")`, `compose.material3`
style accessors, and the `kotlin-dsl` plugin. Plugins such as the foojay
toolchain resolver are not rejected but recorded (as
`plugin:org.gradle.toolchains.foojay-resolver-convention`), so they need an
allowlist entry. `projectDir` assignments are not checked at all (see the
gaps above: code outside the three block kinds is accepted unless banned).
Also banned because they add artifacts implicitly: `useJUnitJupiter(`,
`useJUnit(`, `useKotlinTest(`, `useSpock(`, `useTestNG(`,
`kotlinCompilerExtensionVersion`, `ktlint(`, and any `toolVersion` except the
reviewed `jacoco { toolVersion = "<literal>" }` form. `useJUnitPlatform()` stays
allowed.

What the parser does. It reads every tracked `*.gradle.kts`,
`libs.versions.toml`, `gradle-wrapper.properties` and `gradle.properties`
from the Git index (never the working tree). It refuses Groovy `*.gradle`,
`buildSrc/`, `build-logic/`, precompiled script plugins, symlinks, non-UTF-8
text, files over 1 MiB, nesting deeper than 48, control and format characters
(lone CR, U+0085, U+2028/9, ...), raw strings, `#`, and backtick identifiers
with exotic content. It never resolves identifiers: inside `dependencies { }`
only literals, `libs.*` aliases, `platform(...)`, `enforcedPlatform(...)`,
`testFixtures(...)`, `kotlin("x")`, `project(...)` and `files/fileTree` are
accepted, versions must be literals (no `$ident`, `+`, `latest.*` or ranges),
and every statement is parsed whatever the configuration is called. The ban
list covers resolution and substitution hooks, `apply`, `pluginManager`,
`versionCatalogs`, the Java-bean forms (`getDependencies`, ...),
`sourceControl`, `buildCache`, toolchain repositories, feature previews,
reflection (`javaClass`, `::class`, `Class.forName`, `invoke`), network and
process APIs (`URL`, `URI`, `ProcessBuilder`, `Runtime`, `exec`), lambdas
(`->`), `for` loops, and `object`/`class`/`fun`. `plugins`, `dependencies` and
`repositories` blocks must sit at file top level or directly inside
`buildscript`, `pluginManagement`, `dependencyResolutionManagement`,
`allprojects` or `subprojects`. `repositories` may hold only `mavenCentral()`,
`google()` and `gradlePluginPortal()`. `includeBuild` must be a literal
relative path that stays inside the repository and names a tracked Gradle
build. A `com.codingadventures:<name>` coordinate is local only when a tracked
settings script `includeBuild`s a directory whose `build.gradle.kts` declares
a top-level `group = "com.codingadventures"` and is named `<name>` (by
directory or its own `rootProject.name`); `org.mosaic.flux:mosaic-flux-compose`
is a reviewed constant (`visicalc-compose` includes it). The wrapper must
download from `services.gradle.org/distributions/gradle-N-(bin|all).zip`, and
`distributionSha256Sum` is required, and the Gradle version is recorded as
`gradle-dist:<version>`. `gradle-daemon-jvm.properties` may not carry
`toolchainUrl.*`. `gradle.properties` may not contain backslashes, add JVM
agents, boot classpath entries, proxy, TLS or repo/url system properties, java
installation paths, or `org.gradle.dependency.verification`.

Reviewed exceptions, each pinned to an exact file or form in the script: the
JetBrains compose dev `maven(...)` repository in
`code/programs/kotlin/visicalc-compose/build.gradle.kts`; `allprojects` and
`subprojects` in `code/programs/dart/visicalc-flutter/android/build.gradle.kts`;
the Flutter SDK `includeBuild("$flutterSdkPath/...")` in
`code/programs/dart/visicalc-flutter/android/settings.gradle.kts`; the JaCoCo
`extensions.configure<JacocoTaskExtension>` / `getByType` lookups and the
`JavaExec`/`Sync` class literals used across the builds; and
`from(configurations.runtimeClasspath)` in `kotlin/test-bootstrap`. Six
Android build files were edited to match the rule that identifiers are not
resolved: `01-hello-world`, `02-water-counter` and `visicalc-android`
(`val composeBom`) and `04-persistence`, `06-notifications` and `07-wearos`
(`val roomVersion`) now use literals; no behaviour change.

**Next slice (the structural backstop).** CI resolves dependencies with
`--offline` against a pre-seeded, checksum-verified dependency cache (or with
`gradle/verification-metadata.xml` under strict verification), so a download
nobody declared fails structurally instead of depending on this parser. After
that: `maven-release-allowlist.json` (publishing confined to release
workflows) and the "no `repositories` block when a build has no allowlisted
external dependency" rule.

## Decisions required

These are for the repo owner; this spec does not decide them.

1. **Scope of "critical path".** Confirm the definition above: PR CI, local
   development, coverage and releases-from-main are all build/test; only the
   publishing steps are exempt. Is a nightly job that fetches from Maven
   Central acceptable?
2. **Is Gradle itself to go?** For pure libraries only (Tier 2 driver), or also
   as the default for everyone including the build tools? If only for pure
   libraries, confirm Android/Compose apps keep Gradle indefinitely.
3. **Kotlin toolchain source.** Is a pinned standalone `kotlinc` zip from
   GitHub acceptable as a toolchain dependency, in the same class as `node`
   and `rustc` in B06, or does it count as a third-party download?
4. **Gradle wrapper.** Six `gradle-wrapper.jar` files are tracked
   (`git ls-files | grep -c gradle-wrapper.jar`) and CI verifies them
   (`code/scripts/tests/test_verify_gradle_wrapper_jar.py`). Keep, or drop
   with Gradle for pure libraries?
5. **Coverage.** Build our own agent (Tier 2), or accept JaCoCo as a pinned,
   vendored jar with a recorded checksum and no network fetch?
6. **Compose conformance.** The two builds using kotlinx-serialization-json
   belong to Rust packages. Fix them in this effort, or leave them to the Tier 3
   decision about Compose?
7. **Maven release allowlist.** Do we want publishing steps tracked in a
   separate list, as proposed, or merely documented?
8. **Java baseline.** The Kotlin pilot and the class-file API option for the
   coverage agent depend on the minimum JDK. Remain on 21, or move?

## What this buys, and what it does not

It buys freedom from third-party outages in the PR gate for the common case,
removes a recurring dependency alert stream from test frameworks, and gives
Java and Kotlin the same JSON in-repo implementation the other languages are
getting. The Tier 1 work alone ends the JUnit and jackson downloads, which is
the largest part of the 429 and 403 failures, though not all: until the Kotlin
plugin and JaCoCo are gone, Gradle still touches Maven on every cold run.

It does not buy independence from the JDK, which is itself a very large
dependency, nor from the Kotlin compiler, which we would pin rather than
replace. It does not touch Android or Compose. And like Tier 2 in B06 it moves
work in-house: our JSON serializer's bugs are ours, with no upstream and no
advisory feed. That trade is reasonable for a repo whose purpose is learning by
building and is not advice for production systems.
