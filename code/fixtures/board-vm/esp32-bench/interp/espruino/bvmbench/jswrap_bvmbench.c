/*
 * BVM21: the `bvmbench` library, through which a JavaScript workload reaches
 * the BVM20 bench core. The Espruino twin of the MicroPython module
 * (../../micropython/bvmbench/modbvmbench.c), with the same functions:
 *
 *   var b = require("bvmbench");
 *   function workload() {
 *     b.gpio_open(2, 1);
 *     for (var n = 500; n != 0; n--) b.gpio_write(2, n % 2 == 0);
 *     b.gpio_close(2);
 *   }
 *   b.serve(workload, "toggle", "source");
 *
 * The six effect functions are the six hooks of the Board VM native ABI
 * (bvm_native.h), so every effect is recorded and timed by the same C code
 * as the VM's and ejected C's. A refused hook throws a JavaScript Error,
 * which is how JavaScript reports a failed operation; the trial is then
 * reported as faulted.
 *
 * serve() hands the console to the bench core until the host sends #X, then
 * returns. While it runs, "#T n" calls the workload n times, each between two
 * cycle-counter reads (bench_core.c, BVM_MODE_INTERP).
 *
 * Arguments must be numbers in range before they are narrowed to the hooks'
 * C types (without that, gpio_write(65538, 1) would silently become pin 2),
 * and serve()'s names are limited to [a-z0-9_], because they are pasted into
 * the chunks' "key=value" headers.
 */
#include <string.h>

#include "jsinteractive.h"
#include "jsparse.h"
#include "jsutils.h"
#include "jsvar.h"
#include "jsvariterator.h"

#include "bench_config.h"
#include "bench_core.h"
#include "bench_result.h"
#include "bvm_native.h"
#include "jswrap_bvmbench.h"

/*JSON{
  "type" : "library",
  "class" : "bvmbench"
}
BVM21 benchmark hooks and trial server.
*/

static JsVar *workload; /* locked while serve() runs */
static char mode_name[24];
static char workload_name[16];

const char *bench_interp_mode_name(void) { return mode_name; }
const char *bench_interp_workload_name(void) { return workload_name; }

/* ----- Calling the workload from the core ---------------------------------- */

/* One trial. The result maps to the trace header the host checks, as in the
   MicroPython module: returned undefined → halted, unit; returned a number
   with no fraction in 0 .. 2^32 - 1 → halted, u32; returned anything else →
   result refused (the range rule, bench_result.h); threw → faulted. A pin or
   a boolean is not a number here, though Espruino would convert it. */
bvm_native_result_t bench_workload(void) {
  bvm_native_result_t result = {BVM_NATIVE_FAULTED, BVM_NATIVE_UNIT, 0u};
  if (!workload) return result;
  execInfo.execute &= (JsExecFlags)~EXEC_CTRL_C_MASK;
  JsVar *returned = jsvSkipNameAndUnLock(jspExecuteFunction(workload, 0, 0, 0));
  if (jspHasError()) {
    /* Take the exception, so it neither stops serve() nor the next trial,
       and is not printed into the protocol stream. */
    jsvUnLock2(jspGetException(), jspGetStackTrace());
    execInfo.execute &= (JsExecFlags)~(EXEC_ERROR_MASK | EXEC_CTRL_C_MASK);
  } else if (!returned || jsvIsUndefined(returned)) {
    result.status = BVM_NATIVE_HALTED;
  } else {
    uint32_t value;
    if ((jsvIsInt(returned) || jsvIsFloat(returned)) && !jsvIsPin(returned) &&
        !jsvIsBoolean(returned) &&
        bench_u32_from_double(jsvGetFloat(returned), &value)) {
      result.status = BVM_NATIVE_HALTED;
      result.kind = BVM_NATIVE_U32;
      result.value = value;
    } else {
      result.status = BENCH_STATUS_RESULT_REFUSED;
    }
  }
  jsvUnLock(returned);
  return result;
}

/* ----- The effect functions ------------------------------------------------ */

/* The argument as an integer in 0..max, or -1 after throwing. */
static int32_t arg_in_range(JsVar *arg, int32_t max) {
  if (jsvIsNumeric(arg)) {
    JsVarFloat value = jsvGetFloat(arg);
    if (value >= 0 && value <= max && value == (JsVarFloat)(int32_t)value)
      return (int32_t)value;
  }
  jsExceptionHere(JSET_ERROR, "bvmbench: argument out of range");
  return -1;
}

static void check(int32_t status) {
  if (status < 0) jsExceptionHere(JSET_ERROR, "bvmbench: the hook refused");
}

/*JSON{
  "type" : "staticmethod",
  "class" : "bvmbench",
  "name" : "gpio_open",
  "generate" : "jswrap_bvmbench_gpio_open",
  "params" : [["pin","JsVar","GPIO number"],["mode","JsVar","0..3"]]
}*/
void jswrap_bvmbench_gpio_open(JsVar *pin, JsVar *mode) {
  int32_t p = arg_in_range(pin, 0xFFFF), m = arg_in_range(mode, 0xFF);
  if (p >= 0 && m >= 0) check(bvm_hook_gpio_open((uint16_t)p, (uint8_t)m));
}

/*JSON{
  "type" : "staticmethod",
  "class" : "bvmbench",
  "name" : "gpio_write",
  "generate" : "jswrap_bvmbench_gpio_write",
  "params" : [["pin","JsVar","GPIO number"],["level","JsVar","truthy is high"]]
}*/
void jswrap_bvmbench_gpio_write(JsVar *pin, JsVar *level) {
  int32_t p = arg_in_range(pin, 0xFFFF);
  if (p >= 0) check(bvm_hook_gpio_write((uint16_t)p, jsvGetBool(level) ? 1 : 0));
}

