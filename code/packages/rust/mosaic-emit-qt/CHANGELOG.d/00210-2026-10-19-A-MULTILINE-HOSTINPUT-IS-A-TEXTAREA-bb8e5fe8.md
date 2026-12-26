## 2026-10-19 (A multiline HostInput is a TextArea)

- `HostInput ( multiline : true )` lowers to Qt Quick Controls' `TextArea`, as
  the legacy multiline `Input` does; the HostInput path passed a hard-wired
  single-line flag (#15930). `tree_needs_controls_import` now asks the same
  question for both primitives, so a multiline HostInput without a placeholder
  still imports `QtQuick.Controls` — without it QML refuses to load the file.

