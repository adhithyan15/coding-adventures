defmodule CodingAdventures.BoardVm.Frame do
  @moduledoc """
  BVM01 transport frames: the envelope around every message.

  A *raw frame* is a small header, the payload and a CRC:

      version       u8      0x01
      flags         u8      bit 0 response_required, bit 1 is_response,
                            bit 2 is_error_response, bits 3..7 reserved
      message_type  u8      HELLO = 0x01, ... (see `message_types/0`)
      request_id    u16 le  correlates a response with its request
      payload_len   uleb128
      payload       payload_len bytes
      crc16         u16 le  CRC-16/CCITT-FALSE of everything above

  On a byte stream the raw frame is COBS-encoded and followed by `0x00`;
  that is the *wire frame*. The codec here is structural, exactly as BVM01
  says it must be: it checks the version, CRC, reserved flags and length,
  and it does **not** decide what the flags or message type mean — that is
  the session's job (see `CodingAdventures.BoardVm.Session`).

  A decoded frame is a map:

      %{flags: 0x02, message_type: 0x15, request_id: 9, payload: <<...>>}
  """

  import Bitwise

  alias CodingAdventures.BoardVm.{Cobs, Crc, Uleb128}

  @version 1
  @allowed_flags 0b0000_0111

  @message_types %{
    hello: 0x01,
    hello_ack: 0x02,
    caps_query: 0x03,
    caps_report: 0x04,
    program_begin: 0x05,
    program_chunk: 0x06,
    program_end: 0x07,
    run: 0x08,
    run_report: 0x09,
    stop: 0x0A,
    reset_vm: 0x0B,
    store_program: 0x0C,
    run_stored: 0x0D,
    read_state: 0x0E,
    state_report: 0x0F,
    subscribe: 0x10,
    event: 0x11,
    log: 0x12,
    error: 0x13,
    ping: 0x14,
    pong: 0x15
  }

  @doc "Flag bit: the sender expects a correlated response."
  def flag_response_required, do: 0x01
  @doc "Flag bit: this frame is a response."
  def flag_is_response, do: 0x02
  @doc "Flag bit: this response is an error."
  def flag_is_error_response, do: 0x04

  @doc "Message type names and their bytes."
  def message_types, do: @message_types

  @doc """
  The byte for a message type name.

      iex> CodingAdventures.BoardVm.Frame.message_type(:pong)
      0x15
  """
  def message_type(name), do: Map.fetch!(@message_types, name)

  @doc """
  Encode a raw frame (header, payload, CRC). Raises `ArgumentError` for
  reserved flag bits or out-of-range fields; returns the bytes otherwise.
  """
  @spec encode_raw(map()) :: binary()
  def encode_raw(%{flags: flags, message_type: type, request_id: id, payload: payload}) do
    unless is_integer(flags) and flags in 0..255 and (flags &&& ~~~@allowed_flags) == 0,
      do: raise(ArgumentError, "frame flags #{inspect(flags)} set reserved bits")

    unless is_integer(type) and type in 0..255,
      do: raise(ArgumentError, "message type #{inspect(type)} does not fit a byte")

    unless is_integer(id) and id in 0..0xFFFF,
      do: raise(ArgumentError, "request id #{inspect(id)} does not fit u16")

    body = <<@version, flags, type, id::little-16, Uleb128.encode(byte_size(payload))::binary>>
    body = <<body::binary, payload::binary>>
    <<body::binary, Crc.crc16(body)::little-16>>
  end

  @doc """
  Decode a raw frame. The checks run in the Rust codec's order, so a frame
  that is wrong in two ways reports the same error in both languages:

  1. fewer than 8 bytes → `:input_too_short`;
  2. CRC → `:bad_crc`;
  3. version → `{:unsupported_version, v}`;
  4. flags → `{:reserved_flags, bits}` (compression is reserved in v1);
  5. request id / length fields → `:input_too_short`, `:truncated_uleb`,
     `:uleb_overflow`;
  6. declared length ≠ remaining bytes → `:payload_length_mismatch`.
  """
  @spec decode_raw(binary()) :: {:ok, map()} | {:error, term()}
  def decode_raw(bytes) when is_binary(bytes) and byte_size(bytes) < 8,
    do: {:error, :input_too_short}

  def decode_raw(bytes) when is_binary(bytes) do
    body_len = byte_size(bytes) - 2
    <<body::binary-size(body_len), crc::little-16>> = bytes

    if Crc.crc16(body) != crc, do: {:error, :bad_crc}, else: decode_body(body)
  end

  defp decode_body(<<version, _::binary>>) when version != @version,
    do: {:error, {:unsupported_version, version}}

  defp decode_body(<<_, flags, _::binary>>) when (flags &&& ~~~@allowed_flags) != 0,
    do: {:error, {:reserved_flags, flags &&& ~~~@allowed_flags &&& 0xFF}}

  defp decode_body(<<_, flags, type, id::little-16, rest::binary>>) do
    with {:ok, len, payload} <- Uleb128.decode_protocol(rest) do
      if byte_size(payload) == len,
        do: {:ok, %{flags: flags, message_type: type, request_id: id, payload: payload}},
        else: {:error, :payload_length_mismatch}
    end
  end

  defp decode_body(_short), do: {:error, :input_too_short}

  @doc "COBS-encode a raw frame and append the `0x00` delimiter."
  @spec encode_wire(binary()) :: binary()
  def encode_wire(raw) when is_binary(raw), do: <<Cobs.encode(raw)::binary, 0>>

  @doc "Encode a frame map straight to wire bytes."
  @spec encode(map()) :: binary()
  def encode(frame), do: frame |> encode_raw() |> encode_wire()

  @doc """
  Strip the delimiter and COBS-decode a wire frame, giving the raw frame.
  Empty input is `:input_too_short`; a last byte other than zero is
  `:missing_terminator`.
  """
  @spec decode_wire_raw(binary()) :: {:ok, binary()} | {:error, term()}
  def decode_wire_raw(<<>>), do: {:error, :input_too_short}

  def decode_wire_raw(wire) when is_binary(wire) do
    case :binary.last(wire) do
      0 -> Cobs.decode(binary_part(wire, 0, byte_size(wire) - 1))
      _ -> {:error, :missing_terminator}
    end
  end

  @doc "Decode a wire frame all the way to a frame map."
  @spec decode_wire(binary()) :: {:ok, map()} | {:error, term()}
  def decode_wire(wire) do
    with {:ok, raw} <- decode_wire_raw(wire), do: decode_raw(raw)
  end
end
