## Unreleased — `load_byte` / `store_byte` check their bounds (#22958)

### Security

- `load_byte` and `store_byte` computed `ptr + offset` and used it unchecked, so a program whose index left its buffer (a Brainfuck pointer is enough) read or wrote arbitrary process memory. Both now compare the index, unsigned, against the size gc-core records before the block, and raise `Trap.Bounds` through `__twig_trap` outside `0 <= offset < len`. A null buffer (`alloc_bytes 0`) has no legal index. A trapping store writes nothing.

