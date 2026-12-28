defmodule CodingAdventures.BoardVm.Transport.Serial.ConsoleFilter do
  @moduledoc """
  Removes a firmware's console text from a serial byte stream. Pure: bytes in,
  bytes out, no I/O.

  Some firmware (the BVM20 bench firmware) prints text on the same wire as
  the protocol, each piece ended by a `0x00` byte exactly like a frame:

      #BVM ready\\0  <reply frame>\\0  #BVM done\\0

  A *chunk* is what lies between two `0x00` bytes. A chunk that **contains**
  the prefix is console text and is dropped; every other chunk passes through
  with its terminator, for the frame decoder to judge. "Contains" rather than
  "starts with" because a board that resets when the port opens spits noise
  with no terminator, which arrives glued to the front of the first chunk.

  | chunk (prefix `#BVM`) | result |
  |---|---|
  | `#BVM ready` | dropped |
  | `~~~noise#BVM ready` | dropped |
  | `\\x05\\x01\\x02` | passed |
  | (empty) | dropped silently, counts for nothing |

  The other side of the wire is not trusted, so two limits apply, and passing
  either one is an error that ends the link:

  * a chunk longer than `max_chunk_bytes/0` (65,536), terminated or not;
  * more than `max_discarded/0` (16) console chunks with no other chunk
    between them: a board that only chatters is not answering.

  A protocol frame that happened to contain the prefix bytes would be
  dropped too, so choose a prefix your payloads do not carry.
  """

  @max_chunk_bytes 65_536
  @max_discarded 16

  defstruct [:prefix, buffer: <<>>, discarded: 0]

  @type t :: %__MODULE__{prefix: binary(), buffer: binary(), discarded: non_neg_integer()}
  @type error :: :console_chunk_too_large | :too_many_console_chunks

  @doc "The longest chunk accepted."
  def max_chunk_bytes, do: @max_chunk_bytes

  @doc "The most console chunks in a row before the link is given up."
  def max_discarded, do: @max_discarded

  @doc "True for a usable prefix: 1 to 32 printable ASCII characters."
  def valid_prefix?(prefix),
    do:
      is_binary(prefix) and byte_size(prefix) in 1..32 and
        Enum.all?(:binary.bin_to_list(prefix), &(&1 in 0x20..0x7E))

  @spec new(binary()) :: t()
  def new(prefix), do: %__MODULE__{prefix: prefix}

  @doc """
  Feed received bytes. Returns the bytes of the complete chunks that are not
  console text (terminators included), in order. An unfinished chunk is held
  until its terminator arrives.
  """
  @spec push(t(), binary()) :: {:ok, binary(), t()} | {:error, error()}
  def push(%__MODULE__{} = filter, bytes) when is_binary(bytes), do: scan(filter, bytes, [])

  defp scan(filter, bytes, kept) do
    case :binary.match(bytes, <<0>>) do
      :nomatch ->
        buffer = <<filter.buffer::binary, bytes::binary>>

        if byte_size(buffer) > @max_chunk_bytes,
          do: {:error, :console_chunk_too_large},
          else: {:ok, IO.iodata_to_binary(Enum.reverse(kept)), %{filter | buffer: buffer}}

      {at, 1} ->
        <<head::binary-size(at), 0, rest::binary>> = bytes
        chunk = <<filter.buffer::binary, head::binary>>

        with {:ok, filter, kept} <- judge(%{filter | buffer: <<>>}, chunk, kept),
             do: scan(filter, rest, kept)
    end
  end

  defp judge(_filter, chunk, _kept) when byte_size(chunk) > @max_chunk_bytes,
    do: {:error, :console_chunk_too_large}

  defp judge(filter, <<>>, kept), do: {:ok, filter, kept}

  defp judge(filter, chunk, kept) do
    cond do
      :binary.match(chunk, filter.prefix) == :nomatch ->
        {:ok, %{filter | discarded: 0}, [[chunk, 0] | kept]}

      filter.discarded >= @max_discarded ->
        {:error, :too_many_console_chunks}

      true ->
        {:ok, %{filter | discarded: filter.discarded + 1}, kept}
    end
  end
end
