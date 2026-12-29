#include <array>
#include <stddef.h>
#include <stdint.h>
#include <new>

#include "Arduino.h"
#include "SPI.h"
#include "Wire.h"
#include "hal_data.h"
#include "pwm.h"
#include "pinmux.inc"
#include "r_adc.h"

namespace {

constexpr uint8_t kPwmPins[] = {3, 5, 6, 9, 10, 11};
constexpr uint8_t kAdcPins[] = {14, 15, 16, 17, 18, 19};
constexpr uint8_t kDacPin = 14;
constexpr uint16_t kDacU12Max = 0x0FFFu;
constexpr size_t kOperatorNewHeapBytes = 2048;
constexpr uint32_t kAdcRawMax = (1u << BSP_FEATURE_ADC_MAX_RESOLUTION_BITS) - 1u;
constexpr uint32_t kAdcNormalizedMax = 65535u;
constexpr uint32_t kAdcScanPollLimit = 100000u;
constexpr uint16_t kI2cMax7BitAddress = 0x7Fu;
constexpr uint8_t kHeaderSpiBus = 0;
// The header SPI bus's own pins (D13 SCK, D11 COPI, D12 CIPO), undriven
// when the bus is closed.
constexpr uint8_t kHeaderSpiPins[] = {13, 11, 12};
// The pin table below (`g_pin_cfg`) replaces the variant's and holds its
// first 28 entries: `release_pin`, `getPinCfgs` and so `TwoWire` and
// `PwmOut` reach only those. A pin is found by its index, so D20 to D25 are
// there to put the Qwiic bus at D26 and D27; nothing here drives them.
// Every pin this bridge configures or releases must be inside the table,
// which the static_asserts after it check.
// (`board_vm_uno_r4_firmware::uno_r4_wifi_release` mirrors this number and
// its tests read this file to keep the two equal.)
constexpr unsigned int kBridgePinCount = 28;
// D0 to D19: the only pins a program names, so the only chip selects.
constexpr unsigned int kHeaderPinCount = 20;
// The Qwiic bus. With the header these are the only entries anything here
// may configure or release.
constexpr unsigned int kQwiicSclPin = 26;
constexpr unsigned int kQwiicSdaPin = 27;

constexpr bool pin_in_reach(unsigned int pin) {
  return pin < kHeaderPinCount || pin == kQwiicSclPin || pin == kQwiicSdaPin;
}
static_assert(WIRE1_SCL_PIN == kQwiicSclPin && WIRE1_SDA_PIN == kQwiicSdaPin,
              "the Qwiic pins in reach are Wire1's");

struct PwmSlot {
  uint8_t pin;
  alignas(PwmOut) uint8_t storage[sizeof(PwmOut)];
  PwmOut *pwm;
  bool started;
};

struct I2cSlot {
  uint8_t bus;
  uint8_t scl_pin;
  uint8_t sda_pin;
  alignas(TwoWire) uint8_t storage[sizeof(TwoWire)];
  TwoWire *wire;
  bool started;
};

alignas(max_align_t) uint8_t g_operator_new_heap[kOperatorNewHeapBytes];
size_t g_operator_new_next = 0;
PwmSlot g_pwm_slots[] = {
  {3, {}, nullptr, false},
  {5, {}, nullptr, false},
  {6, {}, nullptr, false},
  {9, {}, nullptr, false},
  {10, {}, nullptr, false},
  {11, {}, nullptr, false},
};
// The header bus (Wire, A4/A5) and the Qwiic connector's (Wire1, D26 SCL,
// D27 SDA).
I2cSlot g_i2c_slots[] = {
  {0, WIRE_SCL_PIN, WIRE_SDA_PIN, {}, nullptr, false},
  {1, WIRE1_SCL_PIN, WIRE1_SDA_PIN, {}, nullptr, false},
};
bool g_pwm_channels_reserved = false;
adc_instance_ctrl_t g_board_vm_adc_ctrl = {};
adc_extended_cfg_t g_board_vm_adc_extend = {};
adc_cfg_t g_board_vm_adc_cfg = {};
adc_channel_cfg_t g_board_vm_adc_channel_cfg = {};
bool g_board_vm_adc_initialized = false;
dac_instance_ctrl_t g_board_vm_dac_ctrl = {};
dac_extended_cfg_t g_board_vm_dac_extend = {};
dac_cfg_t g_board_vm_dac_cfg = {};
// Set the moment R_DAC_Open succeeds and R_DAC_Start succeeds, so that a
// write failing between the two still leaves the release a DAC to close.
bool g_board_vm_dac_opened = false;
bool g_board_vm_dac_started = false;
// Every pin `board_vm_uno_r4_spi_transfer` has driven as a chip select, one
// bit per Arduino pin number, so that closing the bus can undrive them.
uint32_t g_spi_cs_pins = 0;
bool g_spi_started = false;

PwmSlot *find_slot(uint8_t pin) {
  for (auto &slot : g_pwm_slots) {
    if (slot.pin == pin) {
      return &slot;
    }
  }
  return nullptr;
}

I2cSlot *find_i2c_slot(uint8_t bus) {
  for (auto &slot : g_i2c_slots) {
    if (slot.bus == bus) {
      return &slot;
    }
  }
  return nullptr;
}

size_t align_up(size_t value, size_t align) {
  return (value + align - 1) & ~(align - 1);
}

void *allocate_operator_new(size_t size) {
  if (size == 0) {
    size = 1;
  }

  size_t aligned = align_up(g_operator_new_next, alignof(max_align_t));
  size_t next = aligned + size;
  if (next > kOperatorNewHeapBytes) {
    while (true) {
    }
  }

  g_operator_new_next = next;
  return &g_operator_new_heap[aligned];
}

void reserve_pwm_timer_channels() {
  if (g_pwm_channels_reserved) {
    return;
  }

  for (uint8_t pin : kPwmPins) {
    auto cfg = getPinCfgs(pin, PIN_CFG_REQ_PWM);
    if (cfg[0] != 0) {
      FspTimer::set_initial_timer_channel_as_pwm(GPT_TIMER, GET_CHANNEL(cfg[0]));
    }
  }

  g_pwm_channels_reserved = true;
}

PwmOut *slot_pwm(PwmSlot &slot) {
  if (slot.pwm == nullptr) {
    slot.pwm = new (slot.storage) PwmOut(slot.pin);
  }
  return slot.pwm;
}

TwoWire *slot_wire(I2cSlot &slot) {
  if (slot.wire == nullptr) {
    slot.wire = new (slot.storage) TwoWire(slot.scl_pin, slot.sda_pin);
  }
  return slot.wire;
}

bool pin_cfg_matches(uint16_t cfg, PinCfgReq_t req) {
  switch (req) {
    // `TwoWire::begin` asks for these two. Without them it finds no pin
    // function and every I2C call fails.
    case PIN_CFG_REQ_SCL:
      return IS_PIN_SCL(cfg);
    case PIN_CFG_REQ_SDA:
      return IS_PIN_SDA(cfg);
    case PIN_CFG_REQ_PWM:
      return IS_PIN_PWM(cfg);
    case PIN_CFG_REQ_ADC:
      return IS_PIN_ANALOG(cfg);
    case PIN_CFG_REQ_DAC:
      return IS_PIN_DAC(cfg);
    default:
      return false;
  }
}

bool is_adc_header_pin(uint8_t pin) {
  for (uint8_t candidate : kAdcPins) {
    if (candidate == pin) {
      return true;
    }
  }
  return false;
}

adc_resolution_t adc_hardware_resolution() {
#if 12U == BSP_FEATURE_ADC_MAX_RESOLUTION_BITS
  return ADC_RESOLUTION_12_BIT;
#elif 14U == BSP_FEATURE_ADC_MAX_RESOLUTION_BITS
  return ADC_RESOLUTION_14_BIT;
#elif 16U == BSP_FEATURE_ADC_MAX_RESOLUTION_BITS
  return ADC_RESOLUTION_16_BIT;
#else
#error Unsupported Uno R4 ADC hardware resolution.
#endif
}

void initialize_adc_config() {
  if (g_board_vm_adc_initialized) {
    return;
  }

  g_board_vm_adc_extend.add_average_count = ADC_ADD_OFF;
  g_board_vm_adc_extend.clearing = ADC_CLEAR_AFTER_READ_ON;
  g_board_vm_adc_extend.trigger_group_b = ADC_TRIGGER_SYNC_ELC;
  g_board_vm_adc_extend.double_trigger_mode = ADC_DOUBLE_TRIGGER_DISABLED;
  g_board_vm_adc_extend.adc_vref_control = ADC_VREF_CONTROL_AVCC0_AVSS0;
  g_board_vm_adc_extend.enable_adbuf = 0;
  g_board_vm_adc_extend.window_a_irq = FSP_INVALID_VECTOR;
  g_board_vm_adc_extend.window_b_irq = FSP_INVALID_VECTOR;
  g_board_vm_adc_extend.window_a_ipl = 12;
  g_board_vm_adc_extend.window_b_ipl = 12;

  g_board_vm_adc_cfg.unit = 0;
  g_board_vm_adc_cfg.mode = ADC_MODE_SINGLE_SCAN;
  g_board_vm_adc_cfg.resolution = adc_hardware_resolution();
  g_board_vm_adc_cfg.alignment = ADC_ALIGNMENT_RIGHT;
  g_board_vm_adc_cfg.trigger = ADC_TRIGGER_SOFTWARE;
  g_board_vm_adc_cfg.scan_end_irq = FSP_INVALID_VECTOR;
  g_board_vm_adc_cfg.scan_end_b_irq = FSP_INVALID_VECTOR;
  g_board_vm_adc_cfg.scan_end_ipl = 12;
  g_board_vm_adc_cfg.scan_end_b_ipl = 12;
  g_board_vm_adc_cfg.p_callback = nullptr;
  g_board_vm_adc_cfg.p_context = nullptr;
  g_board_vm_adc_cfg.p_extend = &g_board_vm_adc_extend;

  g_board_vm_adc_channel_cfg.scan_mask = 0;
  g_board_vm_adc_channel_cfg.scan_mask_group_b = 0;
  g_board_vm_adc_channel_cfg.add_mask = 0;
  g_board_vm_adc_channel_cfg.p_window_cfg = nullptr;
  g_board_vm_adc_channel_cfg.priority_group_a = ADC_GROUP_A_PRIORITY_OFF;
  g_board_vm_adc_channel_cfg.sample_hold_mask = 0;
  g_board_vm_adc_channel_cfg.sample_hold_states = 24;

  g_board_vm_adc_initialized = true;
}

uint16_t normalize_adc_sample(uint16_t raw) {
  uint32_t scaled =
      (static_cast<uint32_t>(raw) * kAdcNormalizedMax + (kAdcRawMax / 2u)) / kAdcRawMax;
  return static_cast<uint16_t>(scaled);
}

void initialize_dac_config(uint8_t channel) {
  g_board_vm_dac_extend.enable_charge_pump = false;
  g_board_vm_dac_extend.output_amplifier_enabled = false;
  g_board_vm_dac_extend.internal_output_enabled = false;
  g_board_vm_dac_extend.data_format = DAC_DATA_FORMAT_FLUSH_RIGHT;

  g_board_vm_dac_cfg.channel = channel;
  g_board_vm_dac_cfg.ad_da_synchronized = false;
  g_board_vm_dac_cfg.p_extend = &g_board_vm_dac_extend;
}

}  // namespace

