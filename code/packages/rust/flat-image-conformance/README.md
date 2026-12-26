# flat-image-conformance

Tests only, not published. It checks that the flat `.bin` images `lang-aot`
writes for bare machines start executing in `main`
([#23023](https://github.com/adhithyan15/coding-adventures/issues/23023)) and
halt when `main` returns
([#23041](https://github.com/adhithyan15/coding-adventures/issues/23041),
[#23054](https://github.com/adhithyan15/coding-adventures/issues/23054)).

## Where it fits

```text
Twig / IIR -> lang-aot (flat image) -> in-repo simulator -> register value
```

A flat image has no symbol table, so the CPU starts at byte 0. Each test builds
a module whose helper returns a different value from `main`, runs the bytes on
the target's simulator and expects `main`'s value. GE-225 is checked for layout
only, because its simulator cannot run the encoder's output.

It is a separate crate so that a simulator change re-runs this suite alone, not
all of `lang-aot`'s tests. `lang-aot` changes still run it, as a dependent.

RV32I is linked differently: byte 0 is a stub that calls `main` and halts. Its
tests load the image with no `run_binary` return trampoline, and count the
writes to a global.

## Usage

```bash
cargo test -p flat-image-conformance
```
