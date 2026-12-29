## Unreleased — deploy build from a clean checkout (#24154)

- **Fixed:** the Pages deploy workflow now builds
  `@coding-adventures/analog-waveform` before compiling the app. That package is
  imported through its untracked `dist/`, so `tsc` failed with "Cannot find
  module" on a clean checkout. The other local `file:` packages are consumed
  from `src/` and need no build.
