## [Unreleased] - Inject the register file

- `run_neural_bytecode_training_step` takes `register_file` (default `dict`), called only after all input has been validated.
- The interpreter arithmetic is now the private `_interpret_training`; public behaviour is unchanged.
- Tests no longer replace `_write_finite` or `_nn58_instruction_template` (CI-S16, #22857).
- CWE-20: `prediction` and `loss` read back from the register file must be finite floats, else `ArithmeticError`.