void *operator new(size_t size) {
  return allocate_operator_new(size);
}

void *operator new[](size_t size) {
  return allocate_operator_new(size);
}

void operator delete(void *) noexcept {}

void operator delete[](void *) noexcept {}

void operator delete(void *, size_t) noexcept {}

void operator delete[](void *, size_t) noexcept {}

// A function-local static with a destructor (IRQManager::getInstance) asks
// libc to run that destructor at exit. This image links no libc and never
// exits, so there is nothing to record.
extern "C" int atexit(void (*)(void)) {
  return 0;
}

constexpr uint32_t kCyclesPerMicrosecond = 48;

// The one clock here: the Cortex-M4's cycle counter, which needs no interrupt,
// at the 48 MHz the firmware runs at. Wire.cpp times a transaction out against
// micros() and SPI.cpp against millis().
//
// The 32-bit counter wraps every 89 s, so each call adds what passed since the
// last one. A gap longer than that is lost, which only a clock read once in 89 s
// could notice: a timeout loop reads it continuously.
//
// The clock moves on every call, counter or no counter: if the core has none
// (`DWT_CTRL.NOCYCCNT`) or it does not run, each call counts as a microsecond,
// so a loop bounded by this clock still ends. A running counter has always
// moved between two calls.
//
// Interrupts are masked across the update: `total` is two words, and a handler
// that read the clock in the middle would corrupt it.
static uint64_t cycles_now() {
  static uint64_t total = 0;
  static uint32_t last = 0;
  const uint32_t primask = __get_PRIMASK();
  __disable_irq();
  if ((DWT->CTRL & DWT_CTRL_CYCCNTENA_Msk) == 0) {
    CoreDebug->DEMCR |= CoreDebug_DEMCR_TRCENA_Msk;
    DWT->CYCCNT = 0;
    DWT->CTRL |= DWT_CTRL_CYCCNTENA_Msk;
    last = 0;
  }
  const uint32_t now = DWT->CYCCNT;
  const uint32_t passed = static_cast<uint32_t>(now - last);
  total += passed != 0 ? passed : kCyclesPerMicrosecond;
  last = now;
  const uint64_t result = total;
  __set_PRIMASK(primask);
  return result;
}

