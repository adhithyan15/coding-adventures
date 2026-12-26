# Changelog: `hnl-bricks-bus`

## 0.1.0

- New crate (ING05 slice B-cbus, #23301).
- `cbus4_monitor` (module `cbus4_mon_b<banks>_d<data_w>`): the protocol monitor of the `cbus4`
  bus of ING04 section 5.2: six rules, `bad` this clock and `seen` sticky.  Module and instance
  forms, defined through `NetlistBuilder::define_once`.
- `check_cbus4_slave` and `check_cbus4_master`: the structural checks (a slave answers
  combinationally and drives no master signal; no master output depends on `rdata`).
- Tests: the traffic of real 4004 programs from `intel4004-simulator` replayed through the
  monitor, and planted slaves it rejects.
