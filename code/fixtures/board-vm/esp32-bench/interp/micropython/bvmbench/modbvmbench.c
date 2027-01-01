/*
 * BVM21: the `bvmbench` module, through which a Python workload reaches the
 * BVM20 bench core.
 *
 *   import bvmbench
 *   def workload():
 *       bvmbench.gpio_open(2, 1)
 *       for n in range(500, 0, -1):
 *           bvmbench.gpio_write(2, n % 2 == 0)
 *       bvmbench.gpio_close(2)
 *   bvmbench.serve(workload, "toggle", "bytecode")
 *
 * The six effect functions are the six hooks of the Board VM native ABI
 * (bvm_native.h), the same C functions the VM and ejected C call, so every
 * effect is recorded and timed by the same code. Where a hook refuses (a
 * pin the board does not offer, a pin not open), the Python function raises
 * OSError: that is how Python reports a failed operation, and the trial is
 * then reported as faulted, as a VM trap or an ejected-C error would be.
 *
 * serve() hands the console over to the bench core until the host sends
 * #X, then returns to the REPL. While it runs, #T n calls the workload n
 * times, each between two cycle-counter reads, exactly as the native
 * firmware's trial loop does (bench_core.c, BVM_MODE_INTERP).
 *
 * Arguments are range-checked before they are narrowed to the hooks' C
 * types: without that, gpio_write(65538, 1) would silently become pin 2.
 * Names given to serve() are limited to [a-z0-9_], because they are pasted
 * into the chunks' "key=value" headers; anything else could forge a field
 * or a line.
 */
#include <string.h>

#include "py/mperrno.h"
#include "py/obj.h"
#include "py/runtime.h"
#include "py/mphal.h"
#include "shared/readline/readline.h" /* CHAR_CTRL_C */

#include "bench_config.h"
#include "bench_core.h"
#include "bench_result.h"
#include "bvm_native.h"

/* The workload, rooted so the garbage collector keeps it while serve()
   runs. */
MP_REGISTER_ROOT_POINTER(mp_obj_t bvmbench_workload);

static char mode_name[24];
static char workload_name[16];

const char *bench_interp_mode_name(void) { return mode_name; }
const char *bench_interp_workload_name(void) { return workload_name; }

/* ----- Calling the workload from the core ---------------------------------- */

/* The range rule (bench_result.h) for MicroPython: an int (not a bool, not a
   float) in 0 .. 2^32 - 1. A 32-bit MicroPython holds the upper half of that
   range as a big integer, so the comparisons are Python's own, made before
   any conversion, and the conversion then cannot cut anything. */
static bool result_u32(mp_obj_t value, uint32_t *out) {
  if (!mp_obj_is_int(value)) return false;
  if (mp_binary_op(MP_BINARY_OP_LESS, value, MP_OBJ_NEW_SMALL_INT(0)) == mp_const_true) {
    return false;
  }
  mp_obj_t max = mp_obj_new_int_from_uint(0xFFFFFFFFu);
  if (mp_binary_op(MP_BINARY_OP_MORE, value, max) == mp_const_true) return false;
  *out = (uint32_t)mp_obj_get_int_truncated(value);
  return true;
}

/* One trial. The result maps to the trace header the host checks:
   returned None → halted, unit; returned an int in range → halted, u32;
   returned anything else → result refused; raised → faulted. */
bvm_native_result_t bench_workload(void) {
  bvm_native_result_t result = {BVM_NATIVE_FAULTED, BVM_NATIVE_UNIT, 0u};
  nlr_buf_t nlr;
  if (nlr_push(&nlr) == 0) {
    mp_obj_t returned = mp_call_function_0(MP_STATE_PORT(bvmbench_workload));
    uint32_t value;
    if (returned == mp_const_none) {
      result.status = BVM_NATIVE_HALTED;
    } else if (result_u32(returned, &value)) {
      result.status = BVM_NATIVE_HALTED;
      result.kind = BVM_NATIVE_U32;
      result.value = value;
    } else {
      result.status = BENCH_STATUS_RESULT_REFUSED;
    }
    nlr_pop();
  } else {
    result.kind = BVM_NATIVE_UNIT;
    result.value = 0u;
  }
  return result;
}

/* ----- The effect functions --------------------------------------------------- */

static mp_int_t arg_in_range(mp_obj_t arg, mp_int_t max) {
  mp_int_t value = mp_obj_get_int(arg);
  if (value < 0 || value > max) mp_raise_ValueError(MP_ERROR_TEXT("argument out of range"));
  return value;
}

static mp_obj_t check(int32_t status) {
  if (status < 0) mp_raise_OSError(MP_EINVAL);
  return mp_const_none;
}

static mp_obj_t bvmbench_gpio_open(mp_obj_t pin, mp_obj_t mode) {
  return check(bvm_hook_gpio_open((uint16_t)arg_in_range(pin, 0xFFFF),
                                  (uint8_t)arg_in_range(mode, 0xFF)));
}
static MP_DEFINE_CONST_FUN_OBJ_2(bvmbench_gpio_open_obj, bvmbench_gpio_open);

/* Any truthy level drives the pin high, as Python code would expect. */
static mp_obj_t bvmbench_gpio_write(mp_obj_t pin, mp_obj_t level) {
  return check(bvm_hook_gpio_write((uint16_t)arg_in_range(pin, 0xFFFF),
                                   mp_obj_is_true(level) ? 1 : 0));
}
static MP_DEFINE_CONST_FUN_OBJ_2(bvmbench_gpio_write_obj, bvmbench_gpio_write);

static mp_obj_t bvmbench_gpio_read(mp_obj_t pin) {
  int32_t level = bvm_hook_gpio_read((uint16_t)arg_in_range(pin, 0xFFFF));
  check(level);
  return MP_OBJ_NEW_SMALL_INT(level != 0);
}
static MP_DEFINE_CONST_FUN_OBJ_1(bvmbench_gpio_read_obj, bvmbench_gpio_read);