unsigned long micros() {
  return static_cast<unsigned long>(cycles_now() / kCyclesPerMicrosecond);
}

unsigned long millis() {
  return static_cast<unsigned long>(cycles_now() / (kCyclesPerMicrosecond * 1000u));
}

extern "C" const PinMuxCfg_t g_pin_cfg[] = {
  {BSP_IO_PORT_03_PIN_01, P301}, /* (0) D0 */
  {BSP_IO_PORT_03_PIN_02, P302}, /* (1) D1 */
  {BSP_IO_PORT_01_PIN_04, P104}, /* (2) D2 */
  {BSP_IO_PORT_01_PIN_05, P105}, /* (3) D3~ */
  {BSP_IO_PORT_01_PIN_06, P106}, /* (4) D4 */
  {BSP_IO_PORT_01_PIN_07, P107}, /* (5) D5~ */
  {BSP_IO_PORT_01_PIN_11, P111}, /* (6) D6~ */
  {BSP_IO_PORT_01_PIN_12, P112}, /* (7) D7 */
  {BSP_IO_PORT_03_PIN_04, P304}, /* (8) D8 */
  {BSP_IO_PORT_03_PIN_03, P303}, /* (9) D9~ */
  {BSP_IO_PORT_01_PIN_03, P103}, /* (10) D10~ */
  {BSP_IO_PORT_04_PIN_11, P411}, /* (11) D11~ */
  {BSP_IO_PORT_04_PIN_10, P410}, /* (12) D12 */
  {BSP_IO_PORT_01_PIN_02, P102}, /* (13) D13 */
  {BSP_IO_PORT_00_PIN_14, P014}, /* (14) A0 */
  {BSP_IO_PORT_00_PIN_00, P000}, /* (15) A1 */
  {BSP_IO_PORT_00_PIN_01, P001}, /* (16) A2 */
  {BSP_IO_PORT_00_PIN_02, P002}, /* (17) A3 */
  {BSP_IO_PORT_01_PIN_01, P101}, /* (18) A4/SDA */
  {BSP_IO_PORT_01_PIN_00, P100}, /* (19) A5/SCL */
  {BSP_IO_PORT_05_PIN_00, P500}, /* (20) analog voltage measure */
  {BSP_IO_PORT_04_PIN_08, P408}, /* (21) USB switch */
  {BSP_IO_PORT_01_PIN_09, P109}, /* (22) D22, Serial1 TX */
  {BSP_IO_PORT_01_PIN_10, P110}, /* (23) D23, Serial1 RX */
  {BSP_IO_PORT_05_PIN_01, P501}, /* (24) D24, WiFi module TX */
  {BSP_IO_PORT_05_PIN_02, P502}, /* (25) D25, WiFi module RX */
  {BSP_IO_PORT_04_PIN_00, P400}, /* (26) D26, Qwiic SCL */
  {BSP_IO_PORT_04_PIN_01, P401}, /* (27) D27, Qwiic SDA */
};

