---
category: Supply chain & CI pinning
---

# A dependency gate must reject syntax it does not understand, not skip it

The first draft of the JVM/Maven slice of `third_party_dependency_policy.py`
(B06a) parsed Gradle Kotlin DSL by recognising known spellings
(`implementation("g:n:v")` inside `dependencies {}`, `id("x")` inside
`plugins {}`) and silently ignoring everything else. Its own tests and
negative controls all passed, and the real repository was inventoried
correctly. The security review still found more than a dozen ways for a PR
to add an external dependency the gate never saw: an unknown configuration
name, `dependencies.add(...)`, `resolutionStrategy` substitution,
`pluginManager.apply`, `apply(from = ...)`, code inside `${...}` templates, a
`val` whose initialiser was never inspected, a stray `group = ...` in an
unrelated build making an external coordinate look local, Groovy comment and
string forms the masker lexed differently from Groovy, and build files not
named `build.gradle*`.

The tests had only checked that the parser finds what it is supposed to find.
For a security gate, the question is the reverse: does anything reach the
build that the parser did not account for?

Fix: the gate fails closed. Every tracked Gradle file and all of `buildSrc/`
are read from the git index. A small, explicit grammar is accepted, and
anything outside it is an error naming file and line: unknown statements,
unconsumed strings, unsupported template bodies, reject-listed APIs, Groovy
scripts, and any repository other than the three approved ones. The few real
exceptions in the repo are exact, reviewed constants. Locality comes from
in-repo builds, not from what a PR declares.

Rule: when writing a parser that gates what enters the build, write the
negative space first. Ask "what can a file do that this parser does not
model?", make each such construct an error, and add a PoC test for each
bypass a reviewer finds.
