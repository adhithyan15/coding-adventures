/*
 * BVM21: run a WebAssembly workload under wasm3, as one bench trial.
 *
 * This file is the bench_workload.c of a hosted build (build.sh <board>
 * hosted, staged by build_wasm.sh). The bench core calls bench_workload()
 * once per trial, exactly as it calls the ejected C in a BVM20 native build;
 * here that function runs the module's exported "workload" under the wasm3
 * interpreter. The module's five imports (workloads/bvm_imports.h) are bound
 * to the BVM20 hooks, so every effect is recorded by the same code
 * (core/bench_core.c) that records a Board VM effect.
 *
 *   trial n:   bench core ── bench_workload() ── m3_CallV(workload)
 *                                                  │ wasm3 interprets
 *                                                  ▼
 *              bench core ◄── bvm_hook_gpio_write ◄── host_gpio_write
 *              (cycle counter in, effect, cycle counter out)
 *
 * The module is loaded the first time a trial runs: parsed, linked and its
 * exported function compiled to wasm3's threaded code. All of that happens
 * before the trial's first effect, so it is in that trial's "call" cycles
 * but in none of the gaps between effects or the effect region, which are
 * what the comparison reports. (The cores have no hook to run code before
 * the first trial, and the Pico's runtime does not run C constructors.)
 *
 * The result maps to the trace header the host checks, as MicroPython's and
 * Espruino's do: no result → halted, unit; one i32 result → halted, u32; a
 * trap (a refused effect, an argument out of range) or a load failure →
 * faulted, which the oracle never accepts.
 *
 * Every function is written out instead of with wasm3's m3ApiRawFunction
 * macro, so the Pico can compile this file with the bench's -Wall -Wextra
 * -Werror: the macro's signature has parameters these functions do not use.
 *
 * Trusted, fixed modules only. This glue runs the three workload modules
 * build_wasm.sh compiled from this repository and wasm_module.py checked;
 * it is not a sandbox and must not be reused to run untrusted WebAssembly.
 * In particular, wasm3's embedded configuration on all three boards has no
 * native-stack limit (d_m3MaxNativeStack 0, wasm3's own default for these
 * platforms), so a module that recursed deeply could overrun the C stack
 * unchecked; the Uno R4's after-run stack report is how this harness would
 * see it, not a guard.
 */
#include <stdint.h>

#include <stddef.h>

#include "bench_port.h"
#include "bench_result.h"
#include "bvm_native.h"
#include "bvm_wasm_config.h" /* the runtime's configuration for this board */
#include "wasm3/wasm3.h"
#include "bvm_wasm_module.h" /* bvm_wasm_module[], bvm_wasm_module_len */

/* Bytes of wasm3's value stack: each workload needs a few slots. */
#ifndef BVM_WASM3_STACK_BYTES
#define BVM_WASM3_STACK_BYTES 1024u
#endif

static IM3Environment env;
static IM3Runtime runtime;
static IM3Function workload;
static int load_state; /* 0 not tried, 1 loaded, -1 failed (stays failed) */
static uint32_t load_cycles; /* the whole of load(), for the run's facts */

/* The text wasm3 returns from a trap. Any non-NULL result is a trap; this
   one says which kind. */
static const char trap_refused[] = "[trap] bvm effect refused";

/* An i32 argument read from wasm3's stack, as m3ApiGetArg reads one: the
   low 32 bits of the 64-bit slot. */
static int32_t arg_i32(const uint64_t *slot) { return (int32_t)(uint32_t)*slot; }

/* In range for a hook's parameter of `max`: no wrap from a negative or wide
   wasm value into a valid-looking pin or delay. */
static int in_range(int32_t value, int32_t max) { return value >= 0 && value <= max; }

/* ----- The five imports: v(ii) gpio_open, v(ii) gpio_write, i(i) gpio_read,
         v(i) gpio_close, v(i) sleep_ms ------------------------------------ */

static const void *host_gpio_open(IM3Runtime rt, IM3ImportContext ctx, uint64_t *sp, void *mem) {
  (void)rt, (void)ctx, (void)mem;
  int32_t pin = arg_i32(&sp[0]), mode = arg_i32(&sp[1]);
  if (!in_range(pin, 0xFFFF) || !in_range(mode, 0xFF)) return trap_refused;
  if (bvm_hook_gpio_open((uint16_t)pin, (uint8_t)mode) < 0) return trap_refused;
  return m3Err_none;
}

/* Any non-zero level drives the pin high, as C's truth does. */
static const void *host_gpio_write(IM3Runtime rt, IM3ImportContext ctx, uint64_t *sp, void *mem) {
  (void)rt, (void)ctx, (void)mem;
  int32_t pin = arg_i32(&sp[0]), level = arg_i32(&sp[1]);
  if (!in_range(pin, 0xFFFF)) return trap_refused;
  if (bvm_hook_gpio_write((uint16_t)pin, level != 0) < 0) return trap_refused;
  return m3Err_none;
}

