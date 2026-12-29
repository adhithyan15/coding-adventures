---
category: Native extensions & FFI
---

# A new BoardHal method or runtime error kind breaks the NIF crates that sit outside the Rust workspace

BVM22 added `BoardHal` release methods and three `RuntimeErrorKind` variants
on one line of work. The Elixir NIF
(`code/packages/elixir/board_vm/native/board_vm_native`) arrived on another.
The NIF is its own workspace, so no Rust build or test compiled it, and it
stopped building at the merge that brought the two together (442189f022) and
on every commit after it. It was found only when the next change to that
package ran `cargo build`. Neither line of work was broken by itself.

The exhaustive match and the trait impl did their job: they fail the build.
The miss was not building the crates that hold them. After changing a public
trait or enum of a Board VM crate, build every SDK's native crate too
(`grep -rl board-vm- code/packages/*/*/{Cargo.toml,native,ext}`), or run
those packages' BUILD files, after a merge as well as after a change.
