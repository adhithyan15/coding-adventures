# Changelog — mosaic-compile

## Unreleased

### Fixed — the BUILD runs the crate's tests (#22275)

`BUILD` was `cargo build -p mosaic-compile`. So the crate's 16 unit and 18
integration tests ran in no build and no workflow, and a regression would
have landed unseen. It is now `cargo test -p mosaic-compile -- --nocapture`;
all 34 pass. The new CI-S17 gate (`code/scripts/rust_build_test_policy.py`)
fails any Rust crate whose tests no BUILD runs. Its tests restore this
crate's old BUILD in a copy as their negative control.

- Add an explicit default-off deferred XAML package experiment, routed through all exports, layout variants and project roots; reject it for other backends before emission. Existing builder calls remain eager.

### Added — `mosaic-compile backends`

- New `mosaic-compile backends [--native]` prints the package backends, one per line, in build order; build scripts read it instead of keeping their own list. `--backend` is an enum in the CLI spec (pinned to `Backend::ALL` by `cli_spec_backend_values_are_backend_all`), and `pkg`'s parser, its error message and single-file mode's allowed list are derived from `Backend` instead of three hand-kept copies.

### Fixed — test scratch directories never collide

- Tests named scratch directories by process id and `SystemTime` nanos. macOS
  reports `SystemTime` in whole microseconds, so parallel tests could be handed
  the same directory: `compose_fixtures` failed 4 of 22 local runs, when one
  test found another's `src/` in "its" fresh directory. Every such name (seven
  integration-test helpers and three unit tests) now comes from
  `unique_nonce()`, which adds a per-process atomic counter to the clock.
  `scratch_names_never_repeat_within_a_process` pins it: 1,000 back-to-back
  names are distinct (a clock-only name gave 668).

### Added — `pkg` reports mosstyle v2 warnings (UI90 §4 step 1)

- After a v1 package builds, `pkg` prints one line with its v2 finding
  count, for example: `mosstyle v1: 108 warning(s) against the v2 property
  table`. Set `MOSAIC_STYLE_FINDINGS=1` to list each finding.
- A package that declares `[styles] version = 2` fails instead, listing
  every finding.

### Added — Compose `--emit-project` and `--fixtures` in pipeline mode (EM-6, #14704)

- `--backend compose --emit-project` writes a runnable Compose Desktop
  Gradle project next to the component (UI32 §2.2):
  - `settings.gradle.kts`, `build.gradle.kts` and `README.md`;
  - under `src/main/kotlin/`, `Main.kt`, `MosaicAppShell.kt`, a copy of the
    component, and the platform library.
