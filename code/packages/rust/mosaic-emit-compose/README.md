# mosaic-emit-compose

Jetpack Compose / Compose Multiplatform backend for the Mosaic
three-language pipeline.

## What it does

Consumes the three-file IR produced by `mosmodel-compiler`,
`moslayout-compiler`, and `mosstyle-compiler` and emits a single
`.kt` source file containing:

1. A `sealed class <Component>Event` with one `data object` per
   parameterless emit and one `data class` per emit with a payload. Each event
   exposes `mosaicName`, `mosaicPayload`, and `mosaicEnvelope` so hosts can
   forward the same target-neutral event map as the other Mosaic backends.
2. A `@Composable fun <Component>(...)` function whose parameters
   mirror the component's slots plus a trailing
   `dispatch: (<Component>Event) -> Unit` closure
3. The composable body walks the moslayout tree, emitting one
   Composable call per node

Mosaic conditions have value truthiness rather than Kotlin's strict Boolean
typing. Generated files include a private `_mosaicTruthy` conversion for
conditionals, state styles, native control flags, and read-only/disabled state.
Native text inputs dispatch either parameterless commit events or a declared
single payload containing the current controlled value.

The generated project shell targets **Compose Desktop/JVM** on macOS, Linux,
and Windows. That is also the target of Mosaic's standard JNA Rust runtime
binding and the backend's native-complete CI gate. Most emitted primitives use
common Compose APIs and can be reused in Android/iOS/Web source sets, but UI35
drag payload transport is deliberately desktop-specific (`AWT Transferable`).
Other Compose targets need their platform transfer adapter before the exact
generated file can be shared unchanged; the emitter does not pretend that
adapter exists.

## Integration

Wired into `mosaic-compile` as `--backend compose`.  Run:

```
mosaic-compile --backend compose \
  --interface  Component.mil \
  --layout     Component.desktop.mll \
  --style      Component.dark.msl \
  -o           Component.kt
```

Drop the resulting `.kt` into a project that already has
`androidx.compose.runtime.Composable` on its classpath — Jetpack
Compose for Android, Compose for Desktop, or Compose Multiplatform.
Generated `HostTooltip` output requires Compose Foundation 1.11 or newer so it
can use the common `BasicTooltipBox` API on every Compose target.
The runtime layer (`mosaic-flux-compose`) is a separate package and
not required for the codegen output; it's only needed if the host
wants the strict-Flux store/dispatcher contract.

## Primitive coverage in v0.1.0

| mosmodel tag | Compose lowering                          |
|--------------|-------------------------------------------|
| Box          | `Box { ... }`                             |
| Stack        | `Box { ... }` (Compose's `Box` already layers children; static `position`/`top`/`left` on a child aren't lowered to `Modifier.offset` yet — see the code comment at the match arm) |
| Row          | `Row { ... }`; a child's `width: N%` is its share, `weight(N/100f)` (`flex-wrap` → `FlowRow`, whose children take a floored `_mosaicFillFraction(N/100f)`) |
| Column       | `Column { ... }`                          |
| Text         | `Text(text = ...)`; with its part's `color` / `font-size` / `font-weight` / monospace (or a container's, threaded down): `Text(..., color = ..., fontSize = ...)`; its part's box (padding, background, corners, size, border) is its modifier chain; its part's `text-align` adds `textAlign = TextAlign.*` (and, outside a Row, `fillMaxWidth()` for `center`/`end` when the part sets no width) |
| Icon         | native font glyph / progress indicator    |
| Spacer       | `Spacer(modifier = Modifier.weight(1f))`  |
| HostInput    | `BasicTextField(value, onValueChange...)`; `multiline: true` adds `singleLine = false, minLines = 8` and keeps the IME newline key (no `onDone` commit), committing on a hardware Ctrl/Cmd+Enter via `onPreviewKeyEvent`; `width: 100%` outside a Row adds `Modifier.fillMaxWidth()`, and in a Row a percentage width adds `Modifier.weight(N/100f)` (also HostButton) |
| Input        | multiline-capable `BasicTextField`        |
| HostButton   | `Button(onClick) { Text(label) }`         |
| HostSlider   | native adjustable `Slider`                |
| HostLink     | native annotated text link                |
| HostScroll   | a vertical or two-axis viewport fills the available size; a horizontal-only viewport fills the available width while retaining its intrinsic height, so it cannot consume later `Column` siblings' vertical budget |
| HostDialog   | native `Dialog` / non-modal `Popup`       |
| HostDraggable / HostDropTarget | native Compose Desktop drag/drop plus keyboard and accessibility controller |

The emitter also lowers `For`, `If`/`Else`, table structure with native
collection/header/cell accessibility semantics for the canonical dynamic Grid
shape, buttons, checkbox and radio controls, number inputs, sliders, links, accessible
dialog and tooltip overlays, and native Compose Desktop drag/drop. Unsupported
primitives still return a clear `UnknownPrimitive` error instead of silently
disappearing.

## Refusing another component's layout

The layout's component name must be exactly the interface's. A `layout Other`
paired with `component Card` emits nothing and returns
`PipelineEmitError::ComponentNameMismatch` (UI23 §6 rule L2), before any other
check:

```text
component name mismatch: mosmodel says 'Card', moslayout says 'Other'
```

Every backend does this; `mosaic-compile/tests/emitter_name_mismatch.rs` holds
them all to it.

## Style handling

MSL part styles lower into native `Modifier` chains and inherited Compose text
styles, including state-dependent backgrounds, borders, dimensions, spacing,
alignment, colors, fonts, and test tags. Hosts can still wrap the result in
their own `MaterialTheme` for platform-level theming. Direct `Row` children are
intrinsically measured by default; `flex-grow` and `width: 100%` lower to a
scoped `Modifier.weight(...)`, so one flexible child cannot push later controls
beyond the native viewport.

When a `.mil` slot uses `one-of`, a matching `.msl` state is activated by that
slot's composable parameter. Enum axes layer in `.mil` declaration order, then
`state-when-*` structural and interaction predicates apply on top. The same
ordering is used for generic nodes and specialized host controls.

## Tests

`cargo test -p mosaic-emit-compose` runs focused emitter tests. The
package-expanded TaskApp is also exercised as a real Compose Desktop project:
strict zero-degradation analysis, Kotlin compilation, and native Linux
distribution packaging with its selected Rust engine. The standard binding is
then exercised against that packaged engine without a global-library fallback.
