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
unplugged?". A download nobody declared then fails structurally, whatever the
parser missed. It is a section of its own because it has its own threat model,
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

### Requirements

**R1. The lock.** `code/specs/data/third-party-dependencies/maven-seed.lock`
MUST list every file a backstopped build may resolve, one entry per file:
`group:name:version`, classifier, extension, `sha256`, source URL, and the
allowlist name in `maven-allowlist.json` that roots it (`via`). Plugins appear
as their marker artifact (`<id>:<id>.gradle.plugin:<version>`) plus transitive
closure. Each `gradle-dist:<version>` allowlist entry appears with the
`distributionSha256Sum` that slice 1 already requires in the tracked wrapper
properties. The file is sorted and line-oriented. It is generated, never
hand-edited, by `code/scripts/jvm_offline_seed.py lock`; the generator is the
only code path allowed to contact Maven hosts, and only when run by a
maintainer or the seed job (R3), never from a fork PR.

**R2. Lock and allowlist agree.** `jvm_offline_seed.py check` MUST fail, naming
the entry and the regeneration command, if (a) a lock entry has no `via` that is
in `maven-allowlist.json`, (b) an allowlist name that resolves from a Maven
repository (not a `gradle-dist:` name, not exempt) has no lock entry, (c) the
lock is unsorted or has a duplicate key, or (d) a `sha256` is not 64 lowercase
hex digits. The check is offline and runs in `ci.yml` job `contracts`, step
`Verify repo-wide metadata contracts`, right after
`third_party_dependency_policy.py check --ecosystem maven`. Removing a name from
the allowlist therefore forces regenerating the lock in the same change, as B06
requires of stale entries.

**R3. Populating the seed.** A `jvm-offline-seed` job MUST build the seed from
the lock into a file repository (preferred) or a `GRADLE_USER_HOME` layout,
verifying every file against its lock `sha256` before writing it, and MUST fail
closed on a mismatch, a missing file or an unlisted extra file. The cache is
keyed on the SHA-256 of the lock file, never on a version string, and MUST be
re-verified after every restore (a restored cache is not trusted, the same
rule this spec applies to toolchain archives). The job MUST NOT write the cache
on `pull_request` events from forks. Backstop jobs read the seed read-only.

**R4. The `jvm-offline-backstop` job.** On Linux it MUST run each in-scope
build with `gradle --offline --no-daemon --no-build-cache --max-workers=1 test
check` (the flags of the package `BUILD` lines, plus `--offline`), with
`org.gradle.daemon=false`, `GRADLE_USER_HOME` pointing at the verified seed, and
`gradle --stop` afterwards so a daemon started earlier cannot carry state. It
runs the Gradle line directly, not the `BUILD` file, so the shared
`.build-locks` lock is not needed. Egress to Maven hosts MUST be denied by a
network namespace (`unshare --net` inside an unprivileged user namespace, the
prerequisite `KILN05` already documents, including setting
`kernel.apparmor_restrict_unprivileged_userns=0` on Ubuntu runners), so the
denial holds even if a build ignores `--offline`. If the runner cannot create
the namespace the job MUST fail, not fall back to `--offline` alone. Gradle's
test workers talk over loopback, so the namespace needs `lo` brought up; that
is an assumption to be proven in 2c, not something verified here. The job runs
only when JVM files, the lock, the allowlist or the job itself change (detect
outputs `needs_java`, `needs_kotlin`), is registered in
`code/specs/data/ci-gates.json` and listed in `ci-gate`'s `needs`, and writes a
table to `$GITHUB_STEP_SUMMARY` with one row per build and exactly three
states: `passed`, `failed`, `not checked (exempt)`. The tracked-build set is
derived, not listed: every `build.gradle.kts` the slice-1 parser reads is either
run or named in the exemption file, and a build that is neither fails the job.
A build that cannot be run is never counted as passed.

**R5. The exemption file.** `code/specs/data/third-party-dependencies/jvm-offline-exempt.json`
holds entries `{path, reason, owner, expires | issue}`. An entry without an owner
and either an expiry date or a GitHub issue is invalid; an expired entry fails
the job. Initial exemptions, each with its reason in the file:

- Android apps (anything applying `plugin:com.android.application`, plus
  `build-kotlin.yml`): AGP, R8, AAPT2 and the Android SDK need downloads the lock
  does not describe. They are Tier 3. One tracking issue, removed in a later
  slice when the Android closure is locked.