- `--fixtures` now reach that shell as the story's values, as on every
  other pipeline backend (#14459). This includes list fixtures, so
  `--strict-fixtures` passes on Compose when every value applies.
- The #16930 refusal and the two warnings are gone. A value of a shape no
  backend renders (an object, a mixed list) still fails under
  `--strict-fixtures`. A number or bool that does not parse keeps the
  sample instead, as on the other native shells.
- `tests/compose_fixtures.rs` covers the shell, its fixtures and its
  determinism. `list_fixtures.rs` adds Compose to the native backends.
- `mosaic-compile.json`: the `fixtures` and `emit-project` descriptions now
  cover every pipeline backend.

### Fixed — Compose says it cannot render fixtures, instead of ignoring them (#16930)

- The Compose pipeline takes no `EmitOptions` yet (#14704). It ignored
  `--fixtures` and `--emit-project` silently, so with `--strict-fixtures` a
  story passed on Compose while showing nothing of its fixture. That broke
  the `--strict-fixtures` contract.
- With `--strict-fixtures` it now refuses and exits 1.
- Otherwise it warns that `--fixtures` is ignored and that `--emit-project`
  writes no shell.
- Without either flag, the output and stderr are unchanged.
- `tests/compose_fixtures.rs` pins all three cases.


### Fixed — `--package-search-path` keeps Windows drive paths whole (#16931)

- The list was split on `:` on every OS, so `C:\repo\code\packages` became
  `C` and `\repo\code\packages`. MosaicBook passes absolute package
  directories this way, and the repo's build scripts pass `:`-joined lists,
  which Git Bash turns into `;` lists for a native Windows program.
- `split_package_search_path` keeps Unix exactly as it was: `:` separates.
- On Windows, `;` and `:` both separate, except a `:` right after a lone
  letter at the start of an entry, which is the drive's.
- Empty entries are kept, as `split(':')` kept them, so Unix is
  byte-identical to before.
- The flag's description in `mosaic-compile.json` says so, and a unit test
  pins both platforms.


### Added — `pkg --ios-ui-test <FILE.swift>` (UI89 §4.3)

A repeatable flag that passes XCUITest sources to the artifact builder's new
`build_package_with_ios_ui_tests`. They become a UI test bundle and shared
scheme in the iOS app project. It is refused outside an iOS app build, and
for a name that is not plain. `tests/ios_ui_tests.rs` drives it end to end
through the binary.

### Changed — the list-fixture tests drive `SegmentedControl`'s new flat `options` (UI86, #15420)

`tests/list_fixtures.rs` compiles the real component, whose `options` slot is
`list<text>` since toolkit 0.15, so its fixture and needles are flat labels.
Nested `list<list<text>>` fixtures are still covered by `mosmodel-compiler`'s
`parse_list_fixture` tests and each emitter's literal tests.

### Changed - list story fixtures reach the native backends too (#15428, PR-2)

xaml, swiftui, qt and flutter now render text-list fixtures, so every
backend that renders fixture content takes them. `ListFixtures::Unsupported`
is gone; only paint, which uses fixtures just to pick style states, skips
lists.

`--strict-fixtures` still fails on values no backend renders (objects, other
list shapes). The CLI tests now check that:

- the four native backends accept a list fixture under strict mode;
- an object fixture warns by default and fails under strict mode, naming
  the slot.

### Fixed - list story fixtures reach the browser backends; `--strict-fixtures` (#15428)

`pipeline_slot_values` dropped every list-typed fixture with a warning. So
every list-driven component (ButtonGroup, Tabs, SegmentedControl, most of
Engram) previewed empty in every story, while the MosaicBook story check
passed.

**How lists travel now.** A list of text, or a list of lists of text, travels
as compact JSON in the existing `slot -> String` map, and each backend is
told what to do with it:

- **react, html, webcomponent:** rendered, via
  `mosmodel_compiler::fixtures::parse_list_fixture`.
- **paint:** skipped silently. It uses fixtures only to pick style states,
  so nothing is lost.
- **xaml, swiftui, qt, flutter:** dropped with a warning naming the backend,
  until they learn to render list fixtures.

Object values, and lists of anything else, are still dropped for every
backend.

**New `--strict-fixtures` flag.** It turns every such drop into exit 1. The
MosaicBook catalogue check now passes it, so a story can no longer pass on
content it never rendered.

**`--strict-style` works.** It was documented, and read by `main.rs`, but was
never registered in `code/specs/mosaic-compile.json`. Passing it therefore
failed with "Unknown flag '--strict-style'". Both strict flags are now
registered.

**Tests.** `tests/list_fixtures.rs` compiles SegmentedControl on react, html
and webcomponent with a list fixture under `--strict-fixtures`, and checks
that the escaped rows reach each project's fallback props. It also checks
that swiftui fails only under strict mode and names the slot and backend,
and that `--strict-style` is accepted. Mutation-checked: making the browser
path drop lists fails the first test.

### Fixed - load manifest palettes in standalone browser compilation

Standalone HTML, Web Component, and React compilation now loads the owning
package's manifest-declared token palette before composing styles. Palette
paths resolve from the manifest directory and use the package builder's
existing containment and backend-selection checks.

### Fixed - compose same-package references for browser backends

Standalone pipeline builds with `--package-manifest` now qualify and inline
bare sibling component references before HTML, Web Component, and React
emission. The browser emitters also consistently accept the compatibility
`Input` primitive used for multiline notes.

### Fixed - styles are optional in standalone pipeline mode

Standalone pipeline compilation now accepts `--interface` and `--layout`
without `--style`. The compiler supplies an empty local stylesheet while still
composing styles from referenced packages, matching Mosaic package discovery's
existing optional-`.msl` contract.

### Added - versioned package token palettes

Package mode accepts `--token-palette <JSON>`. Schema-v1 palettes provide
global token values plus optional per-backend overrides, and are applied to the
app package and all referenced Mosaic packages before native emission.

### Fixed - Flutter bootstrap analyzes as a complete project

Flutter project emission now writes Mosaic-owned analyzer configuration and a
package-name-correct widget smoke test. The documented `flutter create`
bootstrap preserves both files, and Linux acceptance runs whole-project
`flutter analyze` plus the generated permissive test rather than checking only
`lib/`.

### Added - all five native artifacts bundle their Rust engine

Package mode accepts `--runtime-library <target cdylib>`. Compose copies the
selected `.dylib`, `.so`, or `.dll` into platform resources; Flutter registers
it as a bundled Dart code asset; Qt copies it beside the native executable and
into the CMake install tree; SwiftUI copies its dylib into the SwiftPM resource
bundle; XAML copies the selected DLL beside the WinUI executable. Their standard
bindings resolve the packaged engine, and `--profile native-complete
--emit-project` rejects a Compose, Flutter, Qt, SwiftUI, or XAML build that omits
it.

### Fixed - Flutter project shells compile complete packages

Flutter package projects now place every exported widget in the generated
application's `lib/` source set instead of only the first mounted export. Linux
CI analyzes all 23 reusable toolkit components and builds a native Flutter
desktop application, so broken sibling Dart cannot hide behind Accordion.

### Fixed - Qt project shells compile complete packages

Qt package projects now place all 23 reusable toolkit exports in the generated
QML module. Linux CI compiles that complete module, including the accessible
native `BusyIndicator` Spinner, so broken sibling QML cannot hide behind the
first mounted component.

### Fixed - SwiftUI project shells compile complete packages

SwiftUI package projects now place every exported view in the SwiftPM
application target instead of only the first mounted export. macOS CI builds
the complete 23-component toolkit, including native SF Symbol icons,
`ProgressView` spinner semantics, and Accordion's indexed body projection.

### Fixed - Compose project shells compile complete packages

Compose package projects now place every exported component in Gradle's Kotlin
source set instead of only the first mounted export. CI compiles the complete
23-component toolkit project, including Accordion's indexed body projection,
so a type error in a sibling artifact cannot hide behind a successful entry
component build.

### Changed - Compose emits native icons and progress

The Compose backend now lowers dependency-free icon glyphs with native font
rendering, authored accessibility labels, and MSL styling. The toolkit's
semantic `spinner` glyph becomes an indeterminate `CircularProgressIndicator`,
so the complete 23-component toolkit package emits instead of stopping at
Spinner.

### Changed - Compose emits native dialogs

The Compose backend now lowers `HostDialog` to native `Dialog` or non-modal
`Popup` overlays, including controlled visibility, open/close dispatch,
interactive-dismiss policy, semantic titles, nested package content, and
default Material surface chrome. Toolkit `Modal` therefore compiles without
application-owned dialog wiring.

### Changed - Compose emits native links

The Compose backend now lowers `HostLink` to `LinkAnnotation.Url` for external
navigation and `LinkAnnotation.Clickable` for in-app routing. Package-authored
navigation can dispatch typed loop item/index payloads while retaining native
link semantics and platform URI opening without app-owned glue.

### Changed - strict native control properties are capability-checked

`mosaic-compile pkg --profile native-complete` now rejects authored tri-state
checkbox state on Compose, Flutter, and SwiftUI, plus authored radio grouping on
Compose, Flutter, Qt, and SwiftUI. The degradation report identifies the exact
package-expanded property path instead of allowing the emitter to ignore it.

### Changed - strict Qt shells require Rust

`mosaic-compile pkg --backend qt --emit-project --profile native-complete --runtime-library <target cdylib>`
now emits a runtime-required Qt application shell. It validates the standard
QObject binding and required MIL props before QML construction, maps runtime
props to generated QML names, and contains no optional-host event path.

### Changed - strict XAML shells require Rust

`mosaic-compile pkg --backend xaml --emit-project --profile native-complete --runtime-library <target dll>`
now emits a runtime-required WinUI application shell. It loads the standard
.NET binding before activation, validates required MIL props, routes events
through Rust, and contains no reflection-host or generated sample-value path.

### Changed - strict SwiftUI shells require Rust

`mosaic-compile pkg --backend swiftui --emit-project --profile native-complete`
now emits a runtime-required application shell. It loads the standard
Foundation/C binding synchronously, applies the initial Rust props, and contains
no reflection-host, event-print, or generated sample-value path.

### Changed - strict Flutter shells require Rust

`mosaic-compile pkg --backend flutter --emit-project --profile native-complete`
now emits a runtime-required application shell. It waits for the standard Rust
engine's first props envelope and contains no nullable-host, event-print, or
generated sample-value path for required props.

### Changed - strict Compose shells require Rust

`mosaic-compile pkg --backend compose --emit-project --profile native-complete`
now emits a runtime-required application shell. The strict shell waits for the
standard Rust engine's first props envelope and contains neither the legacy
reflection host nor generated sample values for required props.

### Added - package native-complete profile

`mosaic-compile pkg` now accepts `--profile permissive|native-complete`.
Permissive builds retain preview output and add a deterministic
`mosaic-degradations.json`; strict builds reject known degradations before
emitting application artifacts.

### Fixed - dependency styles in standalone pipeline mode

Standalone `--interface` / `--layout` / `--style` builds now use the same
package-composition API as `mosaic-compile pkg`. Qualified dependency layouts
and their MSL styles therefore reach every backend together; reusable package
components no longer render structurally correct but unstyled outside package
mode.

### Added - `--theme` selector for the `pkg` subcommand

`mosaic-compile pkg <ROOT> --backend <b> --output <dir> --theme <name>` selects
which style (`.msl`) each component compiles with — the style analogue of the
layout `--variant` flag. `--theme light` reads each component's
`<Component>.light.msl` (falling back to the bare `<Component>.msl`), so a
package's authored light stylesheets are emitted instead of ignored. Omitting
`--theme` keeps the prior theme-agnostic behaviour (implicit dark). Forwarded
into `mosaic_package_artifact_builder::BuildOptions.theme`.

### Added - warn on style parts that match no layout part (`--strict-style`)

After compiling the `.msl`, mosaic-compile now checks it against the resolved
layout's part map via `mosstyle_compiler::unmatched_parts` and prints a warning
for every style `part` whose name matches no exported part — with a
`did you mean` suggestion when a sub-path tail (`sheet/cell` → `cell`) is itself
an exported part. The mosstyle `validate` step is deliberately lenient about
sub-path names (it only checks the top-level segment), so a stale `sheet/cell`
that the emitter silently ignores used to compile clean and render unstyled —
that is how the VisiCalc light-theme grid lost its gridlines. The new `--strict-style`
flag escalates the warning into a hard error (exit 1) for CI that wants to fail
on stale stylesheets. Default behavior is unchanged (warning only, exit 0).

### Changed - shared package-reference resolver

Pipeline mode now uses `mosaic-package-resolver::LayoutPackageResolver` for
`pkg::P::C` layout inlining instead of carrying a private resolver copy inside
the CLI crate.

### Added — pipeline mode for HTML / WebComponent / SwiftUI / Qt / Flutter (VC2-html bonus)

Pre-existing: pipeline mode (`--interface --layout --style`) only
supported `--backend react` and `--backend xaml`. The other five
backends required the legacy single-file `.mosaic` mode.

This release wires every emit-crate's `pipeline::from_pipeline()`
into the CLI dispatch, so `mosaic-compile --backend html|
webcomponent|swiftui|qt|flutter` now works in pipeline mode:

```
mosaic-compile --backend html \
  --interface code/programs/mosaic/visicalc/FormulaBar.mil \
  --layout    code/programs/mosaic/visicalc/FormulaBar.desktop.mll \
  --style     code/programs/mosaic/visicalc/FormulaBar.dark.msl \
  -o FormulaBar.html
```

The `paint` backend stays single-file only — it's a raster pipeline
that bypasses the three-IR compile chain.

A new shared `emit_single_file()` helper unifies the
"write-and-log" code for every single-file backend (HTML / Webcomp /
SwiftUI / Qt / Flutter all produce one string per compile). XAML
still has its own arm because it emits a multi-file triple
(.xaml + .xaml.cs + .Event.cs) plus per-For RowVm side files.

This unblocks the VisiCalc Phase 2 visual-demo cycle — VC2-html
needs `mosaic-compile --backend html` to land before it can wire
its build.sh; VC2-flutter / VC2-qt / VC2-swiftui / VC2-webcomp
will exercise the same path.

### Added — `--variant` flag for multi-layout pipelines (UI30 / ML1)

New `--variant <name>` flag plus directory-mode resolution on
`--layout` implements the UI30 multi-layout spec:

- **File-path mode (unchanged):** `--layout path/to/Grid.desktop.mll`
  uses the file verbatim. Every existing build script keeps working
  byte-for-byte. Passing `--variant` in this mode logs a warning
  (the flag is ignored) but doesn't fail.
- **Directory mode (new):** `--layout path/to/src/ --variant touch`
  reads the `.mil`'s component declaration to learn the component
  name C, then resolves `path/to/src/C.touch.mll`. If that file
  doesn't exist, falls back to bare `path/to/src/C.mll` (the
  default variant). If neither exists, prints a clear "looked
  for: <list>" error and exits 1.
- **Default-variant semantics:** omitting `--variant` is equivalent
  to `--variant default`, which after the variant-file probe falls
  through directly to bare `<C>.mll`. The string `default` is
  reserved and cannot appear in a filename.

The implementation is a single new `resolve_layout_path()` helper
called once at the top of `run_pipeline()`. The rest of the
pipeline is unaware of variants — every downstream stage just sees
the resolved file path. This keeps the diff small and the
backwards-compatibility surface narrow.

Smoke verified end-to-end against the VisiCalc sources:
- `--layout code/programs/mosaic/visicalc/FormulaBar.desktop.mll` (file
  mode) and `--layout code/programs/mosaic/visicalc/ --variant desktop`
  (directory mode) produce **byte-identical** `.tsx` output.
- Fallback path: a tempdir with only `FormulaBar.mll` (no
  `.touch.mll`) compiles cleanly with `--variant touch`,
  matching the bare-default output exactly.
- Error path: a directory with neither `FormulaBar.touch.mll`
  nor `FormulaBar.mll` exits 1 with `looked for:
  FormulaBar.touch.mll, FormulaBar.mll`.

### Added — `pkg` subcommand (UI29 §4.3 / U29-R3)

`mosaic-compile pkg <PACKAGE_ROOT> --backend <name> --output <DIR>` compiles
every component in a Mosaic package to backend-specific source files via
the three-language pipeline (manifest → moslayout + mosmodel + mosstyle →
emitter). The implementation lives in the new
`mosaic-package-artifact-builder` crate; this CLI is a thin shell that
maps argv to a `BuildOptions` and prints the resulting artifact paths.

Wired package backends now match the package artifact builder: React (`.tsx`),
SwiftUI (`.swift`), Qt (`.qml`), XAML (`.xaml` + code-behind), WebComponent
(`.js`), HTML (`.html`), and Flutter (`.dart`). The package-scoped
`--emit-project` flag forwards to the builder so app packages can emit runnable
project shells, including XAML/WinUI output, from the normal CLI path.

The root-level `--backend` flag is now `required: false` at the spec
level so the new subcommand can declare its own scoped `--backend`. The
root-mode runtime check still enforces presence, so existing
`mosaic-compile --backend X SOURCE.mosaic` invocations are unchanged.

### Added — three-file pipeline mode (UI23 / UI24)

The CLI now supports two mutually exclusive modes:

- **Legacy single-file mode** (unchanged): `mosaic-compile --backend X SOURCE.mosaic`
- **Pipeline mode** (new): `mosaic-compile --backend react --interface I.mil --layout L.mll --style S.msl`

In pipeline mode the CLI runs `mosmodel-compiler`, `moslayout-compiler`,
and `mosstyle-compiler` in sequence (passing the descriptor JSON and part
map JSON between them for cross-IR validation), then invokes
`mosaic_emit_react::pipeline::from_pipeline` to produce a `.tsx` file with
the UI24 Flux dispatch shape.

Currently only `--backend react` is wired in pipeline mode. The other
backends (`webcomponent`, `html`, `paint`) continue to work in legacy
mode and will gain pipeline support in follow-up PRs.

New flags:
- `--interface PATH` — `.mil` mosmodel interface file
- `--layout PATH` — `.mll` moslayout file
- `--style PATH` — `.msl` mosstyle file

The positional `SOURCE` argument is now optional (legacy mode); the CLI
rejects invocations that mix it with the pipeline flags.

Added a dependency on `mosmodel-compiler`, `moslayout-compiler`, and
`mosstyle-compiler`.

## 0.1.0 — 2026-05-11

Initial release.

- Implement `mosaic-compile` CLI binary.
- Reads `.mosaic` source files via `mosaic-analyzer`.
- Drives compilation via `MosaicVM`.
- `--backend webcomponent` → emits a Custom Element JS file via
  `mosaic-emit-webcomponent`.
- `--backend html` → emits a static HTML snapshot via `mosaic-emit-html`.
- `--backend react` → emits a React JSX functional component via
  `mosaic-emit-react`.
- `--backend paint` → emits a raster PNG image via `mosaic-emit-paint`.
  This backend bypasses `MosaicVM` and calls `mosaic-emit-paint::render_png_with_defaults`
  directly; it produces binary output written with `write_bytes_or_die`.
- `--fixtures <path>` — load a JSON fixture file for slot value resolution
  (used by the `html` backend).
- `--css <path>` — load a CSS file to inline in the HTML output
  (used by the `html` backend).
- `--output <path>` / `-o` — override the default output file path.
  Default: `<ComponentName>.js`, `.html`, `.jsx`, or `.png` depending on backend.
- `--help` / `-h` — print usage information.
- `--version` / `-V` — print the version string.
- All file I/O errors are reported to stderr with a clear message.
