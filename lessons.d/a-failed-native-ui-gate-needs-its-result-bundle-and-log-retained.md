---
category: CI & GitHub Actions
---

# A failed native UI gate needs its result bundle and log retained together

The Trestle iPad XCUITest failed after Add because its task-name query did not
appear within ten seconds. The retained job log did not include an Xcode result
bundle, so the failure could not distinguish an Add/state problem from a row
accessibility mismatch. Give the native test a fixed result-bundle path and
upload that bundle with its log only when the macOS test step fails. Keep the
existing pass-count assertion: a saved diagnostic must not turn a failed UI
acceptance into a pass. Xcode may attach hierarchy or screenshot evidence, but
the presence of those attachments is not guaranteed.
