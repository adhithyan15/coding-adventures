# VER35ca — Owned closed SourceMap and extern JSON controls

#21304 follows VER35bz before broader SourceMap/extern instrumentation. Add
exactly two native aliases: source-fixture-json and extern-fixture-json. Each
uses its existing fixed fixture crate/source/output configuration and selects
the existing local JSON-diagnostic boolean. SourceMap keeps wrong_hash=false.
Preserve all old mode behavior, argument bounds and unknown-mode refusal; no
caller source/path/flag or general compiler command. Source stays independently
bounded and pinned before build. This change invalidates the earlier native
source's coverage context: preserve its evidence, inherit no percentages.

Add exactly two private runtime cases, source-map-json-type-error and
extern-json-type-error, using the respective aliases, original fixed paths
and output paths. Allow only the existing native-driver runtime profile;
reject direct rustc generation and either existing coverage capture mode.
Require status1, empty stdout/artifact and VER35bz's strict case-specific
structured E0308/direct-literal predicate. Preserve all earlier standard and
instrumented scripts/argv/arguments; do not reinterpret their raw-text claims.

`ver35_fixture_json_probe.probe_fixture_json_refusals` takes only the existing
toolchain/metadata/support/source digest and optional Docker executable. It
owns a fresh original extern probe (17 frames), walks its SourceMap/MIR/
definition premises and independently re-admits the retained production
ELF/projection/build schema/source hash and all four driver identities. Own
three separate additional fixed runtime roots: existing MIR JSON and the new
SourceMap/extern JSON cases. Stage only the retained native driver plus each
predicate's exact root bytes; SourceMap additionally stages its fixed module.
Require every new runtime tool catalog to equal all four original valid-fixture
catalogs. The existing runtime adapter must independently check its complete
selected tool set against the build catalog's matching identities; build-only
development/support resources stay absent. The build catalog is a superset,
so whole-catalog equality would be an incorrect requirement. Independently decode/recheck each structured
stderr after transport admission. Complete run:20 actual frames. No report,
native bytes, command, source-map or fixture override is accepted from callers.

Reuse existing unprivileged, networkless, read-only, deadline/budget bounded
runtime lifecycle and cleanup. Report frozen-predicate descriptions and
finite owned fixed-source correspondence, retaining unauthenticated origin,
incomplete semantics and unevaluated capabilities/eligibility. No general
honesty, compiled-source closure or authenticated receipt claim. Do not execute
package source or parse native profiles on the host; no new CLI/store/executor.

Test fixed native aliases/argv/source staging, all nested driver/build/source/
projection/catalog drift, each structured root and output/exit mismatch,
transport/tool/teardown refusal and closed overrides. Run pinned rustfmt,
meaningful focused/coverage tests, full VER35/registry/Ruff/docs/lessons checks,
then the actual fixed isolated20-frame run and byte-compare all16 prior
non-build ordinary packets. Independent read-only exact-head review before
warehouse push. Wider fixed-context instrumentation is subsequent work under
#21300. #21303 independent mapping, #21161 source/origin and #21184 effects
remain open; F13 unavailable and no key/account/registry action/qualification.
