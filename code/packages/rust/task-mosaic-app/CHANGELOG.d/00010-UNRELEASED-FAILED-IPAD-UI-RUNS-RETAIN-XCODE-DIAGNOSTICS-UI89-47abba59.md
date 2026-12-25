## [Unreleased] — failed iPad UI runs retain Xcode diagnostics (UI89 §4.3)

- CI now gives Trestle's iPad XCUITest a result bundle path and uploads that
  bundle with its test log after a failed macOS SwiftUI gate. The upload is
  failure-only, scoped to those two paths, and retained for seven days. The
  existing exact-one-test-pass assertion is unchanged. Xcode result bundles
  retain standard failure evidence and any hierarchy or screenshot attachments
  Xcode emits; those attachments are not guaranteed. No app or assertion
  behavior changed.

