defmodule CodingAdventures.BoardVm.Session do
  @moduledoc """
  The host side of a BVM01 conversation, as pure functions.

  A session is just the next request id. Building a request allocates an id
  (nonzero; `0` is reserved for unsolicited board events) and returns the
  wire bytes; checking a response decides whether it really answers that
  request. No sockets, no processes — the `Board` GenServer owns the I/O and
  calls in here for every decision, so every rule below is testable with
  plain byte strings.

  ## Response admission (BVM01 "Request ID")

  A reply is admitted as a *success* only when its flags are exactly
  `is_response` (`0x02`), its id is the outstanding request's and its type
  is the expected response type. It is a *board error* only when its flags
  are exactly `is_response | is_error_response` (`0x06`), its type is
  `ERROR` and the id inside the error payload matches too. Every other
  combination is a typed protocol error. The checks run in this order
  (pinned by `response-exchanges.tsv`):

  | Check                                   | Failure                                     |
  |-----------------------------------------|---------------------------------------------|
  | outer id = request id                   | `{:request_id_mismatch, expected, actual}`  |
  | not both is_response and response_required | `{:response_flags_mismatch, flags}`      |
  | is_response set                         | `:response_not_marked`                      |
  | error flag ⇒ type `ERROR`               | `{:error_response_wrong_type, type}`        |
  | error flag ⇒ inner id = request id      | `{:error_payload_request_id_mismatch, e, a}`|
  | type `ERROR` ⇒ error flag               | `:error_response_not_marked`                |
  | type = expected                         | `{:unexpected_message, expected, actual}`   |
  """

  import Bitwise

  alias CodingAdventures.BoardVm.{Crc, Frame, Payload}

  defstruct next_request_id: 1

  @type t :: %__MODULE__{next_request_id: 1..0xFFFF}

  @host_name "board-vm-beam"
  @protocol_version 1
  @error_type 0x13

  @doc "A fresh session whose first request id is 1."
  @spec new() :: t()
  def new, do: %__MODULE__{}

  @doc "The host name sent in `HELLO`."
  def host_name, do: @host_name

  @doc """
  Build a request frame. Returns `{request_id, wire_bytes, session}`.
  Requests always carry flags `0x01` (response required).
  """
  @spec request(t(), atom(), binary()) :: {pos_integer(), binary(), t()}
  def request(%__MODULE__{next_request_id: id} = session, type, payload) do
    wire =
      Frame.encode(%{
        flags: Frame.flag_response_required(),
        message_type: Frame.message_type(type),
        request_id: id,
        payload: payload
      })

    # Wrap from 0xFFFF to 1, never to 0.
    next = if id == 0xFFFF, do: 1, else: id + 1
    {id, wire, %{session | next_request_id: next}}
  end

  @doc "`HELLO` offering exactly version 1."
  def hello(session, nonce) do
    payload =
      Payload.encode_hello(%{
        min_version: @protocol_version,
        max_version: @protocol_version,
        host_name: @host_name,
        host_nonce: nonce
      })

    request(session, :hello, payload)
  end

  def caps_query(session), do: request(session, :caps_query, <<>>)
  def stop(session), do: request(session, :stop, <<>>)
  def reset_vm(session), do: request(session, :reset_vm, <<>>)

  @doc "`PING`: `nil` for the legacy empty form, an integer for the four-byte nonce form."
  def ping(session, nil), do: request(session, :ping, <<>>)
  def ping(session, nonce), do: request(session, :ping, Payload.encode_nonce(nonce))

  @doc "The `PROGRAM_BEGIN` description of a module."
  def begin_payload(program_id, module) do
    %{
      program_id: program_id,
      format: 1,
      total_len: byte_size(module),
      program_crc32: Crc.crc32(module)
    }
  end

  def program_begin(session, program_id, module),
    do:
      request(
        session,
        :program_begin,
        Payload.encode_program_begin(begin_payload(program_id, module))
      )

  def program_chunk(session, program_id, offset, bytes) do
    chunk = %{program_id: program_id, offset: offset, bytes: bytes}
    request(session, :program_chunk, Payload.encode_program_chunk(chunk))
  end

  def program_end(session, program_id),
    do: request(session, :program_end, Payload.encode_program_end(%{program_id: program_id}))

  def run(session, program_id, flags, instruction_budget, time_budget_ms) do
    payload =
      Payload.encode_run_request(%{
        program_id: program_id,
        flags: flags,
        instruction_budget: instruction_budget,
        time_budget_ms: time_budget_ms
      })

    request(session, :run, payload)
  end

  @doc """
  The largest `PROGRAM_CHUNK` data size that keeps the payload within the
  board's `max_frame_payload`: the payload is program_id (2) + offset (4) +
  ULEB length + data.
  """
  @spec chunk_size(non_neg_integer()) :: non_neg_integer()
  def chunk_size(max_frame_payload) do
    room = max_frame_payload - 6

    cond do
      room <= 1 -> 0
      room - 1 < 128 -> room - 1
      room - 2 < 16_384 -> room - 2
      true -> room - 3
    end
  end

  @doc """
  Decide whether a decoded response frame answers `request_id` with
  `expected` (a message type name). See the moduledoc for the rules.
  Returns `{:ok, payload}`, `{:board_error, error_map}` or `{:error, reason}`.
  """
  @spec admit(map(), pos_integer(), atom()) ::
          {:ok, binary()} | {:board_error, map()} | {:error, term()}
  def admit(frame, request_id, expected) do
    expected_type = Frame.message_type(expected)
    flags = frame.flags
    is_response = (flags &&& Frame.flag_is_response()) != 0
    is_error = (flags &&& Frame.flag_is_error_response()) != 0
    required = (flags &&& Frame.flag_response_required()) != 0

    cond do
      frame.request_id != request_id ->
        {:error, {:request_id_mismatch, request_id, frame.request_id}}

      is_response and required ->
        {:error, {:response_flags_mismatch, flags}}

      not is_response ->
        {:error, :response_not_marked}

      is_error and frame.message_type != @error_type ->
        {:error, {:error_response_wrong_type, frame.message_type}}

      is_error ->
        board_error(frame.payload, request_id)

      frame.message_type == @error_type ->
        {:error, :error_response_not_marked}

      frame.message_type != expected_type ->
        {:error, {:unexpected_message, expected_type, frame.message_type}}

      true ->
        {:ok, frame.payload}
    end
  end

  defp board_error(payload, request_id) do
    case Payload.decode_error(payload) do
      {:ok, %{request_id: ^request_id} = error} ->
        {:board_error, error}

      {:ok, %{request_id: other}} ->
        {:error, {:error_payload_request_id_mismatch, request_id, other}}

      {:error, reason} ->
        {:error, {:malformed_response, reason}}
    end
  end

  # ---------------------------------------------------------------------------
  # Response identity checks (BVM01 "Host operation response mapping").
  # ---------------------------------------------------------------------------

  @doc "A `HELLO_ACK` must select version 1 and echo the host nonce."
  def check_hello_ack(payload, nonce) do
    case Payload.decode_hello_ack(payload) do
      {:ok, %{selected_version: v}} when v != @protocol_version ->
        {:error, {:unsupported_version, v}}

      {:ok, %{host_nonce: ^nonce} = ack} ->
        {:ok, ack}

      {:ok, %{host_nonce: other}} ->
        {:error, {:hello_nonce_mismatch, nonce, other}}

      {:error, reason} ->
        {:error, {:malformed_response, reason}}
    end
  end

  @doc "Decode a `CAPS_REPORT` into a descriptor map."
  def check_caps_report(payload) do
    case Payload.decode_caps_report(payload) do
      {:ok, report} -> {:ok, report}
      {:error, reason} -> {:error, {:malformed_response, reason}}
    end
  end

  @doc "Upload responses must echo the request exactly."
  def check_echo(:program_begin, payload, expected),
    do: echo(Payload.decode_program_begin(payload), expected, :program_begin)

  def check_echo(:program_chunk, payload, expected),
    do: echo(Payload.decode_program_chunk(payload), expected, :program_chunk)

  def check_echo(:program_end, payload, expected),
    do: echo(Payload.decode_program_end(payload), expected, :program_end)

  defp echo({:ok, same}, same, _step), do: :ok
  defp echo({:ok, other}, _expected, step), do: {:error, {:echo_mismatch, step, other}}
  defp echo({:error, reason}, _expected, _step), do: {:error, {:malformed_response, reason}}

  @doc "Decode a `RUN_REPORT` (the return count is bounded before decoding)."
  def check_run_report(payload) do
    case Payload.decode_run_report(payload) do
      {:ok, report} -> {:ok, report}
      {:error, reason} -> {:error, {:malformed_response, reason}}
    end
  end

  @doc "An empty response payload (RESET_VM, legacy PONG)."
  def check_empty(<<>>), do: :ok
  def check_empty(_), do: {:error, {:malformed_response, :payload_length_mismatch}}

  @doc "A strict four-byte PONG must echo the nonce exactly."
  def check_pong(payload, nonce) do
    case Payload.decode_nonce(payload) do
      {:ok, ^nonce} -> :ok
      {:ok, other} -> {:error, {:pong_nonce_mismatch, nonce, other}}
      {:error, _} -> {:error, {:pong_wrong_payload, byte_size(payload)}}
    end
  end
end