- Compose builds in `mosaic-linux-runtime`: they need the JetBrains dev
  repository, sit inside a Rust job this backstop does not run, and are outside
  the tracked-build set in any case (they build emitted projects).
- The build-tool programs in `consumer-validation`, until 2d.
- macOS and Windows legs: no unprivileged network namespace, so egress cannot be
  denied; `--offline` alone is reported only as a note, never as a pass.

**R6. Negative controls.** Each is a test that fails if the bad input is
accepted:

1. *Unlisted artifact.* `check` rejects a lock entry whose `via` is not
   allowlisted (unit test, offline, no Gradle). Under the backstop, a temporary
   project declaring a coordinate absent from the lock fails with a
   network-denied or offline-resolution error.
2. *Tampered hash.* Flip one nibble of one lock `sha256`; seed population (R3)
   fails with the entry named.
3. *Network under `--offline`.* A build whose task opens a socket to a Maven
   host fails inside the namespace even though Gradle was started `--offline`:
   the namespace, not the flag, is the boundary. Run once per backstop run.

A control that stops failing is a CI failure.

**R7. Honesty about coverage.** Docs and the step summary MUST state covered
and exempt counts. Anything not run is "not checked". No line may say the JVM
lane is offline-clean while exemptions exist.

### What the backstop does not prove

- Offline success shows the build did not need the network *in that run*. It
  does not show the build is correct, reproducible or free of hostile code; a
  task can still read the seed, write files or run anything the namespace allows.
- It proves nothing about builds in exempt scopes, which stay exposed to Maven
  outages, nor about macOS and Windows, which run `build` unprotected.
- Hashes in the lock attest that bytes are unchanged since generation. A
  poisoned upstream at generation time is locked in; mitigation is review of
  the lock diff and regenerating only through R3's reproduce-from-source check.
- The system `gradle` from `setup-gradle` is not hash-pinned by us; only the
  wrapper distributions are. 2c adds the pinned `gradle-dist` zip run from the
  seed for the sample, and until 2d the rest keep the unpinned binary.
- JDK provisioning (`setup-java`) is out of scope.
- A green backstop on a PR that does not touch JVM paths is "not run", not
  "passed".

### Deferred: Gradle dependency verification metadata

`gradle/verification-metadata.xml` under strict verification is not part of
slice 2. It checks every resolved artifact (and optionally its signature) inside
Gradle, which is stronger and more granular than our lock. It is deferred
because it must be generated and kept in step per build tree (about 320 trees),
producing a very large, merge-conflict-prone file set; it changes build
behaviour that slice 1 deliberately bans from `gradle.properties`
(`org.gradle.dependency.verification` is rejected today); and it duplicates, at
higher maintenance cost, the hash check R3 already performs once, centrally.
Revisit once the lock exists and shows a gap it could close.

### Sub-slices

Each merges alone, leaves CI green, and no other work waits on it.

**2a. Lock and agreement check.** Adds `jvm_offline_seed.py` (`lock`, `check`),
unit tests, the committed lock and the R2 check in `contracts`. No new CI job.
Acceptance: `check` passes on main; deleting an allowlist name or adding a lock
line fails with the regeneration hint; control 1 (lock half) fails as expected.

**2b. Seed population.** Adds `populate` and the `jvm-offline-seed` job (R3).
Acceptance: the seed builds from the lock on a clean runner; control 2 fails as
expected; the cache key is the lock hash and a re-verify step follows restore.
Nothing depends on the job yet.

**2c. Backstop on a sample.** Adds `jvm-offline-backstop` (R4) on 10 to 15 pure
Java and Kotlin packages, the exemption file (R5), the summary table and
control 3. The job is in `ci-gate`'s `needs` for the sample only. Acceptance:
the sample passes offline; control 3 fails as expected; an uncovered, non-exempt
build fails the job; the measured wall time replaces the estimate above.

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
10. **Who may regenerate the lock.** Only the seed job on a protected branch, or
    any PR author? Recommended: authors run the script locally and commit the
    diff; the seed job verifies it reproduces the same hashes from the source
    URLs and never writes from forks.
11. **Gate timing.** Make `jvm-offline-backstop` required at 2c on the sample, or
    report-only for a week of measured runs first? Recommended: required from
    2c, since the sample is small and a flaky required check is a finding.
12. **Backstop scope per PR.** Run only when JVM paths, the lock or the allowlist
    change (recommended), or on every PR?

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
