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

