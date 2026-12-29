## Unreleased — Resume an already validated module

- New `Runtime::run_admitted_module_slice` runs a slice of a module the caller has already validated, so a long background run pays for validation once rather than once per slice.
- The caller passes the HAL capabilities the module was validated against. If the HAL reports different ones, the module is validated again. The caller vouches that the bytes are unchanged; the interpreter still checks every instruction.
- `run_module` and `run_module_slice` still validate on every call.
