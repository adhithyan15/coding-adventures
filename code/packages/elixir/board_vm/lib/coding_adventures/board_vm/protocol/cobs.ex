defmodule CodingAdventures.BoardVm.Cobs do
  @moduledoc """
  Consistent Overhead Byte Stuffing: how a frame survives a raw byte stream.

  A UART or TCP socket delivers bytes, not messages. Board VM marks the end
  of each frame with a `0x00`, which only works if `0x00` never appears
  *inside* a frame. COBS removes every zero by rewriting the data as blocks.
  Each block starts with a *code* byte: "the next `code - 1` bytes are
  non-zero data, and then (unless the code is `0xFF`) there was a zero":

      data:     11 22 00 33
      blocks:   [03 11 22] [02 33]
                  |          `- 1 data byte, end of input
                  `- 2 data bytes, then an implied 00
      wire:     03 11 22 02 33 00     <- the final 00 is the frame delimiter

  A code of `0xFF` means "254 data bytes and *no* implied zero", which caps
  the overhead at one byte per 254. If garbage arrives, the receiver just
  waits for the next `0x00` and starts over: that is the resynchronisation
  property BVM01 relies on.

  The decoder is strict, as BVM01 requires: a zero byte in a code or data
  position, or a block that runs past the end, is `:invalid_cobs`.
  """

  @doc """
  Encode `data` (any bytes) into COBS form, without the trailing delimiter.

      iex> CodingAdventures.BoardVm.Cobs.encode(<<0x11, 0x22, 0x00, 0x33>>)
      <<0x03, 0x11, 0x22, 0x02, 0x33>>
  """
  @spec encode(binary()) :: binary()
  def encode(data) when is_binary(data), do: encode(data, <<>>, [])

  # `block` holds the data bytes of the block being built (at most 254).
  defp encode(<<>>, block, acc), do: finish([block_bytes(block) | acc])

  defp encode(<<0, rest::binary>>, block, acc), do: encode(rest, <<>>, [block_bytes(block) | acc])

  defp encode(<<byte, rest::binary>>, block, acc) when byte_size(block) == 253 do
    full = <<0xFF, block::binary, byte>>

    # The Rust encoder ends right after a full block that consumes the last
    # input byte, instead of emitting an empty trailing block. Matching it
    # keeps the wire bytes identical.
    if rest == <<>>, do: finish([full | acc]), else: encode(rest, <<>>, [full | acc])
  end

  defp encode(<<byte, rest::binary>>, block, acc), do: encode(rest, <<block::binary, byte>>, acc)

  defp block_bytes(block), do: <<byte_size(block) + 1, block::binary>>

  defp finish(acc), do: acc |> Enum.reverse() |> IO.iodata_to_binary()

  @doc """
  Decode COBS bytes (without the delimiter). Returns `{:ok, data}` or
  `{:error, :invalid_cobs}`.
  """
  @spec decode(binary()) :: {:ok, binary()} | {:error, :invalid_cobs}
  def decode(encoded) when is_binary(encoded), do: decode(encoded, [])

  defp decode(<<>>, acc), do: {:ok, acc |> Enum.reverse() |> IO.iodata_to_binary()}
  defp decode(<<0, _::binary>>, _acc), do: {:error, :invalid_cobs}

  defp decode(<<code, rest::binary>>, acc) do
    len = code - 1

    case rest do
      <<data::binary-size(len), after_block::binary>> ->
        cond do
          :binary.match(data, <<0>>) != :nomatch -> {:error, :invalid_cobs}
          code == 0xFF or after_block == <<>> -> decode(after_block, [data | acc])
          true -> decode(after_block, [<<0>>, data | acc])
        end

      _ ->
        {:error, :invalid_cobs}
    end
  end
end
