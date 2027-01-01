## Unreleased — shared scaffolding for four more engines (BVM21a N0)

- Every build script runs with the network denied by the OS (`nonet.sh`,
  macOS `sandbox-exec`); it exits if the sandbox cannot be set up.
- A result outside the row's integer range faults the trial
  (`core/bench_result.h`) in the MicroPython and Espruino bindings; it was
  cut to 32 bits before.
- Boot lines name the core; hosted builds add their width and send
  `load_cycles`; the Pico reports its three XIP registers, which now gate a
  comparison in place of the second stage's hash.
- Sweeps flash the controls first and measure nothing unless each is refused.
- `compare_interp.py` admits a mode only if its digest equals Board VM
  live's and the oracle's, records the Board VM run it used, and prints
  core, dispatch placement, call region and load cycles.
- Runs made before this change cannot be compared by the new
  `compare_interp.py`: they have no core, controls or placement.
- Shared hosted-engine sweep, source intake and script embedder
  (`interp/hosted_sweep.py`, `hosted_build.sh`, `script_module.py`).
