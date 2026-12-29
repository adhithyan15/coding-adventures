## Unreleased — the abandon's forgetting is tested in full

- Two surviving mutations from the soundness re-check are killed.
  `fault_stop_and_abandon_reports_sockets_and_forgets_pins` now also fails
  the PWM, DAC and matrix releases (the unit fake's releases take
  `close_failures` like its closes), so the records are still there when
  the abandon runs and must be cleared by it.
- New `a_failed_release_after_an_abandon_bumps_generations_again`: the
  abandon clears the flag that limits a pending episode to one generation
  bump, so a handle opened after the reset goes stale when a later release
  fails. No code change: the abandon already cleared both; nothing tested it.
