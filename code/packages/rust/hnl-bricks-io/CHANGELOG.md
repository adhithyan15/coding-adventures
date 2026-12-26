# Changelog: `hnl-bricks-io`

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
