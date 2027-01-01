/* Dedicated binding for the checked, fixed, zero-memory sensor_loop guest. */
#include <stdint.h>
#include "bench_port.h"
#include "bench_result.h"
#include "bvm_native.h"
#include "bvm_wasm_config.h"
#include "wasm3/wasm3.h"
#include "bvm_wasm_module.h"

static IM3Function entry;
static uint32_t load_cycles;
static int loaded, opened;
static const char refused[] = "[trap] BMP388 transfer refused";

#define BIND(name) static const void *name(IM3Runtime rt, IM3ImportContext ctx, uint64_t *sp, void *mem)
#define UNUSED_CONTEXT (void)rt, (void)ctx, (void)mem
BIND(open_bus) {
  UNUSED_CONTEXT;
  if (opened || bvm_sensor_open() < 0) return refused;
  opened = 1;
  sp[0] = 0;
  return m3Err_none;
}
BIND(write_reg) {
  UNUSED_CONTEXT;
  /* The first 64-bit slot is the return, followed by i32 arguments. */
  uint32_t addr = (uint32_t)sp[1], n = (uint32_t)sp[2], x = (uint32_t)sp[3];
  if (!opened || addr != 0x76 || (n != 1 && n != 2) || x > (n == 1 ? 255u : 65535u))
    return refused;
  uint8_t bytes[2] = {(uint8_t)(n == 1 ? x : x >> 8), (uint8_t)x};
  if (bvm_sensor_write((uint8_t)addr, bytes, (uint8_t)n) < 0) return refused;
  sp[0] = 0;
  return m3Err_none;
}
BIND(read_reg) {
  UNUSED_CONTEXT;
  if (!opened || (uint32_t)sp[1] != 0x76) return refused;
  int32_t v = bvm_sensor_read_u8(0x76);
  if (v < 0 || v > 255) return refused;
  sp[0] = (uint32_t)v;
  return m3Err_none;
}
BIND(close_bus) {
  UNUSED_CONTEXT;
  if (!opened) return refused;
  opened = 0;
  if (bvm_sensor_close() < 0) return refused;
  sp[0] = 0;
  return m3Err_none;
}
BIND(wait_ms) {
  UNUSED_CONTEXT;
  if (!opened || (uint32_t)sp[0] != 10 || bvm_hook_sleep_ms(10) < 0) return refused;
  return m3Err_none;
}

static int load(void) {
  IM3Environment env = m3_NewEnvironment();
  if (!env) return 0;
  IM3Runtime runtime = m3_NewRuntime(env, 1024, 0);
  if (!runtime) return 0;
  IM3Module m;
  if (m3_ParseModule(env, &m, bvm_wasm_module, bvm_wasm_module_len)) return 0;
  if (m3_LoadModule(runtime, m)) {
    m3_FreeModule(m);
    return 0;
  }
  if (m3_LinkRawFunction(m, "bvm", "sensor_open", "i()", open_bus) ||
      m3_LinkRawFunction(m, "bvm", "sensor_write", "i(iii)", write_reg) ||
      m3_LinkRawFunction(m, "bvm", "sensor_read_u8", "i(i)", read_reg) ||
      m3_LinkRawFunction(m, "bvm", "sensor_close", "i()", close_bus) ||
      m3_LinkRawFunction(m, "bvm", "sleep_ms", "v(i)", wait_ms) ||
      m3_FindFunction(&entry, runtime, "workload")) return 0;
  return m3_GetArgCount(entry) == 0 && m3_GetRetCount(entry) == 1 &&
         m3_GetRetType(entry, 0) == c_m3Type_i32;
}
bvm_native_result_t bench_workload(void) {
  bvm_native_result_t result = {BVM_NATIVE_FAULTED, BVM_NATIVE_UNIT, 0u};
  if (!loaded) {
    uint32_t start = port_cycles();
    loaded = load() ? 1 : -1;
    load_cycles = port_cycles() - start;
  }
  if (loaded < 0) return result;
  M3Result error = m3_CallV(entry);
  if (opened) {
    opened = 0;
    (void)bvm_sensor_close();
    return result;
  }
  if (error || m3_GetResultsV(entry, &result.value)) return result;
  result.status = BVM_NATIVE_HALTED;
  result.kind = BVM_NATIVE_U32;
  return result;
}
size_t bench_hosted_boot_info(char *buf, size_t cap) {
  (void)buf;
  (void)cap;
  return 0;
}
size_t bench_hosted_run_facts(char *buf, size_t cap) {
  return bench_load_fact(buf, cap, load_cycles);
}
