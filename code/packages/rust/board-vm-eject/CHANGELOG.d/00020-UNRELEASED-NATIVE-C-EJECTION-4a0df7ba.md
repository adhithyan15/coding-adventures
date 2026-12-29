## Unreleased — Native C ejection

- Add `native_c::eject_native_c`, which admits a validated BVM1 module by forward abstract interpretation over its basic blocks and emits one C function. Stack slots and locals become `uint32_t` variables, jumps become `goto`, and GPIO handles become their constant pins, so the C compiler register-allocates the program. Admission proves the VM could not fault on types, stack depth or handle use on any path; anything else is refused with an offset and reason and writes nothing.
- Add `write_native_header`, the hook ABI (`bvm_hook_gpio_*`, `bvm_hook_sleep_ms`, `bvm_hook_now_ms`) shared by ejected code and the VM's firmware HAL so both deployments drive hardware through the same functions.