extern "C" ioport_instance_ctrl_t g_ioport_ctrl = {};

// Every pin this bridge drives or releases is inside the table: a release
// given a pin beyond it answers false, and the board would then refuse
// every run until a power cycle (BVM22: a release that cannot succeed
// leaves the resource recorded).
template <size_t N>
constexpr bool all_in_table(const uint8_t (&pins)[N]) {
  for (size_t index = 0; index < N; ++index) {
    if (pins[index] >= kBridgePinCount) {
      return false;
    }
  }
  return true;
}
static_assert(sizeof(g_pin_cfg) / sizeof(g_pin_cfg[0]) == kBridgePinCount,
              "the bridge pin table is D0 to D27");
static_assert(all_in_table(kPwmPins), "every PWM pin is in the pin table");
static_assert(all_in_table(kAdcPins), "every ADC pin is in the pin table");
static_assert(all_in_table(kHeaderSpiPins), "every header SPI pin is in the pin table");
static_assert(kDacPin < kBridgePinCount, "the DAC pin is in the pin table");
static_assert(WIRE_SCL_PIN < kBridgePinCount && WIRE_SDA_PIN < kBridgePinCount,
              "the header I2C pins are in the pin table");
static_assert(WIRE1_SCL_PIN < kBridgePinCount && WIRE1_SDA_PIN < kBridgePinCount,
              "the Qwiic I2C pins are in the pin table");

