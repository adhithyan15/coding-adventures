## Unreleased - compact putchar GC root

Save live values in Y slots and compact the character into x0 before reserving
its list cell. Scan only that initialized X root, avoiding uninitialized or
clobbered registers exposed by the Linux Brainfuck byte-sweep CI crash.

