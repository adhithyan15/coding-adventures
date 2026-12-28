## Unreleased — Advertised-capability admission

- Security: a program is now refused unless every capability id it calls is both advertised as bytecode-callable by the `DeviceDescriptor` and supported by the HAL. Previously only the HAL was consulted, so an unadvertised capability could be run. Checked at `PROGRAM_END`, `STORE_PROGRAM`, `RUN` and each background slice, before any HAL call (BVM03, "Callable capabilities and admission").
- The refusal keeps error code `InvalidBytecode` (0x0201); its message is now `capability not callable on this board` and `bytecode_offset` names the call.
- `tests/admission.rs` covers the intersection, an empty descriptor, recovery after refusal, and the store and run paths.
