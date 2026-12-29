# board-vm-browser

Native adapter for the first PF-047b implementation stage. It drives the real
Board VM client over an in-process `LoopbackBoard` and returns bounded events
from the recording `FakeHal`. This crate does not yet expose WASM bindings,
start a browser worker, or provide a website.

```rust
use board_vm_browser::BrowserBoard;

let mut board = BrowserBoard::new()?;
let report = board.run_blink(100)?;
assert_eq!(report.stop_open_handles, 0);
board.reset()?;
# Ok::<(), board_vm_browser::DemoError>(())
```

The adapter always runs the fixed onboard LED example through BVM01 upload,
RUN, and STOP frames. Its native observer uses the fixed Blink instruction
budget range 1..=1,000. The budget means "run at least this many": the runtime
checks it only after a sleep returns and at the loop's backward jump, so a run
reports the first such point at or past it (budgets 1 to 8 run 8 instructions,
100 runs 101, 1,000 runs 1,003), and every run holds the LED pin until STOP.
It does not imply browser, WASM, AOT, hosted-page, or
physical-hardware coverage. A run is successful only after the real STOP path
and cleanup complete, including zero open handles; cleanup failure is retained
as failure and is never hidden by event truncation.

The HAL observer retains the first 128 events. Presentation retains at most 24
events and reports `omitted_event_count`, which includes measured HAL drops and
presentation omissions. It never synthesizes dropped detail. Observer reset
preserves the real session token for the actual STOP/close operation; uncertain
or nonconforming state is rejected while cleanup is still attempted.
