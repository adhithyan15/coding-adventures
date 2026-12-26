# clr-il-machine

A strict, dependency-free machine for the **textual CIL** (`.il`) that
`iir-to-cil-bytecode` emits and real `ilasm` assembles. It loads the text,
verifies it and interprets it, so what ships can be executed without .NET
(LANG110, issue #23608).

## Where it sits

```text
IIR ── iir-to-cil-bytecode (il_text.rs) ──> Main.il ──┬──> ilasm ──> dotnet    (real/dotnet)
                                                      └──> clr-il-machine      (sim/clr)
```

`clr-simulator` is different: it runs the encoded method bodies of a second,
narrower emitter. It is not evidence for the text.

## Usage

```rust
use clr_il_machine::{load, Host, Limits};

# fn demo(il: &str) -> Result<(), clr_il_machine::LoadError> {
let program = load(il)?; // parse and verify
let (mut stdin, mut stdout, mut stderr): (&[u8], Vec<u8>, Vec<u8>) = (b"", vec![], vec![]);
let report = program.run(
    Host { stdin: &mut stdin, stdout: &mut stdout, stderr: &mut stderr },
    Limits { steps: 1_000_000, memory: 1 << 24, frames: 1_000 },
);
println!("{:?}", report.outcome);
# Ok(())
# }
```

## What is modelled

| part | content |
|---|---|
| directives | `.assembly [extern]`, `.module`, `.class` (one, static), `.field static`, `.method static`, `.entrypoint`, `.maxstack`, `.locals init`, labels |
| instructions | the table `FORMS` (`src/parse.rs`); each has a result test and a negative test |
| library | the table in `src/shims.rs`: `Console`, `TextWriter`, `TextReader.Peek`, `Stream`, `String`, `Char`, `Double.ToString("R")`, `Int32`/`Int64` parsing, `Math`, `BitConverter`, `Exception(string)` |

Everything else is `LoadError::Unmodelled`. Nothing is skipped or guessed.

## Outcomes

`Completed`, `Threw(message)` (how traps are emitted), `Fault` (a platform
exception, which means a check is missing), `Limit`, `Unmodelled`.

## Known limits

- It models x86-64 CoreCLR on Linux: `\n` newlines and the x86-64 default NaN.
- Non-ASCII console input is modelled only after `InputEncoding` is Latin-1.
- `Math` transcendentals use the host libm.
- An `F` value keeps the width it was made with. Where a JIT would widen a
  `float32` at a control-flow join, the machine does not; the back end leaves
  no float on the stack across a branch.
- `CompareOrdinal`'s undocumented magnitude is modelled for .NET 9 on x86-64.
- No exception handlers, instance fields, user classes or short branches
  (`br.s`): the back end writes none.
- No garbage collector: allocations count against the memory ceiling.
- A pass is a claim about our reading of ECMA-335. `real/dotnet` checks the
  reading; `lang-aot/tests/clr_il_machine_differential.rs` does so directly.
