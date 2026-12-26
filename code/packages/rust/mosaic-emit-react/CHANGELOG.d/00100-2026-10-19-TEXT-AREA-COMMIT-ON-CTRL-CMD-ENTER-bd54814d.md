## 2026-10-19 (Text-area commit on Ctrl/Cmd+Enter)

- **A `<textarea>` commits on Ctrl+Enter or Cmd+Enter (UI25 §4).** `HostInput` and the legacy `Input` share `commit_key_branch`: a multiline field's `onKeyDown` checks `e.key === "Enter" && (e.ctrlKey || e.metaKey)` and calls `preventDefault()`; a single-line field keeps bare Enter. A text-payload commit carries `e.currentTarget.value`, as the single-line one does.
- **Fixed: the legacy multiline `Input` committed on every line break.** It kept its bare-Enter branch on a `<textarea>`, so each Enter both inserted a newline and dispatched `onCommit`.

