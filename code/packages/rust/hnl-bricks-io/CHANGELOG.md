# Changelog: `hnl-bricks-io`

## 0.1.0

- New crate (ING05 slice B14, #21575): the timing and peripheral brick family.
- `vga_timing`, `vga_timing_module`, `vga_timing_inst`, `VgaTimingCfg`, `VgaAxis`, `VgaTimingOut`:
  generic h/v counters with sync pulses, `active`, `line_end` and `frame_end`; the next state is
  total (an out-of-range counter wraps to 0 at the next line end).
- Module names carry every parameter; hostile parameters are typed errors.
- Pure library: no capability; effect certificate committed.
