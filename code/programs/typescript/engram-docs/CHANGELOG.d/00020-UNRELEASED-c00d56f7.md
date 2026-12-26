## Unreleased

### Fixed

- **Download section pointed at nothing specific.** It described a `.dmg`,
  a universal macOS build, an NSIS installer and an `Engram-*.AppImage` that no
  current release ships, and linked only to a filtered releases search. Each
  platform card now links the exact `engram-v0.4.0` asset
  (`engram-desktop-<platform>-v0.4.0.<ext>`), states that the builds are
  unsigned, and says there are no checksum files. The tag is a constant in
  `Download.tsx` and must be bumped by hand on a new Engram release; do not
  switch to `releases/latest/download`, which in this multi-product repository
  resolves to whichever product published last.

