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
RUN, and STOP frames. Its native tests use a separate instruction-phase
oracle across every accepted 1–1,000 instruction budget. It simulates no
physical MCU and makes no browser, WASM, AOT, or hosted-page claim.
