#ifndef BENCH_PICO_I2C_H
#define BENCH_PICO_I2C_H

/* Standard-mode software I2C on GP0/GP1. Driving low and releasing to
 * external pull-ups leaves a stuck bus bounded and never drives either pin
 * high. Only the opt-in sensor fixture compiles this adapter. */
enum { SDA = 0, SCL = 1 };

static void i2c_wait_us(uint32_t us) {
  uint32_t start = port_cycles();
  uint32_t cycles = us * (port_cpu_hz() / 1000000u);
  while ((uint32_t)(port_cycles() - start) < cycles) {}
}

static void i2c_line(uint8_t pin, int high) {
  if (!high) port_pin_write(pin, 0);
  port_pin_mode(pin, high ? 0 : 1);
}

static int i2c_raise_scl(void) {
  i2c_line(SCL, 1);
  uint32_t start = port_cycles();
  uint32_t timeout = port_cpu_hz() / 40u;
  while (!port_pin_read(SCL)) {
    if ((uint32_t)(port_cycles() - start) >= timeout) return -1;
  }
  i2c_wait_us(5);
  return 0;
}

static int i2c_start(void) {
  i2c_line(SDA, 1);
  if (i2c_raise_scl() < 0 || !port_pin_read(SDA)) return -1;
  i2c_line(SDA, 0);
  i2c_wait_us(5);
  i2c_line(SCL, 0);
  return 0;
}

static int i2c_stop(void) {
  i2c_line(SDA, 0);
  i2c_wait_us(5);
  int status = i2c_raise_scl();
  i2c_line(SDA, 1);
  i2c_wait_us(5);
  return status;
}

static int i2c_bit(int high) {
  i2c_line(SDA, high);
  i2c_wait_us(5);
  if (i2c_raise_scl() < 0) return -1;
  int bit = port_pin_read(SDA);
  i2c_line(SCL, 0);
  return bit;
}

static int i2c_send(uint8_t byte) {
  for (uint8_t mask = 0x80; mask; mask >>= 1) {
    if (i2c_bit(byte & mask) < 0) return -1;
  }
  return i2c_bit(1) == 0 ? 0 : -1;
}

int32_t port_i2c_open(void) {
  i2c_line(SDA, 1);
  return i2c_raise_scl() == 0 && port_pin_read(SDA) ? 0 : -1;
}

int32_t port_i2c_write(uint8_t address, const uint8_t *bytes, uint8_t len) {
  if (i2c_start() < 0) return -1;
  int status = i2c_send(address << 1);
  for (uint8_t i = 0; status == 0 && i < len; i++) status = i2c_send(bytes[i]);
  int stop = i2c_stop();
  return status == 0 && stop == 0 ? 0 : -1;
}

int32_t port_i2c_read_u8(uint8_t address) {
  if (i2c_start() < 0) return -1;
  int status = i2c_send((address << 1) | 1);
  uint8_t value = 0;
  for (unsigned i = 0; status == 0 && i < 8; i++) {
    int bit = i2c_bit(1);
    if (bit < 0) status = -1;
    else value = (uint8_t)((value << 1) | bit);
  }
  if (status == 0 && i2c_bit(1) < 0) status = -1; /* Final byte: NACK. */
  int stop = i2c_stop();
  return status == 0 && stop == 0 ? value : -1;
}

int32_t port_i2c_close(void) {
  i2c_line(SCL, 1);
  i2c_line(SDA, 1);
  return 0;
}

#endif
