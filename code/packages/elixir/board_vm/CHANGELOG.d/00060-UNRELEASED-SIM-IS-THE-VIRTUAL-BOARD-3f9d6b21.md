## Unreleased — `Sim` is the shared virtual board (BVM26 F2d)

The NIF's own recording HAL (`SimHal`) is gone. `Sim` now holds
`board-vm-virtual`: the firmware's dispatcher, interpreter and HAL adapter
over fake peripherals, the same board `sim://` is. The old HAL had also
stopped compiling against BVM22's release methods.

Added

- `Sim.new/1` takes `:profile` (`:esp32`, the default, `:uno_r4_wifi`,
  `:pico`, `:pico_w`) or `:scenario`, text that wires parts and injects
  faults. Profiles and the scenario parser are the Rust crate's; a refused
  scenario raises with its line.
- `Sim.hung?/1` and `Sim.restart/1`.
- The NIFs `sim_hung` and `sim_restart`; `sim_new` runs on a dirty CPU
  scheduler. A profile name is measured (32 bytes) and a scenario (16 KiB)
  before either is read.

Behaviour that changed

- The board is `esp32-devkit-v1` / `board-vm-esp32`, not `beam-sim` /
  `board-vm-device`: 8,192 program bytes (was 4,096), 16 handles (was 8).
- A pin nobody holds reads as its pull says, and **as noise with no pull**
  (was low).
- `Sim.set_input/3` returns `{:error, :no_such_pin}` past pin 47, or
  `{:error, :pin_refused}` over a scenario fault; `:too_many_inputs` is gone.
- A run that ends releases what it left open, so `events` gains
  `{:gpio_close, pin}` for those pins (BVM22).
- A background run's first slice runs to the first backward jump, and a
  foreground budget is checked there too (the toggle workload given 100
  instructions reports 104).
- Background-run errors can also be `:entry_depth_mismatch`,
  `:cleanup_failed` or `:cleanup_pending`.
