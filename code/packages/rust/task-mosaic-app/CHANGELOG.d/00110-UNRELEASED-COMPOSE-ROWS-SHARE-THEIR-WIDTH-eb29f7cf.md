## [Unreleased] — Compose rows share their width

- No code change here. On Compose, a control's `width: 100%` in a Row is now
  its share of the Row (`mosaic-emit-compose`). In the renders, the sidebar's
  project buttons span the sidebar, *New project* takes what `+` leaves, and
  a task row's name takes the row's slack, as on the web. `TaskAppUiTest`
  still passes.