/* One result slot comes first on the stack, then the argument. The level is
   0 or 1, as the hook's "any positive value is HIGH" is normalised to. */
static const void *host_gpio_read(IM3Runtime rt, IM3ImportContext ctx, uint64_t *sp, void *mem) {
  (void)rt, (void)ctx, (void)mem;
  int32_t pin = arg_i32(&sp[1]);
  if (!in_range(pin, 0xFFFF)) return trap_refused;
  int32_t level = bvm_hook_gpio_read((uint16_t)pin);
  if (level < 0) return trap_refused;
  *(int32_t *)&sp[0] = level != 0;
  return m3Err_none;
}

static const void *host_gpio_close(IM3Runtime rt, IM3ImportContext ctx, uint64_t *sp, void *mem) {
  (void)rt, (void)ctx, (void)mem;
  int32_t pin = arg_i32(&sp[0]);
  if (!in_range(pin, 0xFFFF)) return trap_refused;
  if (bvm_hook_gpio_close((uint16_t)pin) < 0) return trap_refused;
  return m3Err_none;
}

static const void *host_sleep_ms(IM3Runtime rt, IM3ImportContext ctx, uint64_t *sp, void *mem) {
  (void)rt, (void)ctx, (void)mem;
  int32_t ms = arg_i32(&sp[0]);
  if (!in_range(ms, 0xFFFF)) return trap_refused;
  if (bvm_hook_sleep_ms((uint16_t)ms) < 0) return trap_refused;
  return m3Err_none;
}

/* Bind one import. A module that does not import it is fine (toggle has no
   read); any other failure is not. */
static M3Result link_import(IM3Module module, const char *name, const char *signature, M3RawCall fn) {
  M3Result r = m3_LinkRawFunction(module, "bvm", name, signature, fn);
  return r == m3Err_functionLookupFailed ? m3Err_none : r;
}

/* Parse, load, link and compile the workload. Returns 1 on success. */
static int load(void) {
  env = m3_NewEnvironment();
  if (!env) return 0;
  runtime = m3_NewRuntime(env, BVM_WASM3_STACK_BYTES, 0);
  if (!runtime) return 0;
  IM3Module module;
  if (m3_ParseModule(env, &module, bvm_wasm_module, bvm_wasm_module_len)) return 0;
  if (m3_LoadModule(runtime, module)) {
    m3_FreeModule(module); /* not owned by the runtime when loading failed */
    return 0;
  }
  if (link_import(module, "gpio_open", "v(ii)", host_gpio_open) ||
      link_import(module, "gpio_write", "v(ii)", host_gpio_write) ||
      link_import(module, "gpio_read", "i(i)", host_gpio_read) ||
      link_import(module, "gpio_close", "v(i)", host_gpio_close) ||
      link_import(module, "sleep_ms", "v(i)", host_sleep_ms))
    return 0;
  /* Finding the function compiles it, and the module has nothing else to
     run: workloads have no start function or other code. */
  if (m3_FindFunction(&workload, runtime, "workload")) return 0;
  /* A workload takes no arguments and returns nothing or one i32. */
  if (m3_GetArgCount(workload) != 0) return 0;
  uint32_t rets = m3_GetRetCount(workload);
  if (rets > 1 || (rets == 1 && m3_GetRetType(workload, 0) != c_m3Type_i32)) return 0;
  return 1;
}

bvm_native_result_t bench_workload(void) {
  bvm_native_result_t result = {BVM_NATIVE_FAULTED, BVM_NATIVE_UNIT, 0u};
  if (load_state == 0) {
    uint32_t t0 = port_cycles();
    load_state = load() ? 1 : -1;
    load_cycles = port_cycles() - t0;
  }
  if (load_state < 0) return result;
  if (m3_CallV(workload)) return result; /* a trap: faulted */
  if (m3_GetRetCount(workload) == 1) {
    uint32_t value = 0;
    if (m3_GetResultsV(workload, &value)) return result;
    result.kind = BVM_NATIVE_U32;
    result.value = value;
  }
  result.status = BVM_NATIVE_HALTED;
  return result;
}

/* The hosted facts (bench_core.h). WebAssembly fixes its own widths, so the
   boot chunk has nothing to add. */
size_t bench_hosted_boot_info(char *buf, size_t cap) {
  (void)buf, (void)cap;
  return 0;
}

size_t bench_hosted_run_facts(char *buf, size_t cap) {
  return bench_load_fact(buf, cap, load_cycles);
}
