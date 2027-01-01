## Unreleased: opt in to the fast form for untimed live runs

- Attach a single cache to a live device and translate a validated upload
  before publishing it. Borrowed program bytes remain in their original
  store and a refused translation still permits stack execution.
- Select the fast form only for eligible untimed foreground runs. The
  normal wire responses, background scheduling and release rules still apply.
- Expose an optional cycle count for translation and image checking.
