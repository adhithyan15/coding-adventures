/*
 * BVM21: the effects a WebAssembly workload can ask the board for.
 *
 * A workload is compiled once, for a freestanding wasm32 target (no WASI,
 * no C library), into a module whose only imports are these five
 * functions, all in the import module "bvm". Each board's runtime binds
 * them to the BVM20 hooks (bvm_native.h), so a wasm effect is timed by the
 * same code as a Board VM, MicroPython or Espruino effect.
 *
 *   | Import          | Hook it calls          | If the hook refuses  |
 *   |-----------------|------------------------|----------------------|
 *   | bvm.gpio_open   | bvm_hook_gpio_open     | the call traps       |
 *   | bvm.gpio_write  | bvm_hook_gpio_write    | the call traps       |
 *   | bvm.gpio_read   | bvm_hook_gpio_read     | the call traps       |
 *   | bvm.gpio_close  | bvm_hook_gpio_close    | the call traps       |
 *   | bvm.sleep_ms    | bvm_hook_sleep_ms      | the call traps       |
 *
 * A refusal traps, as MicroPython's bvmbench raises OSError and Espruino's
 * throws: the interpreter contenders all stop the program at a failed
 * effect, so the workloads below, like theirs, do not test return codes.
 * A trap ends the trial as "faulted", which the oracle never accepts.
 *
 * Arguments outside a hook's range (a pin above 65535, a level that is not
 * 0 or 1 after the runtime's truthiness test, a delay above 65535 ms) also
 * trap; the runtime checks them before calling the hook.
 */
#ifndef BVM_IMPORTS_H
#define BVM_IMPORTS_H

#define BVM_IMPORT(name) __attribute__((import_module("bvm"), import_name(name)))
#define BVM_EXPORT(name) __attribute__((export_name(name)))

BVM_IMPORT("gpio_open") void gpio_open(int pin, int mode);
BVM_IMPORT("gpio_write") void gpio_write(int pin, int level);
BVM_IMPORT("gpio_read") int gpio_read(int pin);
BVM_IMPORT("gpio_close") void gpio_close(int pin);
BVM_IMPORT("sleep_ms") void sleep_ms(int ms);

#endif
