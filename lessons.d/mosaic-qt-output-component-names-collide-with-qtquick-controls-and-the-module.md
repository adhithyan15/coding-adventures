---
category: Mosaic compiler pipeline
---

# Mosaic Qt output — component names collide with `QtQuick.Controls`, and the module type wins

- **`Button.mil` emits `Button.qml`, whose type name collides with `QtQuick.Controls.Button` — and with both in scope the imported module wins, not the same-directory file.** Verified on Qt 6.8.1: a consumer writing `import QtQuick.Controls; import "."` then a bare `Button { variant: "primary" }` gets the *platform* button and fails with `Cannot assign to non-existent property "variant"`. If it only sets properties the two types share, the wrong component renders with no error at all. Same collision for `CheckBox`, `RadioButton`, `TextField`, `Popup`. **Fix for consumers**: always use a namespaced directory import — `import "." as Mosaic; Mosaic.Button { … }`. **Do not "fix" it by renaming the emitted type** (`MosaicButton`): the MIL component name is the cross-backend contract that React/SwiftUI/Compose/Flutter/XAML all emit verbatim, so a Qt-only rename breaks that correspondence and every existing consumer. The structural fix is emitting a `qmldir` so the package becomes a real QML module. **Bonus consequence of the same precedence rule**: it is what keeps the emitter's own output working — `Button.qml` contains a `Button { … }` element intended as `QtQuick.Controls.Button`, and it resolves outward rather than recursing into itself.
