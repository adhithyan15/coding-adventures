### [Added] Offline constrained Rust compiler selftest

- Snapshot a closed trusted Rust compiler/runtime/sysroot subset and fixed harmless inputs into an offline, read-only, unprivileged build root with bounded output and verified scoped teardown. No candidate source, command or Cargo configuration is accepted.
- Require real rlib compilation, specific type-error refusal and EROFS refusal under an otherwise writable sealed directory. Export diagnostic input/tool/output identities only; compiler authenticity, candidate isolation, artifact/evidence binding and publication qualification remain required. No F13 pass.