extern "C" unsigned int PINCOUNT_fn() {
  return sizeof(g_pin_cfg) / sizeof(g_pin_cfg[0]);
}

// The safe state (BVM22): input, no pull, no peripheral function. Writing
// the pin's PFS register with only the input direction clears the pull-up,
// the open-drain bit and the peripheral select together.
static bool release_pin(uint8_t pin) {
  if (!pin_in_reach(pin)) {
    return false;
  }
  return R_IOPORT_PinCfg(nullptr, g_pin_cfg[pin].pin, IOPORT_CFG_PORT_DIRECTION_INPUT) == FSP_SUCCESS;
}

int32_t getPinIndex(bsp_io_port_pin_t pin) {
  for (unsigned int index = 0; index < PINCOUNT_fn(); index++) {
    if (g_pin_cfg[index].pin == pin) {
      return static_cast<int32_t>(index);
    }
  }
  return -1;
}

std::array<uint16_t, 3> getPinCfgs(const pin_size_t pin, PinCfgReq_t req) {
  std::array<uint16_t, 3> ret = {0, 0, 0};
  if (!pin_in_reach(pin)) {
    return ret;
  }

  const uint16_t *cfg = g_pin_cfg[pin].list;
  uint8_t out = 0;
  for (uint8_t index = 0; out < ret.size(); index++) {
    uint16_t item = *(cfg + index);
    if (pin_cfg_matches(item, req)) {
      ret[out++] = item;
    }
    if (IS_LAST_ITEM(item)) {
      break;
    }
  }

  return ret;
}

FspTimer *__get_timer_for_channel(int channel) {
  for (auto &slot : g_pwm_slots) {
    if (slot.started && slot.pwm != nullptr &&
        slot.pwm->get_timer()->get_channel() == static_cast<uint32_t>(channel)) {
      return slot.pwm->get_timer();
    }
  }
  return nullptr;
}

extern "C" bool board_vm_uno_r4_pwm_write(uint8_t pin, uint16_t duty) {
  PwmSlot *slot = find_slot(pin);
  if (slot == nullptr) {
    return false;
  }

  reserve_pwm_timer_channels();
  PwmOut *pwm = slot_pwm(*slot);
  if (!slot->started) {
    if (!pwm->begin()) {
      return false;
    }
    slot->started = true;
  }

  float duty_percent = (static_cast<float>(duty) * 100.0f) / 65535.0f;
  return pwm->pulse_perc(duty_percent);
}

