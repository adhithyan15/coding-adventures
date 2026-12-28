defmodule CodingAdventures.BoardVm.Crc do
  @moduledoc """
  The two checksums Board VM uses, written bit by bit so they can be read.

  ## CRC-16/CCITT-FALSE — protects every frame

  Think of the frame as one enormous binary number and divide it, using
  carry-less (XOR) arithmetic, by the polynomial `0x1021`
  (x^16 + x^12 + x^5 + 1). The 16-bit remainder is the CRC. One flipped bit
  anywhere changes the remainder, which is how a receiver detects a frame
  damaged on the wire.

  * register starts at `0xFFFF` ("FALSE" names this variant's init/no-xorout);
  * each byte is XORed into the *high* byte of the register;
  * eight times: shift left; if a 1 fell off the top, XOR in `0x1021`.

  Check value (the standard test string): `crc16("123456789") == 0x29B1`.

  ## CRC-32/IEEE — identifies an uploaded module

  `PROGRAM_BEGIN` announces the module's CRC-32 so the board can confirm it
  reassembled the exact bytes. This is the reflected variant (same as zlib
  and Ethernet): init `0xFFFFFFFF`, bits processed least-significant first,
  polynomial `0xEDB88320` (the bit-reverse of `0x04C11DB7`), final inversion.

  Check value: `crc32("123456789") == 0xCBF43926`.
  """

  import Bitwise

  @doc """
      iex> CodingAdventures.BoardVm.Crc.crc16("123456789")
      0x29B1
  """
  @spec crc16(binary()) :: non_neg_integer()
  def crc16(bytes) when is_binary(bytes), do: crc16(bytes, 0xFFFF)

  defp crc16(<<>>, crc), do: crc
  defp crc16(<<byte, rest::binary>>, crc), do: crc16(rest, crc16_byte(bxor(crc, byte <<< 8), 8))

  defp crc16_byte(crc, 0), do: crc

  defp crc16_byte(crc, n) do
    shifted = crc <<< 1 &&& 0xFFFF
    crc16_byte(if((crc &&& 0x8000) != 0, do: bxor(shifted, 0x1021), else: shifted), n - 1)
  end

  @doc """
      iex> CodingAdventures.BoardVm.Crc.crc32("123456789")
      0xCBF43926
  """
  @spec crc32(binary()) :: non_neg_integer()
  def crc32(bytes) when is_binary(bytes), do: bxor(crc32(bytes, 0xFFFF_FFFF), 0xFFFF_FFFF)

  defp crc32(<<>>, crc), do: crc
  defp crc32(<<byte, rest::binary>>, crc), do: crc32(rest, crc32_byte(bxor(crc, byte), 8))

  defp crc32_byte(crc, 0), do: crc

  defp crc32_byte(crc, n) do
    shifted = crc >>> 1
    crc32_byte(if((crc &&& 1) != 0, do: bxor(shifted, 0xEDB8_8320), else: shifted), n - 1)
  end
end
