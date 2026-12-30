# vos-uart-contract

The reduced UART console-driver interface contract for the verified OS program
(VOS-C20c). This package defines the Rust trait and Warrant model. It contains
no production driver.

## Interface

```text
init()                -> State
put(s, byte)          -> (PutReply, State)
on_tx_ready(s)        -> (UartCmd, State)
on_rx(s, byte)        -> (RxReply, State)
get(s)                -> (GetReply, State)
```

Depth-1 TX and RX FIFOs over a 2-bit byte alphabet (values 0..3); a sticky
overrun flag. Bytes outside the reduced alphabet are `OutOfRange` (the X1
shape, like task ids past T - 1); the shipped alphabet is full `u8` (joined
at X2, VOS-D068). A full FIFO refuses `put` with `TxFull` and a full RX queue
reports `RxOverrun` with the flag set: no byte is ever dropped silently.
`on_tx_ready` is the only operation that returns a wire command (`Emit`),
the closed command enum of VOS21.

The safety tier states the deterministic transition relation: every claim
relates an operation to its abstract model (`abs_put`, `abs_tx_ready`,
`abs_rx`, `abs_get`), and every refusal preserves the entire state. Contract-model
lemmas and their semantic mutants are checked by `vos-link check-contract`;
they are not evidence about an implementation. The exact raw binder maximum is
32,768 Bool/U8 assignments (128 states times one byte), below both the VOS04
component budget and the evaluator limit.
