---
category: Compiler / VM / language pipeline
---

# A flat image with no symbol table starts at byte 0, so the entry function must be laid out first

`lang-aot` concatenated functions in declaration order for 14 flat `.bin`
targets. Twig declares `main` last, so `(define (f) 7) 42` answered 7 (#23023).
Every test used a single function, where any order is right. Lay the entry out
first, and test a multi-function module whose helper returns a different value,
by running it on a simulator.
