## 0.1.0 — a pure-BEAM Board VM SDK (BVM04g)

### Added

- **BVM1 bytecode in Elixir.** `Op` encodes and decodes every BVM02
  instruction with binary pattern matching. `Bvm1` reads and writes the module
  container. `Validator` ports the Rust IR validator, checking in the same
  order. `Asm` resolves labels to `s8` branches. No NIF and no Rust.
- **The BVM01 wire protocol.** It includes COBS, CRC-16/CCITT-FALSE, CRC-32,
  protocol and module ULEB128, every payload codec, a bounded
  `StreamDecoder`, and a client `Session` that builds requests and admits
  replies by the BVM01 rules. The whole shared BVM09 corpus passes, with
  byte-exact results: `frames.tsv`, `response-exchanges.tsv`, and the nine
  endpoint rows plus four host rows of `ping-session.tsv`.
- **Transports behind a behaviour.** `Transport.Tcp` uses `:gen_tcp`, with a
  bounded decoder and a whole-frame deadline. `Transport.Fake` adds a
  fault-injecting link: drop, corrupt, reset, garbage, duplicate and forged
  replies.
- **A supervised board.** `Board` is a GenServer whose failure policy is
  "answer what can be answered, crash on ambiguity". It validates a program
  locally against the board's reported capabilities before sending anything.
  `BoardSupervisor` adds restart intensity and escalation.
- **A virtual board.** `Sim` implements the BVM01 endpoint (admission,
  upload with out-of-order chunks, foreground and background runs, STOP,
  RESET_VM, PING). `Sim.Machine` is the interpreter. Its traces match the
  Rust VM event for event.
- **A compile-time DSL.** `use CodingAdventures.BoardVm.Dsl, target: :esp32`
  and `program :name do ... end` turn Elixir syntax into BVM1 bytes while the
  module compiles. Typos, missing capabilities, type errors, more than eight
  locals and out-of-range branches all raise `CompileError` at the offending
  line. `Dsl.compile_ast/3` lowers generated programs at run time.
- **Ordinary Elixir inside programs.**
  - Pipes (`led |> gpio_write(true)`) and counted `for` loops
    (`for _ <- 1..n`, `for k <- n..1//-1`) lower to the VM's own forms.
  - `simulate/2` names effects (`{:gpio_write, 2, true}`).
  - `run/3` takes `background:`, `keep_handles:` and `reset_vm:` instead
    of a flag byte.
  - Board errors carry a `reason` atom (`:handle_not_found`) beside the
    BVM01 code.
  - `Board.start/1` starts a board without linking.
- **Limits against a hostile peer.**
  - TCP sends have a deadline (`send_timeout_ms`), so a peer that stops
    reading cannot block a board process forever.
  - A board advertising less than `min_frame_payload` (32) is refused, so
    it cannot stretch an upload into hours of one-byte chunks.
  - The virtual board clamps RUN budgets and caps its event history.
  - DSL type inference that fails to settle raises `CompileError`, not
    `FunctionClauseError`.
- **The BVM20 workloads** (`mix`, `toggle`, `pulse` and the iteration-latency
  edits), written in the DSL. They are byte-identical to the modules the Rust
  `board-vm-asm` assembles at `0bf2f51b9c4`. Running them reproduces the Rust
  VM traces and instruction counts, and matches a plain-Elixir oracle.
- **Tests:**
  - 343 tests and 7 doctests, with 98% line coverage of the library;
  - a test that runs the README's leading examples;
  - `test_bootstrap` property tests and fuzz campaigns, whose engines were
    checked with negative controls;
  - fault injection from above (bad programs, typos) and from below (link
    faults);
  - a loopback TCP end-to-end test;
  - an Erlang client compiled from `test/support`.

### Known gaps

- No serial transport. Serial needs a port driver or NIF, which this package
  rules out. See the README.
- No network capabilities in the DSL. Their stack effects are known, but they
  have no typed argument list yet.
- No board-to-host messages (`SUBSCRIBE`/`EVENT`/`LOG`). The README lists
  every place where BVM1 or BVM01 forced a less idiomatic API.
