# VER-CI-DOCS-SUITE-SELECTOR: package impact for OS and Forme gates

## Problem and scope

At `origin/main@625459e45b2a7abb5336b0d571b3585476303be6`, a change to
`code/specs/VER-BACKLOG.md` legitimately selects the `products-site` repository
input consumer. The build plan adds that consumer's transitive prerequisites so
a fresh worker can build it. Three CI gates currently test their `packages`
clauses against this same prerequisite-closed set. Consequently a docs-only
change selects `build-linux-os-suites`, `build-windows-os-suites`, and
`forme-release-platform` even though none of their exercised packages is a
changed package, a downstream dependent, or a direct repository-input consumer.
The validated baseline plan discovered 6,536 packages and marked 62 affected;
the three jobs were selected. Selection does not mean those jobs ran.

This change affects CI gate selection only. The build plan's affected packages,
prerequisite scheduling, languages, platform overrides, and unrelated gates
keep their existing behavior. The registry has exactly three opt-in gates:
`build-linux-os-suites`, `build-windows-os-suites`, and
`forme-release-platform`. No package source or workflow is removed.

## Two package sets

For each supported platform graph, compute the **impact** set before adding
prerequisites:

1. Start with changed package roots and all their downstream dependents.
2. Add the one-hop Cargo test-trigger dependents of that closure.
3. Add direct repository-input consumers and package-local metadata roots.
4. Union these platform impact sets for CI selection. Do not add their
   prerequisites to this CI impact set.

Keep the existing prerequisite-closed **affected** set for build scheduling.
The two sets must not be conflated. A changed prerequisite still puts its real
downstream consumers in impact, so changing `typescript/forme-sandbox-core`
selects both OS sandbox packages and `typescript/forme-cli` through the
dependency graph. A documentation input that selects `products-site` only as
its direct consumer does not turn the site's build prerequisites into changed
OS/Forme packages.

The registry's optional `package_match_scope` accepts only `impact`. Omitted
means the current affected-set matching. A gate still fires if any declared
`paths` glob matches. The three gates above opt in; all other package clauses
retain their existing affected-set semantics. Unknown scope values fail
registry validation. Force, unavailable diff/package selection, and changes to
the CI workflow, registry, or gate evaluator continue to select all gates.
No unchecked empty impact set may silently disable a gate when its impact
calculation is unavailable.

## Acceptance and bounded evidence

- A `VER-BACKLOG.md`-only committed diff keeps `products-site` and its needed
  prerequisites in the emitted plan but makes the three opt-in gates false.
  Other default affected-set gates, when applicable, remain selected.
- A real `forme-sandbox-core` package source change selects all three gates via
  downstream Linux/Windows sandbox packages and `forme-cli`; confirm this
  downstream closure in the resolved full-plan dependency graph. Direct Linux
  and Windows sandbox changes select their corresponding OS gate. A non-Forme
  native Windows package change such as
  `rust/chief-of-staff-windows-sandbox` also selects the Windows OS gate.
- The direct `FM02` spec path selects the Linux gate; each gate's existing
  direct path inputs continue to select it. A registry self-change and force
  mode select all gates. Nil impact or unavailable diff fails closed.
- Unit tests cover the registry schema, both package sets, path matching, and
  false-positive and positive controls. Full normal validated plans run from
  exact committed source against pinned main; record discovered/affected
  counts and special-job verdicts. `go test` and `go vet` cover the build tool
  and its CI gate evaluator. Plans are selection evidence, not executed BUILD
  jobs, native Windows runs, or proof of the entire dependency graph.
