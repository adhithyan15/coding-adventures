# Changelog: `hnl-bricks-bus`

## Unreleased (B5, #21581)

- `port-decoder` and `mmio-decoder`: `DecoderCfg`, `addr_decoder`, `addr_decoder_module`,
  `addr_decoder_inst`, with typed `DecoderError` refusals (overlap, misalignment, out of range,
  ill-numbered `select`) and the table digest in the module name.
- New dependency: the in-repository `coding_adventures_sha256`.

## 0.1.0

- New crate (ING05 slice B-cbus, #23301).
- `cbus4_monitor` (module `cbus4_mon_b<banks>_d<data_w>`): the protocol monitor of the `cbus4`
  bus of ING04 section 5.2: six rules, `bad` this clock and `seen` sticky.  Module and instance
  forms, defined through `NetlistBuilder::define_once`.
- `check_cbus4_slave` and `check_cbus4_master`: the structural checks (a slave answers
  combinationally, drives no master signal and no same-clock path leads from `wdata` to its
  `rdata`; no same-clock path leads from `rdata` to a master output).  A same-clock path goes
  through gates and through a flip-flop's asynchronous reset or set pins, not through `D`.
- Both checks require every flip-flop to be clocked by the 1-bit input `clk`: a flop on any other
  wire, or on a gated or derived clock, would change within a bus clock where the cone walk does
  not look.
- Both checks refuse `clk` used as data: it may not be in the combinational cone of a slave's
  `rdata` or of a checked master output ("<output> depends on the bus clk as data"), since such
  a value changes partway through a bus clock.  HNLF already refuses this when a flip-flop uses
  `clk`; the new rule covers netlists with no flip-flop.
- Both checks refuse a netlist that is not valid HNLF, and one too large to analyse (more than
  2^20 input bits or 2^23 ids), before allocating for it.
- Both checks refuse more than 64 input ports before looking any port up by name.  A valid
  netlist with `clk`, `rdata` or `wdata` at port index 64 or more gets an error, not a shift
  overflow panic in a debug build.
- Error messages call a dangling clock id "an id out of range (N)", not a cell output, and
  escape a backtick in a port name as `\x60`.
- Tests: the traffic of real 4004 programs from `intel4004-simulator` replayed through the
  monitor, and planted slaves it rejects.

### Known limitations

- The effect certificate's "proved" label is the capability analyzer's wording and is
  repository-wide; it is not a proof of this crate's behaviour.
- `check_cbus4_slave` is cone membership only: it says which inputs can reach `rdata`, never that
  the value is right.  Value correctness comes from the replay against the simulator.
- A slave that reads `wdata` in the right clocks breaks no monitor rule.  `check_cbus4_slave`
  rejects it because `wdata` is in the cone of `rdata` (through gates or an asynchronous flop
  pin), and the replay rejects it by the wrong values it answers.  A value written to a flop's `D`
  and read in a later clock is stored state and is accepted by the shape check.