// One conversion on `channel`, whose pin is already analog-enabled. Every
// failure returns false; the caller releases the pin either way.
static bool adc_sample(uint8_t channel, uint16_t *sample) {
  initialize_adc_config();

  if (g_board_vm_adc_ctrl.opened) {
    R_ADC_Close(&g_board_vm_adc_ctrl);
  }

  g_board_vm_adc_channel_cfg.scan_mask = 1u << channel;
  g_board_vm_adc_channel_cfg.scan_mask_group_b = 0;
  g_board_vm_adc_channel_cfg.add_mask = 0;
  g_board_vm_adc_channel_cfg.sample_hold_mask = 0;

  if (R_ADC_Open(&g_board_vm_adc_ctrl, &g_board_vm_adc_cfg) != FSP_SUCCESS) {
    return false;
  }
  if (R_ADC_ScanCfg(&g_board_vm_adc_ctrl, &g_board_vm_adc_channel_cfg) != FSP_SUCCESS) {
    return false;
  }
  if (R_ADC_ScanStart(&g_board_vm_adc_ctrl) != FSP_SUCCESS) {
    return false;
  }

  adc_status_t status;
  status.state = ADC_STATE_SCAN_IN_PROGRESS;
  for (uint32_t poll = 0; poll < kAdcScanPollLimit; poll++) {
    if (R_ADC_StatusGet(&g_board_vm_adc_ctrl, &status) != FSP_SUCCESS) {
      return false;
    }
    if (status.state != ADC_STATE_SCAN_IN_PROGRESS) {
      break;
    }
  }
  if (status.state == ADC_STATE_SCAN_IN_PROGRESS) {
    return false;
  }

  uint16_t raw = 0;
  if (R_ADC_Read(&g_board_vm_adc_ctrl, static_cast<adc_channel_t>(channel), &raw) != FSP_SUCCESS) {
    return false;
  }

  *sample = normalize_adc_sample(raw);
  return true;
}

// An ADC read has no handle and nothing records its pin, so it leaves
// nothing behind (BVM22, "Unrecorded state"): once the pin is analog-enabled,
// every path returns it to the safe state before answering, and a read whose
// release fails answers false. The source test in uno_r4_wifi_release.rs
// checks that nothing returns between the two.
extern "C" bool board_vm_uno_r4_adc_read(uint8_t pin, uint16_t *sample) {
  if (sample == nullptr || !is_adc_header_pin(pin)) {
    return false;
  }

  auto cfg = getPinCfgs(pin, PIN_CFG_REQ_ADC);
  if (cfg[0] == 0) {
    return false;
  }
  uint8_t channel = GET_CHANNEL(cfg[0]);

  bool enabled =
      R_IOPORT_PinCfg(&g_ioport_ctrl, g_pin_cfg[pin].pin, IOPORT_CFG_ANALOG_ENABLE) == FSP_SUCCESS;
  bool sampled = enabled && adc_sample(channel, sample);
  bool released = release_pin(pin);
  return sampled && released;
}

extern "C" bool board_vm_uno_r4_dac_write_u12(uint8_t pin, uint16_t sample) {
  if (pin != kDacPin || sample > kDacU12Max) {
    return false;
  }

  auto cfg = getPinCfgs(pin, PIN_CFG_REQ_DAC);
  if (cfg[0] == 0 || GET_CHANNEL(cfg[0]) >= DAC12_HOWMANY) {
    return false;
  }
  uint8_t channel = GET_CHANNEL(cfg[0]);

  fsp_err_t pin_status = R_IOPORT_PinCfg(
      nullptr,
      g_pin_cfg[pin].pin,
      static_cast<uint32_t>(IOPORT_CFG_ANALOG_ENABLE | IOPORT_CFG_PERIPHERAL_PIN |
                            IOPORT_PERIPHERAL_CAC_AD));
  if (pin_status != FSP_SUCCESS) {
    return false;
  }

  if (!g_board_vm_dac_opened) {
    initialize_dac_config(channel);
    if (R_DAC_Open(&g_board_vm_dac_ctrl, &g_board_vm_dac_cfg) != FSP_SUCCESS) {
      return false;
    }
    // Opened from here on, whatever fails next: the release must see it to
    // stop and close the DAC, and a later write must not open it twice.
    g_board_vm_dac_opened = true;
  }
  if (R_DAC_Write(&g_board_vm_dac_ctrl, sample) != FSP_SUCCESS) {
    return false;
  }
  // Started once; a write after a failed start tries again.
  if (!g_board_vm_dac_started) {
    if (R_DAC_Start(&g_board_vm_dac_ctrl) != FSP_SUCCESS) {
      return false;
    }
    g_board_vm_dac_started = true;
  }
  return true;
}

