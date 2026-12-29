---
category: Rust
---

# A lock recovered from poison after a caught panic hands the half-changed value to a waiting thread

The Python `sim://` wrapper caught a panic, then dropped the board from its handle table. A thread already waiting on the board's own mutex held a clone of the `Arc`, recovered the poisoned lock with `into_inner`, and ran on the half-changed board. Keep the value in `Mutex<Option<T>>`, take it under the same guard that saw the panic, and read a poisoned lock as closed.
