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

### Removed

- `Op`, `Bvm1`, `Validator`, `Cobs`, `Crc`, `Frame`, `Payload`, `Uleb128`
  and `Sim.Machine`: the second VM and its encoders. Rust owns those bytes
  now.
