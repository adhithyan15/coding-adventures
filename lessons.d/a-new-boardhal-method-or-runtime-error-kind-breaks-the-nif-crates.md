---
category: Native extensions & FFI
---

# A new BoardHal method or runtime error kind breaks the NIF crates that sit outside the Rust workspace

BVM22 step 1 added `BoardHal` release methods and three `RuntimeErrorKind`
variants. `code/packages/elixir/board_vm/native/board_vm_native` is its own
workspace, so no Rust build or test there compiled it, and it stopped
building on that commit and every one stacked on it. It was found only when
the next change to that package ran `cargo build`.

The exhaustive match and the trait impl did their job: they fail the build.
The miss was not building the crates that hold them. After changing a public
trait or enum of a Board VM crate, build every SDK's native crate too
(`grep -rl board-vm- code/packages/*/*/{Cargo.toml,native,ext}`), or run
those packages' BUILD files.
