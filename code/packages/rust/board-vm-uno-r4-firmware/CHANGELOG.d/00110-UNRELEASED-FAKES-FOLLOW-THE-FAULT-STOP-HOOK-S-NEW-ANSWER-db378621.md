## Unreleased — fakes follow the fault-stop hook's new answer

- The test HALs' `fault_stop` returns `true` (every release succeeded), to
  match `BoardHal::fault_stop -> bool`.
