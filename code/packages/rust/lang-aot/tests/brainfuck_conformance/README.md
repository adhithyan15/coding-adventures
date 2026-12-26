# brainfuck-conformance

Spec: [BF08](../../../../../specs/BF08-brainfuck-observable-behaviour.md). Issue #23329.

Every case in `corpus/cases.json` is compiled by the Brainfuck front end and run
on the VM, JIT, Wasm, JVM, CLR, BEAM, LLVM and native engines. stdout bytes,
exit status and trap kind are compared exactly. `ledger.json` records today's
result for every cell, divergences included, with the issue that explains each.

```sh
# check: fails on a regression AND on an unrecorded fix
cargo test -p lang-aot --test brainfuck_conformance -- --nocapture
# record, after a fix (needs every toolchain, on x86-64 Linux)
BRAINFUCK_CONFORMANCE=gen cargo test -p lang-aot --test brainfuck_conformance -- --nocapture
```

The CLR column needs `ilasm` from the `runtime.linux-x64.Microsoft.NETCore.ILAsm`
NuGet package in `~/.nuget/packages` (see the CI workflow's "Install ILAsm" step).
