## Unreleased — Faulting HAL tests

- `tests/faulting_hal.rs`: sweep of every HAL method, call number and error over real programs (fail closed, trace prefix, full handle release, identical recovery), instruction budgets, stack and handle limits, and random bytecode with random faults. No source change.
