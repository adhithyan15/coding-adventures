/* Optional MicroPython sensor port. The physical MachineBus object is rooted
 * while installed. Every transaction passes through the same C timing hooks
 * and sealed trial output as the embedded BVM1 and handwritten arms. */
#include "bench_port.h"

MP_REGISTER_ROOT_POINTER(mp_obj_t bvmbench_bus);

static int32_t machine_call(qstr name, size_t count, mp_obj_t *args) {
  mp_obj_t bus = MP_STATE_PORT(bvmbench_bus);
  if (bus == MP_OBJ_NULL) return -1;
  nlr_buf_t nlr;
  if (nlr_push(&nlr) == 0) {
    mp_obj_t method[5];
    mp_load_method(bus, name, method);
    for (size_t i = 0; i < count; ++i) method[2 + i] = args[i];
    mp_obj_t value = mp_call_method_n_kw(count, 0, method);
    int32_t result = name == MP_QSTR_read_u8 ? arg_in_range(value, 255) : 0;
    nlr_pop();
    return result;
  }
  return -1;
}
int32_t port_i2c_open(void) { return machine_call(MP_QSTR_open, 0, NULL); }
int32_t port_i2c_write(uint8_t addr, const uint8_t *data, uint8_t len) {
  if (len != 1 && len != 2) return -1;
  uint16_t packed = len == 1 ? data[0] : (uint16_t)((data[0] << 8) | data[1]);
  mp_obj_t args[3] = {MP_OBJ_NEW_SMALL_INT(addr), MP_OBJ_NEW_SMALL_INT(len),
                      MP_OBJ_NEW_SMALL_INT(packed)};
  return machine_call(MP_QSTR_write, 3, args);
}
int32_t port_i2c_read_u8(uint8_t addr) {
  mp_obj_t arg = MP_OBJ_NEW_SMALL_INT(addr);
  return machine_call(MP_QSTR_read_u8, 1, &arg);
}
int32_t port_i2c_close(void) { return machine_call(MP_QSTR_close, 0, NULL); }

static mp_obj_t sensor_attach(mp_obj_t bus) {
  MP_STATE_PORT(bvmbench_bus) = bus == mp_const_none ? MP_OBJ_NULL : bus;
  return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_1(sensor_attach_obj, sensor_attach);
static mp_obj_t sensor_open(void) { return check(bvm_sensor_open()); }
static MP_DEFINE_CONST_FUN_OBJ_0(sensor_open_obj, sensor_open);
static mp_obj_t sensor_write(mp_obj_t address, mp_obj_t count, mp_obj_t packed) {
  uint8_t addr = (uint8_t)arg_in_range(address, 127);
  uint8_t len = (uint8_t)arg_in_range(count, 2);
  uint16_t v = (uint16_t)arg_in_range(packed, len == 1 ? 255 : 65535);
  uint8_t data[2] = {(uint8_t)(len == 1 ? v : v >> 8), (uint8_t)v};
  return check(bvm_sensor_write(addr, data, len));
}
static MP_DEFINE_CONST_FUN_OBJ_3(sensor_write_obj, sensor_write);
static mp_obj_t sensor_read(mp_obj_t address) {
  int32_t value = bvm_sensor_read_u8((uint8_t)arg_in_range(address, 127));
  check(value);
  return MP_OBJ_NEW_SMALL_INT(value);
}
static MP_DEFINE_CONST_FUN_OBJ_1(sensor_read_obj, sensor_read);
static mp_obj_t sensor_close(void) { return check(bvm_sensor_close()); }
static MP_DEFINE_CONST_FUN_OBJ_0(sensor_close_obj, sensor_close);