static mp_obj_t bvmbench_gpio_close(mp_obj_t pin) {
  return check(bvm_hook_gpio_close((uint16_t)arg_in_range(pin, 0xFFFF)));
}
static MP_DEFINE_CONST_FUN_OBJ_1(bvmbench_gpio_close_obj, bvmbench_gpio_close);

static mp_obj_t bvmbench_sleep_ms(mp_obj_t ms) {
  return check(bvm_hook_sleep_ms((uint16_t)arg_in_range(ms, 0xFFFF)));
}
static MP_DEFINE_CONST_FUN_OBJ_1(bvmbench_sleep_ms_obj, bvmbench_sleep_ms);

static mp_obj_t bvmbench_now_ms(void) {
  return mp_obj_new_int_from_uint(bvm_hook_now_ms());
}
static MP_DEFINE_CONST_FUN_OBJ_0(bvmbench_now_ms_obj, bvmbench_now_ms);

#ifdef BVM_BENCH_SENSOR
#include "sensor_binding.h"
#endif

/* ----- serve() ------------------------------------------------------------- */

/* Copy a name into dst, refusing anything but 1..cap-1 of [a-z0-9_]. */
static void copy_name(char *dst, size_t cap, mp_obj_t name) {
  size_t len;
  const char *text = mp_obj_str_get_data(name, &len);
  if (len == 0 || len >= cap) mp_raise_ValueError(MP_ERROR_TEXT("name length"));
  for (size_t i = 0; i < len; i++) {
    char c = text[i];
    if (!((c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_')) {
      mp_raise_ValueError(MP_ERROR_TEXT("name must be [a-z0-9_]"));
    }
  }
  memcpy(dst, text, len);
  dst[len] = 0;
}

static mp_obj_t bvmbench_serve(mp_obj_t workload, mp_obj_t name, mp_obj_t variant) {
  if (!mp_obj_is_callable(workload)) mp_raise_TypeError(MP_ERROR_TEXT("workload not callable"));
  static const char prefix[] = "mpy_";
  char variant_text[sizeof mode_name - (sizeof prefix - 1)];
  copy_name(variant_text, sizeof variant_text, variant);
  copy_name(workload_name, sizeof workload_name, name);
  memcpy(mode_name, prefix, sizeof prefix - 1);
  memcpy(mode_name + sizeof prefix - 1, variant_text, strlen(variant_text) + 1);

  MP_STATE_PORT(bvmbench_workload) = workload;
  mp_hal_set_interrupt_char(-1);
  nlr_buf_t nlr;
  if (nlr_push(&nlr) == 0) {
    bench_core_setup();
    while (!bench_core_exit_requested()) {
      bench_core_loop();
      /* Let the port's background work run (USB, Wi-Fi stacks) between
         commands, never during a trial. */
      mp_event_handle_nowait();
    }
    nlr_pop();
  } else {
    /* Restore the console before passing the exception on. */
    mp_hal_set_interrupt_char(CHAR_CTRL_C);
    MP_STATE_PORT(bvmbench_workload) = MP_OBJ_NULL;
    nlr_jump(nlr.ret_val);
  }
  mp_hal_set_interrupt_char(CHAR_CTRL_C);
  MP_STATE_PORT(bvmbench_workload) = MP_OBJ_NULL;
  return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_3(bvmbench_serve_obj, bvmbench_serve);

static const mp_rom_map_elem_t bvmbench_globals_table[] = {
    {MP_ROM_QSTR(MP_QSTR___name__), MP_ROM_QSTR(MP_QSTR_bvmbench)},
    {MP_ROM_QSTR(MP_QSTR_gpio_open), MP_ROM_PTR(&bvmbench_gpio_open_obj)},
    {MP_ROM_QSTR(MP_QSTR_gpio_write), MP_ROM_PTR(&bvmbench_gpio_write_obj)},
    {MP_ROM_QSTR(MP_QSTR_gpio_read), MP_ROM_PTR(&bvmbench_gpio_read_obj)},
    {MP_ROM_QSTR(MP_QSTR_gpio_close), MP_ROM_PTR(&bvmbench_gpio_close_obj)},
    {MP_ROM_QSTR(MP_QSTR_sleep_ms), MP_ROM_PTR(&bvmbench_sleep_ms_obj)},
    {MP_ROM_QSTR(MP_QSTR_now_ms), MP_ROM_PTR(&bvmbench_now_ms_obj)},
#ifdef BVM_BENCH_SENSOR
    {MP_ROM_QSTR(MP_QSTR_sensor_attach), MP_ROM_PTR(&sensor_attach_obj)},
    {MP_ROM_QSTR(MP_QSTR_open), MP_ROM_PTR(&sensor_open_obj)},
    {MP_ROM_QSTR(MP_QSTR_write), MP_ROM_PTR(&sensor_write_obj)},
    {MP_ROM_QSTR(MP_QSTR_read_u8), MP_ROM_PTR(&sensor_read_obj)},
    {MP_ROM_QSTR(MP_QSTR_close), MP_ROM_PTR(&sensor_close_obj)},
#endif
    {MP_ROM_QSTR(MP_QSTR_serve), MP_ROM_PTR(&bvmbench_serve_obj)},
};
static MP_DEFINE_CONST_DICT(bvmbench_globals, bvmbench_globals_table);

const mp_obj_module_t bvmbench_module = {
    .base = {&mp_type_module},
    .globals = (mp_obj_dict_t *)&bvmbench_globals,
};

MP_REGISTER_MODULE(MP_QSTR_bvmbench, bvmbench_module);
