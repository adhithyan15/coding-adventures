defmodule CodingAdventures.BoardVm.Uleb128 do
  @moduledoc """
  Unsigned LEB128: the variable-length integers in BVM01 payloads and BVM02
  module headers.

  Seven bits of the value per byte, least significant group first; the high
  bit of each byte says "another byte follows":

      300 = 0b10_0101100
          -> 0b1_0101100 (0xAC: low 7 bits, more follows)
             0b0_0000010 (0x02: next 7 bits, last)
          -> <<0xAC, 0x02>>

  Board VM only ever decodes `u32` values, so at most five bytes are
  meaningful, and the fifth may carry only four payload bits (`7 * 4 = 28`,
  `28 + 4 = 32`). Two layers of the stack disagree on how to *name* a fifth
  byte that breaks that rule, and this module keeps both names because the
  conformance corpora pin them:

  * the **protocol** decoder (BVM01, BVM09) says `:uleb_overflow` for too
    many bits or too many bytes, and `:truncated_uleb` only when the input
    ends mid-number;
  * the **module** decoder (BVM02) calls every malformed fifth byte
    `:truncated_uleb`, before folding it into the value.

  Non-minimal spellings that still fit (`<<0x80, 0x00>>` for 0) are accepted
  by both, as the corpus vector `ULEB_NONMINIMAL_ZERO_COMPAT` requires.
  """

  import Bitwise

  @doc """
  Encode a non-negative integer below 2^32 in canonical (shortest) form.

      iex> CodingAdventures.BoardVm.Uleb128.encode(300)
      <<0xAC, 0x02>>
  """
  @spec encode(non_neg_integer()) :: binary()
  def encode(value) when is_integer(value) and value >= 0 and value <= 0xFFFF_FFFF,
    do: encode_loop(value, <<>>)

  def encode(value), do: raise(ArgumentError, "ULEB128 u32 out of range: #{inspect(value)}")

  defp encode_loop(value, acc) when value < 0x80, do: <<acc::binary, value>>

  defp encode_loop(value, acc),
    do: encode_loop(value >>> 7, <<acc::binary, (value &&& 0x7F) ||| 0x80>>)

  @doc """
  Decode with the protocol's rules. Returns `{:ok, value, rest}` or
  `{:error, :truncated_uleb | :uleb_overflow}`.
  """
  @spec decode_protocol(binary()) ::
          {:ok, non_neg_integer(), binary()} | {:error, :truncated_uleb | :uleb_overflow}
  def decode_protocol(bytes), do: protocol_loop(bytes, 0, 0)

  defp protocol_loop(_bytes, _value, shift) when shift >= 35, do: {:error, :uleb_overflow}
  defp protocol_loop(<<>>, _value, _shift), do: {:error, :truncated_uleb}

  defp protocol_loop(<<byte, rest::binary>>, value, shift) do
    chunk = byte &&& 0x7F

    cond do
      shift == 28 and chunk > 0x0F -> {:error, :uleb_overflow}
      (byte &&& 0x80) == 0 -> {:ok, value ||| chunk <<< shift, rest}
      true -> protocol_loop(rest, value ||| chunk <<< shift, shift + 7)
    end
  end

  @doc """
  Decode with BVM02's module-header rules. Returns `{:ok, value, rest}` or
  `{:error, :truncated_uleb}`.
  """
  @spec decode_module(binary()) :: {:ok, non_neg_integer(), binary()} | {:error, :truncated_uleb}
  def decode_module(bytes), do: module_loop(bytes, 0, 0)

  defp module_loop(<<>>, _value, _shift), do: {:error, :truncated_uleb}

  # Byte five: only payload bits 0..3 may be set and it must be the last.
  defp module_loop(<<byte, _::binary>>, _value, 28) when (byte &&& 0xF0) != 0,
    do: {:error, :truncated_uleb}

  defp module_loop(<<byte, rest::binary>>, value, shift) do
    value = value ||| (byte &&& 0x7F) <<< shift

    cond do
      (byte &&& 0x80) == 0 -> {:ok, value, rest}
      shift + 7 >= 32 -> {:error, :truncated_uleb}
      true -> module_loop(rest, value, shift + 7)
    end
  end
end
