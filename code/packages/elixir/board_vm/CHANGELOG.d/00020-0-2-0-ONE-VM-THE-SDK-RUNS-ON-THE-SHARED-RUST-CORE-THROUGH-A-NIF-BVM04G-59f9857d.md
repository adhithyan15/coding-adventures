## 0.2.0 — one VM: the SDK runs on the shared Rust core through a NIF (BVM04g)

There is one Board VM, and it is the Rust one. The pure-Elixir interpreter,
encoder and validator are gone; the SDK now reaches the shared Rust crates
through its own NIF, and Elixir keeps the API, the DSL, supervision and
typo-safe errors.

### Added

- **`native/board_vm_native`**, a Rust NIF on `erl-nif-bridge` over
  `board-vm-asm`, `-device`, `-host`, `-ir`, `-language-core`, `-protocol`
  and `-runtime`. It has 13 functions. Every input is bounded and
  range-checked, so bad terms are `ArgumentError`. Every call runs under
  `catch_unwind`, so a panic is `{:error, :native_panic}`. Assembly,
  validation, decoding and every virtual-board exchange run on dirty CPU
  schedulers.
- **A virtual board that is the firmware.** `Sim` wraps `board-vm-device`
  and `board-vm-runtime` on a recording HAL, as a NIF resource: `exchange/2`,
  `poll/2` for background runs, `set_input/3`. A board that panicked while
  locked is refused from then on.
- `Native.encode_frame/4`, for vendor message types and test frames.
- `Session.request/2` reports `payload_len` and the echo `expect`ed back.
  `program_chunk/5` sizes chunks by measuring and always sends the largest
  chunk that fits.
- Background-run faults name the runtime's fault kind and offset:
  `{:runtime, :stack_underflow, ip}`.
- Tests:
  - the NIF's promises: a junk-term matrix over every argument, panic and
    poison probes, 5,000 boards freed, scheduler-time measurements with an
    Elixir negative control, and 64 concurrent callers;
  - foreground and background runs must agree;
  - new properties and fuzz targets through Rust;
  - Rust NIF coverage, measured with an instrumented build.

### Changed

- `simulate/2` takes `inputs: %{pin => high?}` instead of a `read_level`
  callback, because a NIF cannot call back into the BEAM. Pull-up pins read
  high unless set.
- `Board.ping/2` sends only the empty PING; `nonce:` is now an unknown
  option.
- Every `Board` call refuses options it does not take, with
  `{:error, {:unknown_option, key}}`. A `:nonce` function returning a
  non-u32 stops `init` with `{:bad_option, :nonce, value}`.
- `Session.request/2` returns `{:error, {:bad_request, request}}` instead of
  raising for a malformed request.
- `Capability` no longer carries stack effects; `Asm.stack_effect/1` asks
  Rust.
- `Asm.validate/3` and `Asm.disassemble/1` take module binaries.
  Malformed modules are `{:error, {:module, reason}}`.
- A corrupted reply is `{:malformed_response, :bad_crc}`.
- `required_capabilities.json` declares `ffi` load and call of
  `board_vm_native`.

### Security

Six review rounds over the native route. One finding was MEDIUM, and the
rest were LOW and INFO. All are fixed here, each with a regression test:

- A module over the NIF's 1 MiB bound crashed the `Board` process (MEDIUM).
  `upload/4` and `load_and_run/3` now refuse it in the caller with
  `{:bad_option, :module, {:too_large, n}}`, naming the size and not the
  bytes.
- `Capability.dsl_name/1` no longer creates atoms at run time. Names are
  computed from the table at compile time, and an unknown name is `nil`.
- `Board` start options and `Transport.Tcp` options are allow-listed and
  range-checked before any link opens. `simulate/2` raises on unknown
  options.
- `Session.decode/1` reports a frame over 70,000 bytes as
  `{:malformed_response, :frame_too_large}`, and `max_wire_bytes` is capped
  at 70,000.
- `Asm.assemble/2` raises the documented `ArgumentError` for an improper
  list.
- Round 2: a module larger than the board's advertised
  `max_program_bytes` still reached the board, failed mid-upload and
  stopped the process (MEDIUM). `upload/4` and `load_and_run/3` now refuse
  it, and any module the board would refuse, before sending a byte.
- `:call_timeout` is validated. `Transport.Tcp.connect/1` refuses
  non-keyword options and hosts that would crash `:gen_tcp`. `simulate/2`
  raises `ArgumentError`, not `MatchError`, for oversized modules, too many
  inputs and board refusals during an upload. The Fake link fails a read
  whose batch holds an error after a good frame.
- Round 3 (no MEDIUM or above): `max_wire_bytes` starts at 2, the frame
  decoder's own minimum. `Tcp` host names must be printable ASCII without
  spaces (others made `:gen_tcp` exit with `:badarg`). `:call_timeout` is
  capped at Erlang's receive limit. `BoardSupervisor` refuses unknown
  options. A missing transport module, a Fake link without `:link` and a
  non-atom `:name` are option errors. `Asm.assemble/2`, `Asm.validate/3`
  and `simulate/2` raise `ArgumentError` for wrong shapes.
  `Board.format_status/1` redacts module bytes from the last message.
- Round 4 (no MEDIUM or above): `format_status/1` also redacts the `:sys`
  debug log, and the docs say which copies it cannot reach. An improper
  charlist host, a Fake link nobody holds, and a bad `BoardSupervisor` or
  `{:via, ...}` name return option errors. `Asm.validate/3` takes any
  `Enumerable` again, and Fake accepts `{:global, _}` and `{:via, ...}`
  links.
- Round 5 (no MEDIUM or above): Fake checks a link name with
  `Board.valid_name?/1` and turns any failure to reach it into
  `{:bad_option, :link, _}`. `false`, `true` and `:undefined` are not
  names. Structs and non-stream functions given where options, inputs or
  capability ids belong raise `ArgumentError`.
- The virtual board caps `max_instruction_budget` at 100,000,000 and
  `max_events` at 1,000,000. An exchange stops serving once the RUN budgets
  it admitted reach the cap.
- `encode_request`, `decode_response` and `sim_poison_probe` run on dirty
  schedulers. A peer's 65 KB report could hold a normal scheduler for
  about 5 ms.
- The NIF crate builds with `--locked`.

### Removed

- `Op`, `Bvm1`, `Validator`, `Cobs`, `Crc`, `Frame`, `Payload`, `Uleb128`
  and `Sim.Machine`: the second VM and its encoders. Rust owns those bytes
  now.
