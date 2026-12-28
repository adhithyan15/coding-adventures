### Fixed - a broken stories file is shown, not hidden (#16928)

`/api/stories` always returned a component's `storiesError` (invalid JSON,
a fixture the interface rejects), but the browser shell never read it, so a
broken stories file simply vanished. The sidebar now marks the component
with a ⚠️ badge (UI19 §6.2), with the reason in its tooltip and in a line
below the title. Both are set with `textContent`, because the reason can
quote file contents. Checked in Chromium against a copy of
`mosaic-pkg-card` whose stories file was made invalid.

