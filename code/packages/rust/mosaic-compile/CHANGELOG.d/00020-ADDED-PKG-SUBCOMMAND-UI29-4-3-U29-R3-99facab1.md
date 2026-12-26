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

