/*
 * Board VM ESP32 benchmark firmware (BVM20).
 *
 * bench_config.h selects one deployment mode and one workload at build time:
 *
 *   BVM_MODE_LIVE         Board VM protocol endpoint + VM (Rust static lib).
 *                         The host uploads and RUNs modules over USB-UART.
 *   BVM_MODE_EMBEDDED     VM + one module compiled into the image.
 *   BVM_MODE_NATIVE       C ejected from the module by board-vm-eject.
 *   BVM_MODE_HANDWRITTEN  C a developer wrote by hand for the same behaviour.
 *
 * Every chunk this firmware sends that is not a protocol frame is ASCII text
 * starting with "#BVM" and ending in one 0x00 byte, the protocol's frame
 * delimiter. A protocol frame's second byte is the protocol version (0x01),
 * so the host can always tell the two apart.
 *
 * Text commands (all modes except live):
 *   "R <n>\n"  run the workload n times; one #BVMTRACE chunk per run, then
 *              #BVMDONE
 *   "I\n"      repeat the boot information chunk
 */
#include <esp_mac.h>
#include "bvm_native.h"
#include "bench_trace.h"
#include "bench_config.h"

typedef struct {
  uint8_t status;
  uint8_t kind;
  uint32_t value;
  uint32_t instructions;
} bench_result_t;

#if BVM_BENCH_MODE == BVM_MODE_LIVE
extern "C" void bench_live_init(uint32_t nonce);
extern "C" int32_t bench_live_poll(void);
extern "C" int32_t bench_serial_read(void) { return Serial.available() ? Serial.read() : -1; }
extern "C" int32_t bench_serial_write(const uint8_t *bytes, size_t len) {
  return Serial.write(bytes, len) == len ? 0 : -1;
}
static uint32_t live_trials;
#elif BVM_BENCH_MODE == BVM_MODE_EMBEDDED
extern "C" int32_t bench_embedded_init(void);
extern "C" void bench_embedded_run(uint32_t budget, bench_result_t *out);
static int32_t embedded_module_len;
#else
extern "C" bvm_native_result_t bench_workload(void);
#endif

/* An instruction budget far above any workload; the native code has none. */
static const uint32_t VM_BUDGET = 10000000u;

static void emit_boot(void) {
  uint8_t mac[6] = {0};
  esp_read_mac(mac, ESP_MAC_WIFI_STA);
  Serial.printf("#BVMBOOT mode=%s wl=%s cpu_mhz=%lu free_heap=%lu min_free_heap=%lu "
                "idf=%s arduino=%d.%d.%d chip_model=%s chip_rev=%u "
                "mac=%02x%02x%02x%02x%02x%02x built=\"%s %s\"",
                BVM_BENCH_MODE_NAME, BVM_BENCH_WORKLOAD, (unsigned long)getCpuFrequencyMhz(),
                (unsigned long)ESP.getFreeHeap(), (unsigned long)ESP.getMinFreeHeap(),
                esp_get_idf_version(), ESP_ARDUINO_VERSION_MAJOR, ESP_ARDUINO_VERSION_MINOR,
                ESP_ARDUINO_VERSION_PATCH, ESP.getChipModel(), (unsigned)ESP.getChipRevision(),
                mac[0], mac[1], mac[2], mac[3], mac[4], mac[5], __DATE__, __TIME__);
#if BVM_BENCH_MODE == BVM_MODE_EMBEDDED
  Serial.printf(" module_len=%ld", (long)embedded_module_len);
#endif
  Serial.print("\n");
  Serial.write((uint8_t)0);
  Serial.flush();
}

void setup() {
  Serial.setRxBufferSize(4096);
  Serial.begin(921600);
  delay(300);
#if BVM_BENCH_MODE == BVM_MODE_LIVE
  bench_live_init((uint32_t)ESP.getEfuseMac());
#elif BVM_BENCH_MODE == BVM_MODE_EMBEDDED
  embedded_module_len = bench_embedded_init();
#endif
  emit_boot();
}

#if BVM_BENCH_MODE == BVM_MODE_LIVE
void loop() {
  /* Clear the trace before each poll. Hooks fire only while a RUN frame is
     being served, so a non-empty trace afterwards means this poll ran the
     program, and the cycles around the poll are the device-side cost of
     that RUN: frame decode, CRC, per-run validation, execution and the
     report frame. */
  bench_trace_reset();
  uint32_t t0 = bench_cycles();
  int32_t served = bench_live_poll();
  uint32_t t1 = bench_cycles();
  if (served == 1 && bench_trace_count() > 0) {
    /* The RUN_REPORT frame carries status and return value; 255 = "see it". */
    bench_emit_trial(live_trials++, 255, 255, 0, 0, t1 - t0);
  }
}
#else
static void run_trials(uint32_t n) {
  for (uint32_t trial = 0; trial < n; trial++) {
    bench_result_t result = {1, 0, 0, 0};
    bench_trace_reset();
    uint32_t t0 = bench_cycles();
#if BVM_BENCH_MODE == BVM_MODE_EMBEDDED
    bench_embedded_run(VM_BUDGET, &result);
#else
    bvm_native_result_t native = bench_workload();
    result.status = native.status;
    result.kind = native.kind;
    result.value = native.value;
#endif
    uint32_t t1 = bench_cycles();
    bench_emit_trial(trial, result.status, result.kind, result.value, result.instructions, t1 - t0);
    delay(20);
  }
  Serial.print("#BVMDONE\n");
  Serial.write((uint8_t)0);
  Serial.flush();
}

void loop() {
  static char line[32];
  static size_t len;
  while (Serial.available()) {
    int c = Serial.read();
    if (c == '\n') {
      line[len] = 0;
      if (line[0] == 'R') {
        run_trials((uint32_t)strtoul(line + 1, NULL, 10));
      } else if (line[0] == 'I') {
        emit_boot();
      }
      len = 0;
    } else if (len + 1 < sizeof line) {
      line[len++] = (char)c;
    }
  }
}
#endif
