# Changelog: `hnl-bricks-bus`

## 0.1.0

- New crate (ING05 slice B-cbus, #23301).
- `cbus4_monitor` (module `cbus4_mon_b<banks>_d<data_w>`): the protocol monitor of the `cbus4`
  bus of ING04 section 5.2: six rules, `bad` this clock and `seen` sticky.  Module and instance
  forms, defined through `NetlistBuilder::define_once`.
- `check_cbus4_slave` and `check_cbus4_master`: the structural checks (a slave answers
  combinationally, drives no master signal and its `rdata` does not depend on `wdata`; no master
  output depends on `rdata`).
- Tests: the traffic of real 4004 programs from `intel4004-simulator` replayed through the
  monitor, and planted slaves it rejects.

### Known limitations

- The effect certificate's "proved" label is the capability analyzer's wording and is
  repository-wide; it is not a proof of this crate's behaviour.
- `check_cbus4_slave` is cone membership only: it says which inputs can reach `rdata`, never that
  the value is right.  Value correctness comes from the replay against the simulator.
- A slave that reads `wdata` in the right clocks breaks no monitor rule; only the structural check
  and the replay reject it.
