- **A multiline `HostInput` is a `<textarea>` (#15930).** `multiline: true` was read only on the legacy `Input`, so the kernel `HostInput` became a one-line `<input>`. Both now share the text-area lowering. In either, a multiline field has no Enter-to-`onCommit` branch in its `onkeydown`: Enter is a line break there on every backend (UI29 §2.1). Escape still cancels.