/*JSON{
  "type" : "staticmethod",
  "class" : "bvmbench",
  "name" : "gpio_read",
  "generate" : "jswrap_bvmbench_gpio_read",
  "params" : [["pin","JsVar","GPIO number"]],
  "return" : ["JsVar","0 or 1"]
}*/
JsVar *jswrap_bvmbench_gpio_read(JsVar *pin) {
  int32_t p = arg_in_range(pin, 0xFFFF);
  if (p < 0) return 0;
  int32_t level = bvm_hook_gpio_read((uint16_t)p);
  check(level);
  return level < 0 ? 0 : jsvNewFromInteger(level != 0);
}

/*JSON{
  "type" : "staticmethod",
  "class" : "bvmbench",
  "name" : "gpio_close",
  "generate" : "jswrap_bvmbench_gpio_close",
  "params" : [["pin","JsVar","GPIO number"]]
}*/
void jswrap_bvmbench_gpio_close(JsVar *pin) {
  int32_t p = arg_in_range(pin, 0xFFFF);
  if (p >= 0) check(bvm_hook_gpio_close((uint16_t)p));
}

/*JSON{
  "type" : "staticmethod",
  "class" : "bvmbench",
  "name" : "sleep_ms",
  "generate" : "jswrap_bvmbench_sleep_ms",
  "params" : [["ms","JsVar","milliseconds"]]
}*/
void jswrap_bvmbench_sleep_ms(JsVar *ms) {
  int32_t v = arg_in_range(ms, 0xFFFF);
  if (v >= 0) check(bvm_hook_sleep_ms((uint16_t)v));
}

/*JSON{
  "type" : "staticmethod",
  "class" : "bvmbench",
  "name" : "now_ms",
  "generate" : "jswrap_bvmbench_now_ms",
  "return" : ["JsVar","milliseconds since boot, unsigned 32 bits"]
}*/
JsVar *jswrap_bvmbench_now_ms(void) {
  return jsvNewFromLongInteger((long long)bvm_hook_now_ms());
}

/* ----- serve() ------------------------------------------------------------- */

/* Copy a name into dst, refusing anything but 1..cap-1 of [a-z0-9_]. */
static bool copy_name(char *dst, size_t cap, JsVar *name) {
  if (jsvIsString(name)) {
    size_t len = jsvGetStringLength(name);
    if (len > 0 && len < cap) {
      jsvGetString(name, dst, cap);
      size_t i = 0;
      while (i < len && ((dst[i] >= 'a' && dst[i] <= 'z') ||
                         (dst[i] >= '0' && dst[i] <= '9') || dst[i] == '_'))
        i++;
      if (i == len) return true;
    }
  }
  dst[0] = 0;
  jsExceptionHere(JSET_ERROR, "bvmbench: name must be [a-z0-9_]");
  return false;
}

void bvmbench_code_info(const char **where, int *tokenised) {
  *where = "unknown";
  *tokenised = 0;
  if (!workload) return;
  JsVar *code = jsvSkipNameAndUnLock(
      jsvFindChildFromString(workload, JSPARSE_FUNCTION_CODE_NAME));
  if (!jsvIsString(code)) {
    jsvUnLock(code);
    return;
  }
  bool in_flash = jsvIsNativeString(code);
#ifdef SPIFLASH_BASE
  in_flash = in_flash || jsvIsFlashString(code);
#endif
  *where = in_flash ? "flash" : "ram";
  /* The workload sources are ASCII; a byte past it is a token. */
  JsvStringIterator it;
  jsvStringIteratorNew(&it, code, 0);
  while (jsvStringIteratorHasChar(&it)) {
    if ((unsigned char)jsvStringIteratorGetCharAndNext(&it) >= 128) *tokenised = 1;
  }
  jsvStringIteratorFree(&it);
  jsvUnLock(code);
}

/*JSON{
  "type" : "staticmethod",
  "class" : "bvmbench",
  "name" : "serve",
  "generate" : "jswrap_bvmbench_serve",
  "params" : [["workload","JsVar","the function to time"],
              ["name","JsVar","workload name"],
              ["variant","JsVar","how it was loaded"]]
}*/
void jswrap_bvmbench_serve(JsVar *fn, JsVar *name, JsVar *variant) {
  static const char prefix[] = "espruino_";
  char variant_text[sizeof mode_name - (sizeof prefix - 1)];
  if (workload) {
    jsExceptionHere(JSET_ERROR, "bvmbench: already serving");
    return;
  }
  if (!jsvIsFunction(fn)) {
    jsExceptionHere(JSET_ERROR, "bvmbench: workload is not a function");
    return;
  }
  if (!copy_name(variant_text, sizeof variant_text, variant) ||
      !copy_name(workload_name, sizeof workload_name, name))
    return;
  memcpy(mode_name, prefix, sizeof prefix - 1);
  memcpy(mode_name + sizeof prefix - 1, variant_text, strlen(variant_text) + 1);

  workload = jsvLockAgain(fn);
  bench_core_setup();
  /* jsiLoop() is not run here: nothing but the bench uses the interpreter
     until #X, so no timer, watch or garbage pass can land in a trial. */
  while (!bench_core_exit_requested()) {
    bench_core_loop();
    jshKickWatchDog();
  }
  jsvUnLock(workload);
  workload = 0;
}
