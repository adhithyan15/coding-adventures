# Changelog: `hnl-bricks-io`

## 0.5.0

- **Narrower `timer` (B6 security review).** `TIMER_MAX_CNT_W` and `TIMER_MAX_PRE_W` are 10, not 16:
  above 10 bits a flat netlist ranks the counters' unpadded flop names out of bit order.  Netlists
  of the accepted sizes are unchanged.

## 0.4.1

- **Security fix (#23056).** `gpio_module`, `input_sync_module`, `port_latch_module` and `vga_timing_module` (and
`reset_sync`, `timer`, `clock_enable_div`, which each had their own check) now go
  through `NetlistBuilder::define_once`.  A module already under a name they use is reused only if
  it is the circuit they would have built; before, any body under that name was silently
  instantiated, and now it is `BuildError::ModuleExists`.  Netlists of genuine builds are unchanged.

## 0.4.0

- `timer_module` and `clock_enable_div_module` refuse (`ModuleExists`) a module of a name they
  use whose body is not theirs.

- ING05 slice B6 (#21582): `timer`, `timer_module`, `timer_inst`, `TimerCfg`, `TimerIn`, `TimerOut`,
  `TIMER_MAX_CNT_W`, `TIMER_MAX_PRE_W`: a prescaled counter with compare, reload mode and a sticky
  flag (set wins over clear, a write wins over the count).  It instantiates `port-latch` and the
  `up_counter` of `hnl-bricks-mem`.
- `clock_enable_div`, `clock_enable_div_module`, `clock_enable_div_inst`, `ClockEnableDivCfg`,
  `CLOCK_DIV_MAX_W`: one pulse every `div` clocks, `div = 0` never.

## 0.3.0

- ING05 slice B9 (#21584): `reset_sync`, `reset_sync_module`, `reset_sync_inst`, `ResetSyncCfg`,
  `RESET_SYNC_MIN_STAGES`, `RESET_SYNC_MAX_STAGES`: assert a reset at once, release it after
  `stages` clock edges.  `rst_out` cannot drive an asynchronous pin inside one checked netlist
  (VER18 3.5); use it in a wrapper around the chip.
  Recovery and removal times are not claimed: `gate.reset.recovery-removal-met` (proposed).
- Security review: `reset_sync_module` reuses an existing `reset_sync_s<n>` only if it is this
  brick's circuit, and records `BuildError::ModuleExists` otherwise (before, any module of that
  name was instantiated silently).

## 0.2.0

- ING05 slice B4 (#21580): `port_latch`, `input_sync` and `gpio`, each in inline, module and
  instance form (`PortLatchCfg`, `InputSyncCfg`, `GpioCfg`, `GpioIn`, `GpioOut`,
  `PORT_MAX_WIDTH`).  `input_sync` has an `rst` input.
- Depends on `hnl-bricks-mem` (the register of `port_latch`).

## 0.1.0

- New crate (ING05 slice B14, #21575): the timing and peripheral brick family.
- `vga_timing`, `vga_timing_module`, `vga_timing_inst`, `VgaTimingCfg`, `VgaAxis`, `VgaTimingOut`:
  generic h/v counters with sync pulses, `active`, `line_end` and `frame_end`; the next state is
  total (an out-of-range counter wraps to 0 at the next line end).
- Module names carry every parameter; hostile parameters are typed errors.
- Pure library: no capability; effect certificate committed.
