# board-vm-ir

Portable bytecode decoding and validation for the Board VM runtime.

This crate intentionally stays `no_std` and allocation-free so firmware targets
can use the same instruction decoder as host-side tests and tools.

Module `code_len` and `const_len` fields are decoded as `u32` ULEB128 values,
then checked for representability as the target's `usize` before range
arithmetic or slicing. An unrepresentable length returns
`ModuleError::LengthOutOfBounds` without truncation. The fifth ULEB byte may
only contain payload bits 0 through 3 and must not continue; other fifth-byte
values return `ModuleError::TruncatedUleb` before they can wrap into a shorter
length.

`collect_required_capabilities` scans decoded calls into a caller-provided slice
without allocation. Host frontends and eject tooling can use it to attach a
module's capability requirements to target-independent artifacts before a
board-specific backend validates or compiles them.

## The signature table

`signature` writes down, once, what every instruction and capability takes off
the stack, what it leaves and how it can fail. `validate` reads its stack
effects; `board-vm-runtime`'s interpreter is checked against every row by
test.

```rust
use board_vm_ir::{signature::{call_signature, FaultCause}, CAP_GPIO_OPEN};

let open = call_signature(CAP_GPIO_OPEN).unwrap();
assert_eq!(open.name, "gpio.open");
assert_eq!(open.operands.len(), 2); // mode on top, then the pin
// A mode above 3 faults with only the mode popped.
assert_eq!(open.faults[0].cause, FaultCause::GpioModeOutOfRange);
assert_eq!(open.faults[0].popped, 1);
// A range fault names its operand and can be tested on a constant.
assert_eq!(open.faults[0].operand, Some(0));
assert_eq!(open.faults[0].cause.admits(4, 64), Some(false));
```

## Source-bound capability evidence

`code/specs/board-vm-ir.warrant` binds the public
`called_capability(Op) -> Option<u16>` classifier. Its tables cover every
`CallU8` operand (256 rows) and every `CallU16` operand (65,536 rows); 17 named,
bounded examples cover the other `Op` constructors. The build checks generated
fixture and harness bytes, runs a fresh evidence manifest against the committed
baseline, and applies isolated source mutants through
`check_board_vm_ir_mutant.py --check`, which is run by both platform BUILD
fronts. The `CallU16`-to-`u8` truncation
mutant fails exactly 65,280 table inputs above 255, while a `Halt => Some(0)`
mutant is caught by the named `none_halt` example.

The shared fresh-manifest controller resolves its temporary parent before
invoking the Rust writer, whose path guard rejects symlinked ancestors. This
keeps the committed-manifest comparison usable with macOS system temp paths.

The `u8_widen_roundtrip` lemma is a Warrant-model property; it does not call the
Rust implementation. The bounded examples and complete call-operand tables do
not establish behavior for every possible `Op` value, bytecode module, or VM
execution path.

Signed branch targets are computed with checked arithmetic relative to the
instruction pointer after the branch instruction. Validation preserves the
end-of-code target and rejects arithmetic underflow, targets beyond the code,
and targets inside instruction operands.
