defmodule CodingAdventures.BoardVm.Session do
  @moduledoc """
  The host side of a BVM01 conversation, as pure functions.

  A session is just the next request id. Building a request allocates an id
  (nonzero; `0` is reserved for unsolicited board events) and returns the
  wire bytes; checking a reply decides whether it really answers that
  request. No sockets, no processes: the `Board` GenServer owns the I/O and
  calls in here for every decision, so every rule below is testable with
  plain byte strings.

  ## Who builds the bytes

  Rust does, through `CodingAdventures.BoardVm.Native`: the frames come from
  the shared `board-vm-language-core` (and `board-vm-host` for `PING` and
  `RESET_VM`), and replies are decoded by its `decode_wire_response`. This
  module holds the request-id counter (Rust's wrap rule: 0xFFFF → 1) and
  applies the session rules below to fields Rust has already decoded. It
  never computes a CRC, a COBS block or a payload layout.

  ## Reply admission (BVM01 "Request ID")

  A reply is admitted as a *success* only when its flags are exactly
  `is_response`, its id is the outstanding request's, and its type is the
  expected reply type. It is a *board error* only when its flags are exactly
  `is_response | is_error_response`, its type is `ERROR`, and the id inside
  the error payload matches too. Every other combination is a typed
  protocol error. The checks run in this order (pinned by
  `response-exchanges.tsv`):

  | Check                                   | Failure                                     |
  |-----------------------------------------|---------------------------------------------|
  | outer id = request id                   | `{:request_id_mismatch, expected, actual}`  |
  | not both is_response and response_required | `{:response_flags_mismatch, flags}`      |
  | is_response set                         | `:response_not_marked`                      |
  | error flag ⇒ type `ERROR`               | `{:error_response_wrong_type, type}`        |
  | error flag ⇒ inner id = request id      | `{:error_payload_request_id_mismatch, e, a}`|
  | type `ERROR` ⇒ error flag               | `:error_response_not_marked`                |
  | type = expected                         | `{:unexpected_message, expected, actual}`   |
  | payload decodes                         | `{:malformed_response, reason}`             |

  These rules are the one piece of BVM01 kept in Elixir. Rust has them only
  inside `board-vm-client`'s blocking exchange, which owns the transport and
  cannot call back into the BEAM, so the BEAM applies them itself, on values
  Rust decoded.
  """

  alias CodingAdventures.BoardVm.Native

  defstruct next_request_id: 1

  @type t :: %__MODULE__{next_request_id: 1..0xFFFF}

  @typedoc """
  A request, as `Native.encode_request/2` takes it.
  """
  @type request ::
          {:hello, binary(), non_neg_integer()}
          | :caps_query
          | :ping
          | :stop
          | :reset_vm
          | {:program_begin, 0..0xFFFF, binary()}
          | {:program_chunk, 0..0xFFFF, non_neg_integer(), binary()}
          | {:program_end, 0..0xFFFF}
          | {:run, 0..0xFFFF, 0..255, non_neg_integer(), non_neg_integer()}

  @typedoc """
  A built request: its id, its wire bytes, the body a correct echo must
  decode to (`nil` when the reply is not an echo), and its payload length.
  """
  @type built :: %{
          request_id: 1..0xFFFF,
          wire: binary(),
          expect: term(),
          payload_len: non_neg_integer()
        }

  @host_name "board-vm-beam"
  @protocol_version 1

  # The NIF's bound on one wire frame: a u16 payload plus header, CRC and
  # COBS overhead fits well inside it.
  @max_wire_bytes 70_000

  @doc "The largest wire frame `decode/1` passes to Rust (70,000 bytes)."
  def max_wire_bytes, do: @max_wire_bytes

  @doc "A fresh session whose first request id is 1."
  @spec new() :: t()
  def new, do: %__MODULE__{}

  @doc "The host name sent in `HELLO`."
  def host_name, do: @host_name

  @doc """
  Build one request frame. Returns `{:ok, built, session}` with the session
  advanced past the id it used, or `{:error, reason}` when Rust refuses the
  values (for example a module larger than a `u32` length can describe).

  A request that is not one of the shapes in `t:request/0`, or that has a
  field out of range (a nonce of -1, a program id of 70,000), comes back as
  `{:error, {:bad_request, request}}`. The NIF signals those with `badarg`,
  as a BIF would; the session turns that into a value so a caller's typo is
  an answer, not a crash.

      iex> s = CodingAdventures.BoardVm.Session.new()
      iex> {:ok, req, s} = CodingAdventures.BoardVm.Session.request(s, :ping)
      iex> {req.request_id, s.next_request_id, :binary.last(req.wire)}
      {1, 2, 0}
  """
  @spec request(t(), request()) :: {:ok, built(), t()} | {:error, term()}
  def request(%__MODULE__{next_request_id: id} = session, request) do
    case encode(id, request) do
      {:ok, %{next_request_id: next} = built} ->
        {:ok, Map.delete(built, :next_request_id), %{session | next_request_id: next}}

      {:error, reason} ->
        {:error, reason}
    end
  end

  defp encode(id, request) do
    Native.encode_request(id, request)
  rescue
    ArgumentError -> {:error, {:bad_request, request}}
  end

  @doc "`HELLO` offering protocol version 1, with this SDK's host name."
  def hello(session, nonce), do: request(session, {:hello, @host_name, nonce})

  @doc """
  The `PROGRAM_CHUNK` that carries as much of `module` from `offset` as fits
  in a payload of `max_payload` bytes.

  The payload layout (program id, offset, a ULEB128 length, the bytes)
  belongs to Rust, so this function does not compute it. It *measures*:
  build a chunk, read the payload length Rust reports, and move the size
  by the difference, down when it overshoots and up when there is room.
  Only the length prefix's width (1 to 3 bytes) can change between tries,
  so this settles on the largest chunk that fits within a few builds.

  Returns `{:ok, built, chunk_bytes, session}`, or
  `{:error, {:frame_payload_too_small, max_payload}}` when not even one
  byte fits.
  """
  @spec program_chunk(t(), 0..0xFFFF, binary(), non_neg_integer(), non_neg_integer()) ::
          {:ok, built(), binary(), t()} | {:error, term()}
  def program_chunk(session, program_id, module, offset, max_payload) do
    remaining = byte_size(module) - offset

    chunk = %{
      session: session,
      id: program_id,
      module: module,
      offset: offset,
      max: max_payload,
      remaining: remaining
    }

    # No chunk carries more data bytes than the payload has room for.
    fit(chunk, min(remaining, max_payload), nil, remaining + 1, 8)
  end

  # `best` is the largest fitting `{size, built, bytes, session}` so far;
  # `too_big` the smallest size known not to fit. Each try either fits
  # exactly, or moves the size by the gap; the tries bound is a backstop.
  defp fit(chunk, size, best, _too_big, tries) when size < 1 or tries == 0,
    do: settle(chunk, best)

  defp fit(chunk, size, best, too_big, tries) do
    bytes = binary_part(chunk.module, chunk.offset, size)

    with {:ok, built, next} <-
           request(chunk.session, {:program_chunk, chunk.id, chunk.offset, bytes}) do
      gap = chunk.max - built.payload_len

      cond do
        # Overshot: shrink by the excess. A size no larger than one that
        # already fits cannot do better than it.
        gap < 0 and best != nil and size + gap <= elem(best, 0) ->
          settle(chunk, best)

        gap < 0 ->
          fit(chunk, size + gap, best, size, tries - 1)

        # Exact, or nothing more to send, or one more byte is known not to fit.
        gap == 0 or size == chunk.remaining or size + 1 >= too_big ->
          {:ok, built, bytes, next}

        # Room to spare: grow by it (the length prefix may widen; if it
        # does, the next try shrinks back).
        true ->
          fit(chunk, min(size + gap, too_big - 1), {size, built, bytes, next}, too_big, tries - 1)
      end
    end
  end

  defp settle(_chunk, {_size, built, bytes, next}), do: {:ok, built, bytes, next}
  defp settle(chunk, nil), do: {:error, {:frame_payload_too_small, chunk.max}}

  @doc """
  Decode one reply frame with Rust. A frame whose COBS, CRC, version or
  length is wrong is `{:error, {:malformed_response, reason}}`.
  """
  @spec decode(binary()) :: {:ok, map()} | {:error, term()}
  def decode(wire) when is_binary(wire) and byte_size(wire) <= @max_wire_bytes do
    case Native.decode_response(wire) do
      {:ok, response} -> {:ok, response}
      {:error, reason} -> {:error, {:malformed_response, reason}}
    end
  end

  # Longer than any BVM01 frame can be (the NIF's bound); a transport
  # configured with a larger max_wire_bytes must not turn a peer's long
  # frame into a NIF badarg that crashes the board process.
  def decode(wire) when is_binary(wire), do: {:error, {:malformed_response, :frame_too_large}}

  # BVM01's error codes as atoms, so a caller can match
  # `{:error, {:board, %{reason: :handle_not_found}}}` instead of 0x0102.
  # A code this table does not know (a newer board, a vendor extension) is
  # `:unknown`; the numeric `code` stays in the error map.
  @error_reasons %{
    0x0001 => :invalid_frame,
    0x0002 => :unsupported_version,
    0x0003 => :unsupported_message,
    0x0004 => :payload_too_large,
    0x0005 => :bad_crc,
    0x0100 => :unsupported_capability,
    0x0101 => :resource_busy,
    0x0102 => :handle_not_found,
    0x0200 => :invalid_program,
    0x0201 => :invalid_bytecode,
    0x0202 => :stack_overflow,
    0x0203 => :stack_underflow,
    0x0204 => :budget_exceeded,
    0x0300 => :storage_unavailable,
    0x0301 => :storage_full,
    0x0400 => :board_fault
  }

  @doc """
  BVM01's name for a board error code, as an atom (`:unknown` for a code
  BVM01 does not define).

      iex> CodingAdventures.BoardVm.Session.error_reason(0x0102)
      :handle_not_found
  """
  @spec error_reason(non_neg_integer()) :: atom()
  def error_reason(code), do: Map.get(@error_reasons, code, :unknown)

  @doc """
  Decide whether a decoded reply answers `request_id` with `expected` (a
  message type atom). See the moduledoc for the rules. Returns
  `{:ok, body}`, `{:board_error, error_map}` or `{:error, reason}`, where
  `body` is the decoded payload map (or the payload length, for a message
  with no structured payload such as `PONG`).
  """
  @spec admit(map(), pos_integer(), atom()) ::
          {:ok, term()} | {:board_error, map()} | {:error, term()}
  def admit(response, request_id, expected) do
    %{request_id: id, message_type: type, flags: flags, body: body} = response

    cond do
      id != request_id ->
        {:error, {:request_id_mismatch, request_id, id}}

      response.is_response and response.response_required ->
        {:error, {:response_flags_mismatch, flags}}

      not response.is_response ->
        {:error, :response_not_marked}

      response.is_error and type != :error ->
        {:error, {:error_response_wrong_type, type}}

      response.is_error ->
        board_error(body, request_id)

      type == :error ->
        {:error, :error_response_not_marked}

      type != expected ->
        {:error, {:unexpected_message, expected, type}}

      true ->
        payload(body)
    end
  end

  defp board_error({:error, %{request_id: request_id} = error}, request_id),
    do: {:board_error, error}

  defp board_error({:error, %{request_id: other}}, request_id),
    do: {:error, {:error_payload_request_id_mismatch, request_id, other}}

  defp board_error({:malformed, reason}, _request_id), do: {:error, {:malformed_response, reason}}

  defp payload({:malformed, reason}), do: {:error, {:malformed_response, reason}}
  defp payload({_kind, body}), do: {:ok, body}

  # ---------------------------------------------------------------------------
  # Identity checks (BVM01 "Host operation response mapping").
  # ---------------------------------------------------------------------------

  @doc "A `HELLO_ACK` must select version 1 and echo the host nonce."
  def check_hello_ack(%{selected_version: v}, _nonce) when v != @protocol_version,
    do: {:error, {:unsupported_version, v}}

  def check_hello_ack(%{host_nonce: nonce} = ack, nonce), do: {:ok, ack}

  def check_hello_ack(%{host_nonce: other}, nonce),
    do: {:error, {:hello_nonce_mismatch, nonce, other}}

  @doc """
  An upload reply must echo its request: its decoded body must equal the
  `expect` Rust computed from the request itself.
  """
  def check_echo(body, %{expect: {step, expected}}) do
    if body == expected, do: :ok, else: {:error, {:echo_mismatch, step, body}}
  end

  @doc "A `PONG` or `RESET_VM` reply to an empty request carries no payload."
  def check_empty(0), do: :ok
  def check_empty(len), do: {:error, {:malformed_response, {:unexpected_payload, len}}}
end
