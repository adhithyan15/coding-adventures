## Unreleased — compiled handlers borrow the host streams and globals

`JitHandler` now receives a `CompiledContext` (the VM's `HostIo` and globals); `register_compiled_handler` registers one and `register_jit_handler` keeps its old signature. `VMCore::run_compiled` runs a compiled entry point with `execute`'s start and end of run. `HostIo::read_byte` / `write_byte` are public.
