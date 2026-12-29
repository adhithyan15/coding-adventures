### Changed (BVM22a step 3.1c)

- `BoardHal::capabilities()` is now the required `const FEATURES`. `run_module` and `run_module_slice` validate against it; `run_admitted_module_slice` lost `admitted_for` and never validates.
