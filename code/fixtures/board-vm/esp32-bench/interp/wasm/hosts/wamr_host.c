/*
 * BVM21: run a WebAssembly workload under WAMR (wasm-micro-runtime), as one
 * bench trial.
 *
 * The bench_workload.c of a hosted build, like hosts/wasm3_host.c: the bench
 * core calls bench_workload() once per trial; this runs the module's
 * exported "workload" with WAMR's classic or fast interpreter (which one is
 * fixed when WAMR is compiled: WASM_ENABLE_FAST_INTERP in
 * bvm_wasm_config.h). The module's five imports (workloads/bvm_imports.h)
 * are registered as WAMR native functions of module "bvm" and call the
 * BVM20 hooks, so every effect is recorded by core/bench_core.c.
 *
 *   trial n:   bench core ── bench_workload() ── wasm_runtime_call_wasm
 *                                                  │ WAMR interprets
 *                                                  ▼
 *              bench core ◄── bvm_hook_gpio_write ◄── host_gpio_write
 *
 * WAMR is set up as its own ESP-IDF example sets it up
 * (product-mini/platforms/esp-idf/main/main.c): the runtime allocates with
 * the platform's os_malloc. The module is loaded and instantiated the first
 * time a trial runs, before that trial's first effect (see wasm3_host.c for
 * why that is outside every number the comparison reports). The instance
 * gets a 1 KiB wasm operand stack and no host-managed heap: the workloads
 * keep everything in locals and have no linear memory.
 *
 * Results map as for the other contenders: no result → halted, unit; one
 * i32 → halted, u32; an exception (a refused effect, an argument out of
 * range, a failed load) → faulted.
 */
#include <stdbool.h>
#include <stdint.h>
#include <string.h>

#include "bvm_native.h"
#include "bvm_wasm_config.h" /* WAMR's configuration for this board */
#include "wasm_export.h"
#include "bvm_wasm_module.h" /* bvm_wasm_module[] (writable), bvm_wasm_module_len */

#ifndef BVM_WAMR_STACK_BYTES
#define BVM_WAMR_STACK_BYTES 1024u
#endif

/* WAMR's platform allocator (core/shared/platform/include/platform_api_vmcore.h). */
void *os_malloc(unsigned size);
void *os_realloc(void *ptr, unsigned size);
void os_free(void *ptr);

static wasm_module_t module;
static wasm_module_inst_t instance;
static wasm_exec_env_t exec_env;
static wasm_function_inst_t workload;
static uint32_t result_count;
static int load_state; /* 0 not tried, 1 loaded, -1 failed (stays failed) */

static const char refused[] = "bvm effect refused";

static int in_range(int32_t value, int32_t max) { return value >= 0 && value <= max; }

/* Stop the program: WAMR checks for an exception when a native returns. */
static void trap(wasm_exec_env_t env) {
  wasm_runtime_set_exception(wasm_runtime_get_module_inst(env), refused);
}

/* ----- The five imports ---------------------------------------------------- */

static void host_gpio_open(wasm_exec_env_t env, int32_t pin, int32_t mode) {
  if (!in_range(pin, 0xFFFF) || !in_range(mode, 0xFF) ||
      bvm_hook_gpio_open((uint16_t)pin, (uint8_t)mode) < 0)
    trap(env);
}

/* Any non-zero level drives the pin high, as C's truth does. */
static void host_gpio_write(wasm_exec_env_t env, int32_t pin, int32_t level) {
  if (!in_range(pin, 0xFFFF) || bvm_hook_gpio_write((uint16_t)pin, level != 0) < 0) trap(env);
}

static int32_t host_gpio_read(wasm_exec_env_t env, int32_t pin) {
  if (!in_range(pin, 0xFFFF)) {
    trap(env);
    return 0;
  }
  int32_t level = bvm_hook_gpio_read((uint16_t)pin);
  if (level < 0) {
    trap(env);
    return 0;
  }
  return level != 0;
}

static void host_gpio_close(wasm_exec_env_t env, int32_t pin) {
  if (!in_range(pin, 0xFFFF) || bvm_hook_gpio_close((uint16_t)pin) < 0) trap(env);
}

static void host_sleep_ms(wasm_exec_env_t env, int32_t ms) {
  if (!in_range(ms, 0xFFFF) || bvm_hook_sleep_ms((uint16_t)ms) < 0) trap(env);
}

/* WAMR keeps a pointer to this table and sorts it in place. */
static NativeSymbol natives[] = {
    {"gpio_open", (void *)host_gpio_open, "(ii)", 0},
    {"gpio_write", (void *)host_gpio_write, "(ii)", 0},
    {"gpio_read", (void *)host_gpio_read, "(i)i", 0},
    {"gpio_close", (void *)host_gpio_close, "(i)", 0},
    {"sleep_ms", (void *)host_sleep_ms, "(i)", 0},
};

/* Initialise WAMR, load and instantiate the module, find "workload". */
static int load(void) {
  static char error[128];
  RuntimeInitArgs init;
  memset(&init, 0, sizeof init);
  init.mem_alloc_type = Alloc_With_Allocator;
  init.mem_alloc_option.allocator.malloc_func = (void *)os_malloc;
  init.mem_alloc_option.allocator.realloc_func = (void *)os_realloc;
  init.mem_alloc_option.allocator.free_func = (void *)os_free;
  init.native_module_name = "bvm";
  init.native_symbols = natives;
  init.n_native_symbols = sizeof natives / sizeof natives[0];
  if (!wasm_runtime_full_init(&init)) return 0;
  module = wasm_runtime_load(bvm_wasm_module, bvm_wasm_module_len, error, sizeof error);
  if (!module) return 0;
  instance = wasm_runtime_instantiate(module, BVM_WAMR_STACK_BYTES, 0, error, sizeof error);
  if (!instance) return 0;
  workload = wasm_runtime_lookup_function(instance, "workload");
  if (!workload) return 0;
  /* A workload takes no arguments and returns nothing or one i32. */
  if (wasm_func_get_param_count(workload, instance) != 0) return 0;
  result_count = wasm_func_get_result_count(workload, instance);
  if (result_count > 1) return 0;
  if (result_count == 1) {
    wasm_valkind_t kind;
    wasm_func_get_result_types(workload, instance, &kind);
    if (kind != WASM_I32) return 0;
  }
  exec_env = wasm_runtime_create_exec_env(instance, BVM_WAMR_STACK_BYTES);
  return exec_env != 0;
}

bvm_native_result_t bench_workload(void) {
  bvm_native_result_t result = {BVM_NATIVE_FAULTED, BVM_NATIVE_UNIT, 0u};
  if (load_state == 0) load_state = load() ? 1 : -1;
  if (load_state < 0) return result;
  uint32_t argv[1] = {0};
  if (!wasm_runtime_call_wasm(exec_env, workload, 0, argv)) {
    /* Leave no exception behind for the next trial. */
    wasm_runtime_clear_exception(instance);
    return result;
  }
  if (result_count == 1) {
    result.kind = BVM_NATIVE_U32;
    result.value = argv[0];
  }
  result.status = BVM_NATIVE_HALTED;
  return result;
}
