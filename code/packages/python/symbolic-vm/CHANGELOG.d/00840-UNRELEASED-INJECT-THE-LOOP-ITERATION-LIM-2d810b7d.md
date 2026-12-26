## [Unreleased] - Inject the loop iteration limit

- `StrictBackend`, `SymbolicBackend` and `build_handler_table` take `max_loop_iterations`. It can only lower `MAX_LOOP_ITERATIONS`; `<= 0`, a bool or a non-int raises `ValueError`.
- **Behaviour change:** reassigning `symbolic_vm.handlers.MAX_LOOP_ITERATIONS` after a backend is built no longer changes its limit, and the constant is no longer documented as a knob (CI-S16, #22857).

