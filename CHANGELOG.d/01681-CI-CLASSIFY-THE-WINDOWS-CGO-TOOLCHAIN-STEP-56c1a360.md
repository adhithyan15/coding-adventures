### CI: classify the Windows cgo toolchain check as a per-row step

- Fix `Repo-wide metadata contracts`, red on main since two changes that each
  passed CI on their own were merged. #22511 added the Windows build step
  "Verify the Windows C toolchain for cgo". #22494 then added
  `test_every_windows_step_is_classified`, which requires every Windows build
  step to be listed as one-off or per-row, without that step. The step's
  condition is plain `runner.os == 'Windows'`: it prepares and checks the
  runner's C toolchain, so every shard runs it. It now sits in
  `PER_ROW_WINDOWS_STEPS` in `code/scripts/tests/test_vos_core_windows_ci.py`.
