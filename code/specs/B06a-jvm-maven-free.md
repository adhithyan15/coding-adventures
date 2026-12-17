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

**Next slice (the structural backstop).** See "Slice 2 — the offline backstop"
below: an offline build against a hash-pinned seed, with egress denied. After
that: `maven-release-allowlist.json` (publishing confined to release workflows)
and the "no `repositories` block when a build has no allowlisted external
dependency" rule.

## Slice 2 — the offline backstop

Slice 1 reads what build files *declare*. It never runs Gradle, and it pins no
version or hash (see its known gaps above). Slice 2 changes the question from
"does the text look allowed?" to "does the build succeed with the network
unplugged?". A download nobody declared then fails the build, which backs up the
parser without replacing it (see "What the backstop does not prove"). It is a section of its own because it has its own threat model,
files, CI job and sub-slice order. Each sub-slice (2a to 2d) is a small PR that
is useful alone and blocks nothing else; none of them pauses other JVM work.

The cost of the status quo is concrete. On 2026-12-17, slice 1's own pull
request (#21736, commit f080137) failed `build (ubuntu-latest)` for a reason
unrelated to its diff: six Android apps (`kotlin/programs/01-hello-world`,
`02-water-counter`, `04-persistence`, `06-notifications`, `07-wearos`,
`visicalc-android`) failed while configuring Gradle because
`repo.maven.apache.org` returned HTTP 429 Too Many Requests for the Kotlin
standard library and Gradle plugin jars. The diagnosis is recorded on the pull
request (issue comment 7792907124); a merge of main produced a fresh, green
run. An offline build against a pinned seed cannot fail that way.

Terms. The **seed** is the set of artifact files, each pinned by SHA-256, that
the allowlisted names resolve to. The **lock** is its committed description.
The **backstop** is the CI job that builds against the seed with no network.
**Exempt** means named in the exemption file and reported as "not checked".

### Where JVM builds run today (verified against `ci.yml` on origin/main)

- **Package BUILDs** (about 153 `packages/java`, 150 `packages/kotlin`, 3
  `programs/java`, 15 `programs/kotlin`; counted with `git ls-files` on
  `build.gradle.kts`) run in the `build` job (`build (${{ matrix.label }})`).
  Toolchain steps `Set up JDK 21` and `Set up Gradle` (system `gradle` via
  `gradle/actions/setup-gradle`, which caches `~/.gradle`) precede the step
  `Build and test affected packages` on pull requests and its full-build
  counterpart on main. The build tool runs each package's `BUILD`, which for
  library packages is `gradle --no-daemon --no-build-cache --max-workers=1 test
  check` under a `.build-locks/jvm-test-bootstrap.lock` lock. The Android apps
  run `./gradlew assembleDebug` from their `BUILD`, and also in the separate
  workflow `build-kotlin.yml` (`Build Kotlin Apps`, path-filtered on
  `code/programs/kotlin/**`).
- **Build-tool programs.** The `consumer-validation` job (`ADJ and build-tool
  consumers`), step `Verify build-tool conformance corpus`, runs `gradle ...
  clean check` on `programs/java/build-tool` and `programs/kotlin/build-tool`.
- **Compose conformance.** The job `mosaic-linux-runtime`, starting at the step
  `Round-trip Rust engine through standard Compose binding` (the Gradle
  invocations are in `ci.yml` lines 3683 to 3905 on origin/main at the time of
  writing), runs `compileKotlin`, `createDistributable` and display harnesses
  on emitted projects. It is not part of `build`.

### Measured cost

The backstop repeats the compile and test work that `build` already does for
the same packages, so the honest cost is a package's own build time. Measured
from the job logs of 12 successful `build (ubuntu-latest ...)` legs that ran
Gradle, taken from the latest 100 completed `ci.yml` runs (REST: `actions/
workflows/ci.yml/runs`, then `actions/jobs/<id>/logs`, reading the build
tool's per-package `BUILT <seconds>` table): 61 package observations covering
20 distinct packages.

| | packages | observations | median | min | max |
|---|---|---|---|---|---|
| Java | 14 | 52 | 16.2 s | 5.7 s | 70.9 s |
| Kotlin | 6 | 9 | 44.8 s | 25.6 s | 83.7 s |

The mean over the 20 packages' medians is 31 s per package. `Set up Gradle`
took 8 to 20 s (median 9 s) over 7 runs. From this:

- A sample of 10 to 15 packages is about **5 to 8 minutes serial** (10 x 31 s to
  15 x 31 s, plus JDK and Gradle setup), so the earlier plan's 5 to 8 minute
  figure holds, now with a derivation. This is an estimate: those timings were
  taken with a warm Gradle cache, in parallel with other build legs, and
  under `build`'s dependency order, and the backstop adds a `--no-daemon` JVM
  start per package and a seed restore. 2c MUST re-measure on its own job and
  record the figure here.
- The whole tree is about 321 builds, roughly 321 x 31 s = **2.8 hours serial**.
  That is not acceptable as one job, so 2d MUST shard and run only affected
  builds (the detect job already computes `needs_java` and `needs_kotlin`).
  Kotlin packages cost about three times a Java package.

### Threat model

The backstop is a defence-in-depth layer (CLAUDE.md principle 19), not a
sandbox. Three actors matter. A **pull-request author** controls
`build.gradle.kts`, `settings.gradle.kts`, `gradle.properties`, wrapper
properties and any script Gradle loads, and so controls code that runs inside
the backstop job. A **dependency or mirror** may serve different bytes than
yesterday. A **same-repo branch** can write GitHub Actions cache entries that
other refs may restore. Trust therefore flows only from the checked-out
*trusted* ref (main, or the base of a PR) and from published upstream
checksums and signatures; it never flows from a cache, from a manifest inside a
cache, or from the PR's own build files. Each requirement below names the layer
it adds, and the "does not prove" list says what remains.

### Requirements

**R1. The lock.** `code/specs/data/third-party-dependencies/maven-seed.lock`
MUST list every file a backstopped build may resolve, one entry per file:
`group:name:version`, classifier, extension, `sha256`, canonical source URL, the
allowlist name in `maven-allowlist.json` that roots it (`via`), and the
provenance recorded at generation: which published checksum files matched
(`.sha256`, `.sha1`, `.md5` as available), the `.module` metadata hash, and the
PGP key id (and Sigstore bundle id where published) that verified the artifact.
Plugins appear as their marker artifact (`<id>:<id>.gradle.plugin:<version>`)
plus transitive closure. Each `gradle-dist:<version>` allowlist entry appears
with the `distributionSha256Sum` slice 1 already requires in the tracked wrapper
properties. The file is sorted and line-oriented. It is generated, never
hand-edited, by `code/scripts/jvm_offline_seed.py lock`.

**R1a. Generator trust rules** (a hash taken at generation is trust on first
use, so the generator must verify what it can before it records anything). The
generator is the only code path allowed to contact Maven hosts, and only when
run by a maintainer or by the seed job, never from a fork PR. It MUST: use HTTPS
only; fetch only from a host allowlist (`repo.maven.apache.org`,
`plugins.gradle.org`, `dl.google.com`/`maven.google.com`, `services.gradle.org`),
refusing any redirect to another host; fetch each artifact's published
checksums and its `.asc` signature and verify the signature against a pinned
key set (`code/specs/data/third-party-dependencies/maven-signing-keys.json`,
key id, fingerprint, owner of the name), failing on an unsigned artifact unless
a reviewed per-name exception records why; verify Sigstore bundles where the
publisher offers them; and, where feasible, cross-check the sha256 against a
second independent source (a different mirror, or the publisher's own
release page) and fail on disagreement. It records the key id in the lock. The signing-key file is
itself trust on first use, so each key's fingerprint MUST be recorded from an
out-of-band source (the publisher's own site or release notes, with the URL and
retrieval date stored beside it), and a changed or added key fails generation
unless the change is explicitly flagged and reviewed. Per-name unsigned
exceptions live in `code/specs/data/third-party-dependencies/maven-unsigned-exceptions.json`
(see Decision 13). The generator prints a human-review summary for every lock diff: new coordinates,
new source hosts, new or changed signing keys, and artifacts with no signature.
That summary is what a reviewer reads; a diff of 400 hash lines is not reviewable
on its own.

**R2. Lock and allowlist agree.** `jvm_offline_seed.py check` MUST fail, naming
the entry and the regeneration command, if (a) a lock entry has no `via` in
`maven-allowlist.json`, (b) an allowlist name that resolves from a Maven
repository (not a `gradle-dist:` name, not exempt) has no lock entry, (c) the
lock is unsorted or has a duplicate key, (d) a `sha256` is not 64 lowercase hex
digits, or (e) a source URL is not exactly the canonical template for an
allowlisted repository and the coordinate-derived path
(`https://<allowed host>/<repo path>/<group as path>/<name>/<version>/<name>-<version>[-classifier].<ext>`),
or carries userinfo, a query string or a fragment. The check is offline and
runs in `ci.yml` job `contracts`, step `Verify repo-wide metadata contracts`,
right after `third_party_dependency_policy.py check --ecosystem maven`. R2 shows
only that lock and allowlist are *consistent*: a PR that changes both together
passes it. That is why R2a exists.

**R2a. Human gate on trust inputs.** `.github/CODEOWNERS` MUST name an owner for
`maven-seed.lock`, `maven-allowlist.json`, `maven-signing-keys.json`,
`jvm-offline-exempt.json`, `maven-unsigned-exceptions.json`,
`code/scripts/jvm_offline_seed.py`, the seed and backstop workflow files,
`.github/workflows/ci.yml` (or at least the step that runs the R2 contracts
check, if CODEOWNERS can name it separately) and the `jvm-offline-backstop`
registry entry in `ci-gates.json`, matching the existing VER31 pattern in that file, so a PR that
touches any of them waits for code-owner review. Reviewing those diffs is the
control that stops a coordinated lock-plus-allowlist change; the check cannot.
CODEOWNERS only works if the repository ruleset enforces "require review from
code owners" for those paths with no bypass actors. That is an owner setting the
spec cannot itself enforce; 2a adds a policy test that reads the ruleset over
REST (`repos/<owner>/<repo>/rulesets`) and fails if the rule is missing, and
where the token cannot read rulesets the test reports "not checked", never a
pass. Recorded as Decision 14.

**R2b. Trusted control plane.** On `pull_request` the default checkout is the PR
merge commit, so a PR can edit the verifier, the lock, the signing keys, the
workflow and the self-check together and pass its own checks. Therefore the
lock reader, the seed verifier, the namespace self-check, the summary writer and
the exemption check MUST run from a separate checkout of the PR **base** ref
(`github.base_ref` at its current SHA). The PR head is used only as build input
(the build files under test). Any difference between base and head in the
control files (the R2a list) is reported as `needs owner review` in the summary
and fails the job until a code owner approves; it is never a pass. For `push`
to `main` the base and the head are the same commit.

**R3. Populating and trusting the seed.** A `jvm-offline-seed` job builds the
seed from the lock into a file repository (preferred) or a `GRADLE_USER_HOME`
layout. It verifies every file against its lock `sha256` before writing it and
fails closed on a mismatch, a missing file or an unlisted extra file.

- *Who may write.* The seed is written to the Actions cache only by a run on
  `push` to `main` or a protected `workflow_dispatch` that requires an
  environment approval. Pull-request jobs, including same-repo branches, are
  restore-only: they use `actions/cache/restore` with an exact key (the SHA-256
  of the lock file) and no `restore-keys`, so a prefix match cannot select
  another entry. `pull_request_target` is forbidden for every job in this
  design, and the seed job never executes PR-controlled build files and holds
  no write-capable token while PR code runs anywhere.
- *What is trusted.* After every restore, and again before every build,
  a verifier compares each file in the seed to the lock read from the
  checked-out trusted ref. It never reads a manifest stored inside the cache.
  A restored cache is not trusted (the rule this spec already applies to
  toolchain archives). Where the seed is small enough (the plan: tens of MB),
  the job SHOULD skip the cache and rebuild the seed from the lock on every run
  instead; the cache is an optimisation to adopt only after measuring it.
- *Who regenerates.* Authors run `jvm_offline_seed.py lock` locally and commit
  the diff for CODEOWNERS review. The seed job verifies that fetching the same
  URLs reproduces the lock's hashes (this detects non-determinism and a
  compromised mirror, not a bad first generation, which R1a addresses).
  Nothing regenerates the lock automatically on `pull_request`. When a PR
  changes the lock and the cache misses, the network fetch that fills the seed
  runs in the seed job from the base-ref tooling, before any PR build code runs,
  and with no tokens beyond read-only `contents`. The fetch is verified against
  the PR's lock, so it is only as trustworthy as that lock's review (R2a).

**R4. The `jvm-offline-backstop` job.** On Linux, for each in-scope build:

*Command.* `gradle --offline --no-daemon --no-build-cache --max-workers=1 test
check` (the flags of the package `BUILD` lines plus `--offline`),
`org.gradle.daemon=false`, and `gradle --stop` afterwards. The job runs the
Gradle line directly, not the `BUILD` file, so the shared `.build-locks` lock is
not needed.

*Job authority (PR build code runs here).* `permissions: contents: read` and
nothing else: no `id-token`, no `packages`, no secrets. The `setup-gradle` step is
configured `cache-read-only: true` (or replaced by a plain install of the pinned
distribution), and `actions/*` and `gradle/actions` are pinned by full commit
SHA, as `ci.yml` already does. The Gradle step runs with `GITHUB_TOKEN`,
`ACTIONS_RUNTIME_TOKEN`, `ACTIONS_CACHE_URL` and `ACTIONS_ID_TOKEN_REQUEST_*`
unset. Nothing in the job saves a cache; any cache write happens in a separate
job that never executes PR code (R3).

*Environment and Gradle home.* The build starts from `env -i` plus an explicit
allowlist (`PATH`, `HOME`, `JAVA_HOME`, `GRADLE_USER_HOME`, `LANG`, `TMPDIR`).
`GRADLE_USER_HOME` is a fresh directory holding only the seed, plus a
repo-controlled `gradle.properties` and one repo-controlled init script that pin
every repository to the file repository. The job fails if that directory
contains anything else (`init.d`, an extra `gradle.properties` key, proxy keys
`systemProp.http*`/`https*`, `~/.m2/settings.xml`), if `GRADLE_OPTS`,
`JAVA_TOOL_OPTIONS`, `JDK_JAVA_OPTIONS` or proxy variables are set, or if the
command line carries `-I`/`--init-script`. No `docker.sock` or `ssh-agent`
socket is mounted or exported. After the build the seed is re-verified against
the lock (R3) and the build fails if any file in it changed or if Gradle
resolved anything from outside it.

*Egress and isolation.* Denial is by a network namespace, so it holds even if a
build ignores `--offline`. The step that runs PR code MUST use a tool or
AppArmor profile scoped to that one invocation (`bwrap --unshare-net
--unshare-pid --unshare-ipc`, or `unshare --net --pid --ipc --mount-proc` under
a scoped profile); this is the only permitted option. Flipping
`kernel.apparmor_restrict_unprivileged_userns=0` for the whole VM (what `KILN05`
does) lowers hardening for PR code, so it is not allowed here. If a sysctl must
be toggled to launch the sandbox, it is toggled immediately before launch and
restored immediately after the sandbox exits, in steps that run no PR code
outside the sandbox, and the summary says so.

*Separation from the job's control plane.* Gradle runs PR code under the
runner's uid, so by default it could write `$GITHUB_ENV`, `$GITHUB_PATH`,
`$GITHUB_OUTPUT`, `$GITHUB_STEP_SUMMARY`, the checkout and the tool cache, and
so forge a pass or poison a later step. The sandbox MUST therefore get a
read-only bind of the root filesystem, a writable *copy* of the project and a
private tmpdir as its only writable paths, and the seed read-only. The
`GITHUB_*` file paths, the runner's `_temp`, `_actions` and `_work` control
areas and the tool cache are not mounted. The post-build seed re-verification
and the summary writer run from the pristine base-ref checkout (R2b) in a
separate step after the sandbox exits, and the sandbox's output is untrusted
data (only an exit status and a log are read from it). Preferred shape: a
separate job with no cache credentials and no secrets runs the sandbox and
hands back only a result artifact, which a second, trusted job validates and
turns into the summary and the check result. 2c may start with the single-job
form if it meets every other sentence in this paragraph and its acceptance
test shows control 7 (a build that writes to the control plane) failing the
job; it moves to the two-job form in a follow-up. Before every build, a
self-check *inside the same namespace invocation* MUST show that only `lo` is in
`/proc/net/dev` and that a connect to a canary address fails; the job fails if
not. Gradle's test workers talk over loopback, so `lo` must be up; that is an
assumption to be proven in 2c. A namespace does not isolate abstract or
filesystem unix sockets that are mounted into it, which is why none are
exported and the mount namespace is separate where available. If the runner
cannot create the namespace the job fails; it never falls back to `--offline`
alone.

*Repositories.* Every settings file MUST resolve only from the seed: slice 1's
parser (2a) rejects `mavenLocal()`, `flatDir`, `ivy {}` and arbitrary file
repositories, rejects dynamic or changing versions (`+`, `latest.*`, `SNAPSHOT`,
version ranges), and requires `pluginManagement` and
`dependencyResolutionManagement` with `repositoriesMode =
RepositoriesMode.FAIL_ON_PROJECT_REPOS`; the repo-controlled init script sets
the file repository with `exclusiveContent` for the seed's groups. Composite or
included builds may not pull from outside the repository (slice 1 already
checks `includeBuild` paths). Toolchain auto-provisioning
(`org.gradle.java.installations.auto-download`, the foojay resolver plugin) is
off in the job and its use is a failure.

*Reporting.* The job runs only when JVM files, the lock, the allowlist, the
exemption file or the job itself change (detect outputs `needs_java`,
`needs_kotlin`); it is registered in `code/specs/data/ci-gates.json` and listed
in `ci-gate`'s `needs`. It writes a table to `$GITHUB_STEP_SUMMARY` with one row
per build and exactly three states: `passed (offline, namespace-isolated)`,
`failed`, `not checked (exempt)`. The tracked-build set is derived: every
`build.gradle.kts` the slice-1 parser reads is run or named in the exemption
file, and a build that is neither fails the job. A build that cannot be run is
never counted as passed.

**R5. The exemption file.** `code/specs/data/third-party-dependencies/jvm-offline-exempt.json`
holds entries `{path, reason, owner, expires | issue}`. Paths are exact build
file paths: no globs and no directory prefixes. An entry needs an owner and
either an expiry date no more than 90 days ahead or a GitHub issue; an expired
entry fails the job. The file is under CODEOWNERS (R2a). The step summary shows
the exemption diff against the base ref, and the check fails if the exempt count
grows over the base by more than a per-PR cap (default 0; raising it requires
changing a CODEOWNERS-owned file). There is no approval label: labels are not
bound to a commit, can be applied by triage and write users, and survive later
pushes. Growth is approved only by a code-owner PR review on the current head
SHA, with stale approvals dismissed on push by the ruleset (R2a). The 90-day
horizon is validated against the date committed in the file relative to the
base ref's commit date, never a date supplied by the PR description or a
workflow input. This exemption check runs in `ci-gate`'s required set, not only
inside the job. The exempt scopes are the highest-risk ones, and the spec
says so: Android builds (AGP, R8, AAPT2, SDK downloads), Compose desktop
packaging, and the macOS and Windows legs are exactly where unreviewed
downloads and the least isolation remain. Initial entries, each with its reason:

- Android apps (anything applying `plugin:com.android.application`, plus
  `build-kotlin.yml`): Tier 3, one tracking issue, removed when the Android
  closure is locked.
- Compose builds in `mosaic-linux-runtime`: they need the JetBrains dev
  repository, sit inside a Rust job, and build emitted projects outside the
  tracked-build set.
- The build-tool programs in `consumer-validation`, until 2d.
- macOS and Windows legs: no unprivileged namespace, so egress cannot be denied;
  `--offline` alone is reported only as a note, never as a pass.

**R6. Negative controls.** Each is a test that fails if the bad input is
accepted, and each runs in the same namespace invocation as real builds, so a
control cannot pass in a different environment than the build it guards:

1. *Unlisted artifact.* `check` rejects a lock entry whose `via` is not
   allowlisted; under the backstop a temporary project declaring a coordinate
   absent from the lock fails with a network-denied or offline-resolution error.
2. *Tampered hash.* Flip one nibble of one lock `sha256`; seed population fails
   with the entry named.
3. *Network under `--offline`.* A task opens a socket to a Maven host and fails
   inside the namespace though Gradle was started `--offline`.
4. *Wrapper URL.* A project whose `gradle-wrapper.properties` points
   `distributionUrl` at a different host or version fails; a distribution
   already present in `~/.gradle` must not satisfy it (the cache is empty by
   construction).
5. *Toolchain provisioning.* A project requesting a toolchain the seed lacks
   fails instead of downloading one.
6. *Redirected repositories.* Each of an `init.d` script, `-I`, `GRADLE_OPTS`
   and a proxy variable is planted in turn and the environment check fails.
7. *Control-plane write.* A build that tries to append to `$GITHUB_ENV` or
   `$GITHUB_STEP_SUMMARY`, or to overwrite the verifier in the checkout, fails
   (the path is not writable or not mounted), and a head-modified verifier is
   not the one that runs.
8. *Namespace self-check.* The self-check is run with the namespace deliberately
   not entered and must fail.

A control that stops failing is a CI failure. Controls 1, 2, 6 and the
2a/2b-visible halves are unit tests that need no Gradle.

**R7. Honesty about coverage.** Docs and the step summary MUST state covered and
exempt counts. Anything not run is "not checked". No line may say the JVM lane
is offline-clean while exemptions exist.

### What the backstop does not prove

- Offline success shows a build did not need the network *in that run*. It does
  not show the build is correct, reproducible, or free of hostile code. A
  hostile build script can still read the seed, the checkout and anything the
  namespace leaves reachable; the namespace and the removed tokens limit damage,
  they do not make PR code safe.
- Locked hashes do not protect against a malicious-but-approved allowlist entry
  or a poisoned first generation that also carries a valid signature from a
  compromised key. R1a (signatures, a second source) and R2a (human review) make
  that expensive, not impossible.
- Nothing is proved about exempt builds, which stay exposed to Maven outages and
  are the riskiest; nor about macOS and Windows, which run `build` unprotected.
- The system `gradle` from `setup-gradle` is not pinned by us until 2c pins the
  `gradle-dist` zip by sha256 and runs it from the seed; until 2d the rest keep
  the unpinned binary.
- JDK provisioning (`setup-java`) is out of scope.
- A green backstop on a PR that does not touch JVM paths is "not run", not
  "passed".

### Deferred: Gradle dependency verification metadata

`gradle/verification-metadata.xml` under strict verification is not part of
slice 2 in general. It checks every resolved artifact (and optionally its
signature) inside Gradle, which is stronger and more granular than our lock. It
is deferred for the whole tree because it must be generated and kept in step per
build tree (about 320 trees), producing a very large, merge-conflict-prone file
set; it changes build behaviour that slice 1 bans from `gradle.properties`
(`org.gradle.dependency.verification` is rejected today); and it duplicates, at
higher maintenance cost, the hash check R3 performs once. One narrow use is
pulled forward: dependency locking or strict verification for the **buildscript
classpath** (the plugins that execute inside Gradle) of the sampled builds in
2c, because that classpath is code that runs with the build's authority.
Revisit the rest once the lock shows a gap it could close.

### Sub-slices

Each merges alone, leaves CI green, and no other work waits on it. Work added by
the security review sits in the earliest sub-slice it can be enforced in.

**2a. Lock, trust rules and agreement check.** Adds `jvm_offline_seed.py`
(`lock`, `check`), unit tests, the committed lock and signing-key file, the
R1a generator rules, the R2 check (including the URL template), CODEOWNERS
entries and the ruleset policy test (R2a), the base-ref control checkout
(R2b), and the slice-1 parser additions that ban `mavenLocal`,
`flatDir`, `ivy`, file repositories and dynamic or changing versions, and
require `FAIL_ON_PROJECT_REPOS`. No new CI job. Acceptance: `check` passes on
main; deleting an allowlist name, adding a lock line or a non-canonical URL
fails with the regeneration hint; the lock diff prints the review summary;
control 1 (lock half) fails as expected; a build file with a dynamic version
fails the policy check.

**2b. Seed population.** Adds `populate` and the `jvm-offline-seed` job (R3):
main-only cache writes, restore-only PR jobs with an exact key, verification
against the trusted lock, `pull_request_target` banned (a policy test greps the
workflows). Acceptance: the seed builds from the lock on a clean runner; control
2 fails; a PR-branch run cannot write the cache; nothing depends on the job yet.

**2c. Backstop on a sample.** Adds `jvm-offline-backstop` (R4) on 10 to 15 pure
Java and Kotlin packages: least-authority job, `env -i`, seed-only Gradle home,
scoped namespace with self-check, the pinned `gradle-dist` zip run from the
seed, buildscript-classpath locking for the sample, the exemption file and
its diff check (R5, no labels), the sandbox separation of R4 (read-only root,
writable project copy, no `GITHUB_*` paths, post-build verify and summary from
the base ref), the summary table and controls 3 to 8. The job is in
`ci-gate`'s `needs` for the sample only. Acceptance: the sample passes offline;
every control fails as expected; an uncovered, non-exempt build fails the job;
the measured wall time replaces the estimate above.

**2d. Full coverage.** Expand to every non-exempt build in waves, sharded and
affected-only, shrinking exemptions by issue. Acceptance: covered plus exempt
counts in the summary equal the tracked-build count.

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
9. **Egress denial.** Require a network namespace on Linux (the job fails if
   unavailable), or accept `--offline` alone where namespaces are blocked?
   Recommended: require the namespace; `--offline` cannot catch a task that
   opens its own socket.
10. **Who may regenerate the lock.** Default: authors run the script locally
    and commit the diff, which needs CODEOWNERS review; nothing regenerates the
    lock automatically on `pull_request`; the only seed-writing job runs on
    `push` to `main` or a protected `workflow_dispatch` with environment
    approval. Alternative: allow the seed job to open the regeneration PR.
11. **Gate timing.** Make `jvm-offline-backstop` required at 2c on the sample, or
    report-only for a week of measured runs first? Recommended: required from
    2c, since the sample is small and a flaky required check is a finding.
12. **Backstop scope per PR.** Run only when JVM paths, the lock or the allowlist
    change (recommended), or on every PR?

13. **Unsigned artifacts.** Some Maven artifacts publish no PGP signature.
    Fail generation for them (recommended). Exceptions live in
    `maven-unsigned-exceptions.json`, are keyed by name, version and sha256 (so
    they expire when the version changes), need a recorded reason, and require a
    second-source hash match.
14. **Enforcing code-owner review.** Rulesets must require code-owner review
    with no bypass for the R2a paths. The spec cannot set this; the owner must.
    Recommended: yes, plus the REST policy test.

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
