# jvm-class-machine

A strict in-repo machine for the `.class` files that `iir-to-jvm-class-file`
ships ([LANG110](../../../specs/LANG110-iir-strict-machines.md), milestone M3,
#23609). It loads, verifies and interprets them without a JDK.

## Where it fits

```text
source -> lang-aot -> iir-to-jvm-class-file -> Main.class -+-> real java
                                                           +-> jvm-class-machine
```

It shares no code with the back end: it has its own class-file reader and its
own opcode table, and no dependencies.

`jvm-simulator` is the older, separate crate. It runs raw bytecode for a small
32-bit subset. This crate replaces it for conformance evidence, not for its
other users.

## Usage

```rust,ignore
let class = jvm_class_machine::load(&bytes)?;          // parse + verify
let report = class.run(
    "main",
    "()J",
    &[],
    Host { stdin: &mut input, stdout: &mut out, stderr: &mut err },
    Limits { steps: 50_000_000, memory: 256 << 20, frames: 4096 },
);
```

`load` refuses with `LoadError::Rejected` (the bytes are wrong) or
`LoadError::Unmodelled` (the machine does not know a construct). `run` ends with
`Returned`, `Threw`, `Limit` or `Fault`.

Loading is bounded too. A class file can name 64 KB of text from three bytes of
code and declare 65535 locals, so names are interned (one copy, shared) and
`load_with_limits` takes `LoadLimits { work, memory }`; `load` uses
`LoadLimits::DEFAULT`. A class that needs more ends in `LoadError::Limit`.

## What is covered

- Forms: the committed table `FORMS`. It is every opcode the back end's own
  stack-effect table can emit.
- Library: the committed table `shim_rows()`. The helper rows model
  `helpers/env/*.java`, which `lang-aot`'s harnesses compile for real `java`.

## Limits of the evidence

A pass means our reading of the JVM specification and Java API computes the
expected answer. Real `java` checks that reading (LANG110 §1.4).

- The `println` helper is modelled as writing `\n`. Real `System.out.println`
  writes `\r\n` on Windows, which is out of scope.
- A class outside the hierarchy table used as a target type may be an
  interface, so the answer is `Unmodelled`.
- Unreachable code gets the structural checks but no type check, as HotSpot's
  old verifier does.
- There is no garbage collector: exceeding the memory budget is a `Limit`.
- `frem`, `drem`, `jsr`, `ret`, switches, `iinc`, `monitorenter`, interface and
  dynamic calls, instance methods and class version 50+ are `Unmodelled`.