extern "C" bool board_vm_uno_r4_i2c_write_u8(uint8_t bus, uint16_t address, uint8_t byte) {
  if (address > kI2cMax7BitAddress) {
    return false;
  }

  I2cSlot *slot = find_i2c_slot(bus);
  if (slot == nullptr) {
    return false;
  }

  TwoWire *wire = slot_wire(*slot);
  if (!slot->started) {
    wire->begin();
    slot->started = true;
  }

  wire->beginTransmission(address);
  if (wire->write(byte) != 1) {
    return false;
  }
  return wire->endTransmission() == END_TX_OK;
}

extern "C" bool board_vm_uno_r4_i2c_write(uint8_t bus, uint16_t address, const uint8_t *bytes, size_t len) {
  if ((bytes == nullptr && len != 0) || address > kI2cMax7BitAddress) {
    return false;
  }

  I2cSlot *slot = find_i2c_slot(bus);
  if (slot == nullptr) {
    return false;
  }

  TwoWire *wire = slot_wire(*slot);
  if (!slot->started) {
    wire->begin();
    slot->started = true;
  }

  wire->beginTransmission(address);
  if (len != 0 && wire->write(bytes, len) != len) {
    return false;
  }
  return wire->endTransmission() == END_TX_OK;
}

extern "C" bool board_vm_uno_r4_i2c_read_u8(uint8_t bus, uint16_t address, uint8_t *byte) {
  if (byte == nullptr || address > kI2cMax7BitAddress) {
    return false;
  }

  I2cSlot *slot = find_i2c_slot(bus);
  if (slot == nullptr) {
    return false;
  }

  TwoWire *wire = slot_wire(*slot);
  if (!slot->started) {
    wire->begin();
    slot->started = true;
  }

  if (wire->requestFrom(static_cast<uint8_t>(address), static_cast<size_t>(1)) != 1) {
    return false;
  }

  int value = wire->read();
  if (value < 0) {
    return false;
  }

  *byte = static_cast<uint8_t>(value);
  return true;
}

extern "C" bool board_vm_uno_r4_i2c_read(uint8_t bus, uint16_t address, uint8_t *bytes, size_t len, size_t *read_len) {
  if ((bytes == nullptr && len != 0) || read_len == nullptr || address > kI2cMax7BitAddress) {
    return false;
  }

  I2cSlot *slot = find_i2c_slot(bus);
  if (slot == nullptr) {
    return false;
  }

  TwoWire *wire = slot_wire(*slot);
  if (!slot->started) {
    wire->begin();
    slot->started = true;
  }

  if (len == 0) {
    *read_len = 0;
    return true;
  }

  if (wire->requestFrom(static_cast<uint8_t>(address), len) != len) {
    return false;
  }

  for (size_t index = 0; index < len; ++index) {
    int value = wire->read();
    if (value < 0) {
      return false;
    }
    bytes[index] = static_cast<uint8_t>(value);
  }

  *read_len = len;
  return true;
}

extern "C" bool board_vm_uno_r4_i2c_transfer(uint8_t bus, uint16_t address, const uint8_t *write_bytes,
                                             size_t write_len, uint8_t *read_bytes, size_t read_len,
                                             size_t *actual_read_len) {
  if ((write_bytes == nullptr && write_len != 0) || (read_bytes == nullptr && read_len != 0) ||
      actual_read_len == nullptr || address > kI2cMax7BitAddress) {
    return false;
  }

  I2cSlot *slot = find_i2c_slot(bus);
  if (slot == nullptr) {
    return false;
  }

  TwoWire *wire = slot_wire(*slot);
  if (!slot->started) {
    wire->begin();
    slot->started = true;
  }

  if (write_len != 0) {
    wire->beginTransmission(address);
    if (wire->write(write_bytes, write_len) != write_len) {
      return false;
    }
    if (wire->endTransmission(read_len == 0) != END_TX_OK) {
      return false;
    }
  }

  if (read_len == 0) {
    *actual_read_len = 0;
    return true;
  }

  if (wire->requestFrom(static_cast<uint8_t>(address), read_len) != read_len) {
    return false;
  }

  for (size_t index = 0; index < read_len; ++index) {
    int value = wire->read();
    if (value < 0) {
      return false;
    }
    read_bytes[index] = static_cast<uint8_t>(value);
  }

  *actual_read_len = read_len;
  return true;
}

