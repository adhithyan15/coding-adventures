## Unreleased — admitted programs never stop on a stack error

- New test `tests/admitted_programs.rs`. It generates 200,000 random programs
  over every instruction but `PUSH_BYTES`, keeps those `board_vm_ir::validate`
  admits, and runs each on a fresh runtime. None may stop with `StackOverflow`
  or `StackUnderflow`.
- It checks two things at once:
  - the validator's path rule;
  - that the validator's stack-effect table (`board_vm_ir::stack_effect`) still
    matches what each handler and capability really pops and pushes. Those are
    two hand-kept tables.
- Negative controls:
  - with the validator's path rule disabled, an admitted program underflows at
    case 12;
  - with `DUP` declared as not growing the stack, one overflows at case 3,893.
