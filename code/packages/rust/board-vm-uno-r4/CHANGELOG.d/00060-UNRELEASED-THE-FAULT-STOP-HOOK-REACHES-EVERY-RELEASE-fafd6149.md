## Unreleased — the fault-stop hook reaches every release

- `fault_stop` used to call only `release_gpio` (for each header pin with a
  mode) and the matrix release. A backend's `release_gpio` undoes only what
  its own `configure_gpio` drove: on the Uno R4 WiFi PWM backend, only D13.
  So after a failed release on a board with no host, PWM outputs, the DAC
  and every bus stayed driven. It now also calls `release_pwm` for each PWM
  pin, `release_dac` for the DAC pin and the close of every I2C, SPI, UART
  and CAN bus the variant lists, ignoring each failure so the rest still run.
- Tests (`tests/release.rs`): the exact release sequence on both variants;
  every release still attempted when every release fails; and a backend
  whose releases each undo only their own kind ends with nothing driven
  after a program drove every PWM pin, the DAC, the matrix and every bus.
  Negative controls (each loop removed in turn; stopping at the first
  failure) each fail them.
