---
category: Repo policy / workflow reminders
---

# Inspect every target before applying a multi-file patch

A multi-file implementation patch inspected the Rust insertion point but
guessed the README's existing line wrap, so exact verification rejected the
entire patch. Before one patch touches several files, inspect each target's
current context; otherwise split the edits so one stale context cannot block
all of them.

Do not leave an unused trailing hunk in a metadata/spec edit. An unverified
anchor in a second file rejected an otherwise valid minimum-version update;
the tool applied none of it. Read back the intended fields before retrying,
then split the edit or use a narrowly asserted replacement over known files.