extern "C" bool board_vm_uno_r4_spi_transfer(uint8_t bus, uint8_t cs_pin, const uint8_t *write_bytes,
                                             size_t write_len, uint8_t *read_bytes, size_t read_len,
                                             size_t *actual_read_len) {
  if (bus != kHeaderSpiBus || (write_bytes == nullptr && write_len != 0) ||
      (read_bytes == nullptr && read_len != 0) || actual_read_len == nullptr || cs_pin >= kHeaderPinCount) {
    return false;
  }

  // Recorded before the pin is driven, so a close finds it even if the
  // configuration below fails part way.
  if (cs_pin < 32) {
    g_spi_cs_pins |= 1u << cs_pin;
  }
  if (R_IOPORT_PinCfg(nullptr, g_pin_cfg[cs_pin].pin, IOPORT_CFG_PORT_DIRECTION_OUTPUT) != FSP_SUCCESS ||
      R_IOPORT_PinWrite(nullptr, g_pin_cfg[cs_pin].pin, BSP_IO_LEVEL_HIGH) != FSP_SUCCESS) {
    return false;
  }

  SPI.begin();
  g_spi_started = true;
  SPI.beginTransaction(SPISettings(1000000, MSBFIRST, SPI_MODE0));
  if (R_IOPORT_PinWrite(nullptr, g_pin_cfg[cs_pin].pin, BSP_IO_LEVEL_LOW) != FSP_SUCCESS) {
    SPI.endTransaction();
    return false;
  }

  for (size_t index = 0; index < write_len; ++index) {
    static_cast<void>(SPI.transfer(write_bytes[index]));
  }

  for (size_t index = 0; index < read_len; ++index) {
    read_bytes[index] = SPI.transfer(0x00);
  }

  bool cs_high = R_IOPORT_PinWrite(nullptr, g_pin_cfg[cs_pin].pin, BSP_IO_LEVEL_HIGH) == FSP_SUCCESS;
  SPI.endTransaction();
  if (!cs_high) {
    return false;
  }
  *actual_read_len = read_len;
  return true;
}

// ## Release (BVM22, "Run-time faults and release")
//
// Each stops what it names and returns every pin involved to the safe state.
// Each is harmless on something never started, and returns false only when
// a pin could not be undriven: the runtime then keeps the resource recorded
// and refuses runs until a later release succeeds.

extern "C" bool board_vm_uno_r4_pwm_release(uint8_t pin) {
  PwmSlot *slot = find_slot(pin);
  if (slot == nullptr) {
    return false;
  }
  if (slot->started) {
    slot->pwm->end();
    slot->started = false;
  }
  return release_pin(pin);
}

extern "C" bool board_vm_uno_r4_dac_release(uint8_t pin) {
  if (pin != kDacPin) {
    return false;
  }
  if (g_board_vm_dac_started) {
    R_DAC_Stop(&g_board_vm_dac_ctrl);
    g_board_vm_dac_started = false;
  }
  if (g_board_vm_dac_opened) {
    R_DAC_Close(&g_board_vm_dac_ctrl);
    g_board_vm_dac_opened = false;
  }
  return release_pin(pin);
}

extern "C" bool board_vm_uno_r4_i2c_close(uint8_t bus) {
  I2cSlot *slot = find_i2c_slot(bus);
  if (slot == nullptr) {
    // Not a bus this bridge can start.
    return false;
  }
  if (slot->started) {
    slot->wire->end();
    slot->started = false;
  }
  bool scl = release_pin(slot->scl_pin);
  bool sda = release_pin(slot->sda_pin);
  return scl && sda;
}

extern "C" bool board_vm_uno_r4_spi_close(uint8_t bus) {
  if (bus != kHeaderSpiBus) {
    return false;
  }
  if (g_spi_started) {
    SPI.end();
    g_spi_started = false;
  }
  bool released = true;
  for (uint8_t pin : kHeaderSpiPins) {
    released = release_pin(pin) && released;
  }
  for (uint8_t pin = 0; pin < 32; ++pin) {
    if ((g_spi_cs_pins & (1u << pin)) != 0) {
      if (release_pin(pin)) {
        g_spi_cs_pins &= ~(1u << pin);
      } else {
        released = false;
      }
    }
  }
  return released;
}

