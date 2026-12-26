## Unreleased — the generic JIT compiles the host byte ops

`GenericCirJit` lowers `host_read_byte` / `host_write_byte` through vm-core's injected capabilities with vm-core's behaviour, and `OP_SUPPORT` declares them `Lowered`. It also compiles `and_*` and integer / `bool` `global_load` / `global_store`, which the core I/O prelude uses. New `Backend::run_with_context`. `global_store` is no longer treated as pure.
