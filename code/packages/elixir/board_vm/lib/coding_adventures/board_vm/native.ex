defmodule CodingAdventures.BoardVm.Native do
  @moduledoc """
  The native extension: the BEAM's door into the one Board VM implementation.

  Board VM has exactly one implementation of its bytes and its VM, written
  in Rust and shared by every host language. This module loads
  `priv/board_vm_native` (built from `native/board_vm_native` on the
  repository's own `erl-nif-bridge`) and exposes it as ordinary functions:

  | Function | What Rust does |
  |---|---|
  | `assemble/6` | resolves labels, writes the BVM1 module, validates it |
  | `validate/3` | the board's own validation, against exact capability ids |
  | `decode_module/1` | parses a module and decodes every instruction |
  | `stack_effect/1` | one instruction's `{pops, pushes}` |
  | `encode_request/2` | one BVM01 request frame, COBS and CRC included |
  | `decode_response/1` | one BVM01 frame, into maps |
  | `encode_frame/4` | one BVM01 frame of any type (vendor messages, tests) |
  | `sim_*` | a virtual board: the firmware's dispatcher and VM, on a recording HAL |
  | `serial_*` | a serial port, for `Transport.Serial` (the only functions that touch a device) |

  Nothing in Elixir builds or checks those bytes a second time.

  ## Failure modes

  * A term of the wrong shape or out of bounds (a list where a binary
    belongs, a 300 where a `u8` belongs, a list of a million instructions)
    raises `ArgumentError` in the caller, before Rust sees it.
  * A well-shaped value that Rust refuses comes back as `{:error, reason}`.
  * A panic inside the library comes back as `{:error, :native_panic}`;
    `panic_probe/0`, in test builds only, exists so the tests can prove that.
  * Calls whose cost grows with their input, and every call that runs
    bytecode, run on dirty CPU schedulers and cannot stall the normal ones.
    The `serial_*` calls block on a device and run on dirty I/O schedulers.

  Most code should not call this module directly: `Asm`, `Session`,
  `Board`, `Sim` and the DSL wrap it in idiomatic Elixir.
  """

  @on_load :load_nif

  @doc false
  def load_nif do
    path = :coding_adventures_board_vm |> :code.priv_dir() |> Path.join("board_vm_native")
    # load_nif takes the path without its extension; the BEAM appends
    # .so / .dll itself.
    :erlang.load_nif(String.to_charlist(path), 0)
  end

  @doc "Assemble and validate a module; see `CodingAdventures.BoardVm.Asm`."
  def assemble(_items, _max_stack, _flags, _const_pool, _callable_ids, _board_max_stack),
    do: :erlang.nif_error(:not_loaded)

  @doc "Validate a module against callable capability ids and a stack bound."
  def validate(_module, _callable_ids, _board_max_stack), do: :erlang.nif_error(:not_loaded)

  @doc "Parse a module into `%{flags:, max_stack:, code: [instruction], const_pool:}`."
  def decode_module(_module), do: :erlang.nif_error(:not_loaded)

  @doc "`{pops, pushes}` for an instruction or an assembler branch item."
  def stack_effect(_item), do: :erlang.nif_error(:not_loaded)

  @doc "Build one request frame; see `CodingAdventures.BoardVm.Session`."
  def encode_request(_next_request_id, _request), do: :erlang.nif_error(:not_loaded)

  @doc """
  Decode one frame (any frame: replies, and requests too). Returns
  `{:ok, %{request_id:, message_type:, flags:, response_required:,
  is_response:, is_error:, body:, payload:}}`, where `body` is the decoded
  payload (`{:malformed, reason}` when the header is sound and the payload
  is not) and `payload` its raw bytes; or `{:error, reason}` when the
  frame itself is broken (COBS, CRC, version, length).
  """
  def decode_response(_wire), do: :erlang.nif_error(:not_loaded)

  @doc """
  Encode one frame of any type: `{:ok, wire}` or `{:error, reason}`. Hosts
  send the typed requests of `encode_request/2`; this is for vendor
  message types and for building frames no host would send, in tests.
  """
  def encode_frame(_flags, _message_type, _request_id, _payload),
    do: :erlang.nif_error(:not_loaded)

  @doc "A new virtual board resource; see `CodingAdventures.BoardVm.Sim`."
  def sim_new(_opts), do: :erlang.nif_error(:not_loaded)

  @doc "Feed bytes to a virtual board and collect what it wrote back."
  def sim_exchange(_sim, _bytes), do: :erlang.nif_error(:not_loaded)

  @doc "Run the background slices that pass while a request crosses a link."
  def sim_link_time(_sim), do: :erlang.nif_error(:not_loaded)

  @doc "Run one background slice on a virtual board."
  def sim_poll(_sim, _budget), do: :erlang.nif_error(:not_loaded)

  @doc "Set the level a virtual board's `gpio_read` reports for a pin."
  def sim_set_input(_sim, _pin, _high), do: :erlang.nif_error(:not_loaded)

  @doc "Has a virtual board hung on a stuck bus?"
  def sim_hung(_sim), do: :erlang.nif_error(:not_loaded)

  @doc "Press a virtual board's reset button."
  def sim_restart(_sim), do: :erlang.nif_error(:not_loaded)

  @doc """
  Open a serial port: 8N1, no flow control, DTR asserted. Dirty I/O, like
  every `serial_*` function. Programs use `Transport.Serial`, not these.
  """
  def serial_open(_path, _baud), do: :erlang.nif_error(:not_loaded)

  @doc "Discard bytes received and not yet read."
  def serial_clear_input(_port), do: :erlang.nif_error(:not_loaded)

  @doc """
  One write of at most 70,000 bytes, waiting no longer than the timeout:
  `{:ok, written}`, possibly short or 0. `{:error, :busy}`, as from
  `serial_read/3` and `serial_clear_input/1`, when another process is using
  the port.
  """
  def serial_write(_port, _bytes, _timeout_ms), do: :erlang.nif_error(:not_loaded)

  @doc "Up to `max` bytes: `{:ok, <<>>}` when the wait runs out."
  def serial_read(_port, _max, _timeout_ms), do: :erlang.nif_error(:not_loaded)

  @doc "Release the port. Closing a closed port is `:ok`."
  def serial_close(_port), do: :erlang.nif_error(:not_loaded)

  # The three probes below exist only in a library built for tests (the
  # `panic-probe` cargo feature). In a release build the NIF has no such
  # function, and these stubs raise.

  @doc false
  # Make the named serial NIF panic once.
  def serial_panic_arm(_entry), do: :erlang.nif_error(:not_loaded)

  @doc false
  # A deliberate panic inside the library, to test the safety net.
  def panic_probe, do: :erlang.nif_error(:not_loaded)

  @doc false
  # A deliberate panic while a virtual board is locked: the board is
  # poisoned, and every later call on it returns {:error, :sim_poisoned}.
  def sim_poison_probe(_sim), do: :erlang.nif_error(:not_loaded)
end
