# board-vm-eject

Target-independent eject artifact helpers for Board VM.

This crate packages validated BVM modules with the metadata a board-specific
backend needs when the interactive session is ready to become standalone code.
It does not know about Uno R4, ESP32, Pico, flashing tools, or simulator
internals; those layers consume the artifact and decide whether to embed
bytecode, store it in board flash, or pass it to a later AOT backend.

`build_module_eject_artifact` accepts any already-built BVM module plus the
capability list discovered or inferred by the frontend/compiler. It re-derives
the required capabilities from the BVM module before packaging and rejects
mismatches, keeping frontend-owned metadata thin over the Rust-owned bytecode
contract. The blink helper remains as the MVP program generator, but the generic
builder is the path for REPL sessions and non-JS frontends once they emit
bytecode directly.

Each packaged artifact can produce a compact summary covering program identity,
slot, boot policy, BVM module metadata, CRC, required-capability count, and byte
length. CLI reports and board-specific firmware crates should use that
Rust-owned summary instead of reparsing generated constants or reassembling the
metadata contract themselves.

## Native C ejection and release

`native_c` turns a module into one C function that calls the board's hooks
directly, with no VM. It admits only a program that closes every handle it
opens before it ends, so a run that halts leaves the same pins as the
interpreter's run of the same module.

A run that **faults** does not. When a hook reports an error, the
interpreter releases every handle the run held before it returns (BVM22,
"Run-time faults and release"); the ejected function returns a fault status
and leaves its pins as they are. The firmware that calls it must then call
its fault-stop hook. The divergence is fault-only, it is recorded in BVM22
("As implemented in step 1"), and it stands until migration step 5, which
revisits native ejection. The differential test (`tests/differential.rs`)
injects hook failures, compares the program's part of the two traces, and
checks the interpreter's release on its own: exactly one close for each pin
open at the failure.

## The fast form in the differential test

The differential test also runs each case on BVM25's fast-form host model
(`board-vm-runtime`, feature `fast-model`) and requires the same trace as the
interpreter and the C. `cargo run -p board-vm-eject --example bvm25_corpus`
reports which known programs get a fast image and why the others do not. The
report is checked in, names each program by a hash of its bytes, and
`tests/bvm25_corpus.rs` fails when it is stale; it is
[`bvm25-corpus.txt`](../../../fixtures/board-vm/bvm25-corpus.txt).

