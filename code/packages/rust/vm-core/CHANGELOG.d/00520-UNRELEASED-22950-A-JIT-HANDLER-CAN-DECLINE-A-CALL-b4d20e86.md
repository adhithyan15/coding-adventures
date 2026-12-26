## Unreleased — #22950 — a JIT handler can decline a call

- Breaking: `JitHandler` is now
  `Fn(&JitCall) -> Result<Option<Value>, VMError>`. `Ok(None)` interprets the
  call. `JitCall` carries the arguments, the executing module's callee, and the
  VM's mode and limits.
- Fix: before a handler is consulted, `call` requires the module to define the
  callee and applies the frame limit and the register checks an interpreted
  call makes.
- Fix: a handler's result is not written over the destination of a callee that
  returns only by `ret_void`, as when interpreted.
- Fix: `register_opcode` removes every JIT handler.
- `dispatch::STANDARD_OPCODES` lists the ops of the standard table.
