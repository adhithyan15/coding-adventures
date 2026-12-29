# board-vm-asm

A label-resolving assembler for Board VM BVM1 modules.

Writing bytecode by hand means computing every branch offset yourself, and a
branch's signed 8-bit offset is measured from the end of the branch. This crate
does that bookkeeping: emit `board_vm_ir::Op` values and named labels, and
`Assembler::finish` lays out the code, resolves each branch, writes the module
header, and runs the IR validator on the result.

## Where it fits

```text
host SDK / benchmark workload  ->  board-vm-asm  ->  BVM1 module bytes
                                                    |-> live VM (upload)
                                                    |-> embedded VM (firmware)
                                                    '-> board-vm-eject native_c
```

## Usage

```rust
use board_vm_asm::Assembler;
use board_vm_ir::{CapabilitySet, Op};

let mut asm = Assembler::new();
let top = asm.label();
asm.op(Op::PushU8(3)).op(Op::LocalSet(0));
asm.bind(top);
asm.op(Op::LocalGet(0)).op(Op::PushU8(1)).op(Op::SubU32).op(Op::LocalSet(0));
asm.op(Op::LocalGet(0)).op(Op::NezU32).jump_if_true(top);
asm.op(Op::LocalGet(0)).op(Op::ReturnTop);
let module = asm.finish(2, 0, CapabilitySet::empty(), 8)?;
```

A branch that cannot reach its label in 8 signed bits is reported as
`AsmError::BranchOutOfRange`; offsets never wrap silently.
