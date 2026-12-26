## 2026-10-19 (A TextArea commits on Ctrl/Cmd+Enter)

- A multiline `HostInput` or `Input` with `onCommit` gets
  `Keys.onPressed: function(event) { ... }` on its `TextArea`: Return or
  keypad Enter with `ControlModifier | MetaModifier` raises the commit signal
  (with `text` when it declares a parameter) and accepts the event, so the
  chord adds no line break (UI25 §4). Qt swaps the two modifiers on macOS, so
  one test means Ctrl+Enter there and Cmd+Enter on a Mac. Single-line fields
  keep `onAccepted`.

