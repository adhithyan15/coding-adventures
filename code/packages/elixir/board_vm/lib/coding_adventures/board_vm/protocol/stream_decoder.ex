defmodule CodingAdventures.BoardVm.StreamDecoder do
  @moduledoc """
  Cuts a byte stream into wire frames at each `0x00` delimiter.

  TCP and serial deliver bytes in whatever chunks they like: half a frame,
  three frames and a bit, one byte at a time. The decoder keeps the bytes
  that have not yet seen a delimiter and hands out complete wire frames
  (delimiter included) as they appear:

      push(dec, <<0x05, 0x01>>)        -> {[], dec}            # waiting
      push(dec, <<0x02, 0x00, 0x09>>)  -> {[<<5, 1, 2, 0>>], dec}

  Two protections make it safe to point at an untrusted peer:

  * **Bounded buffering.** If `max_wire_bytes` arrive with no delimiter, the
    run is discarded and reported as `{:error, :frame_too_large}`; bytes are
    then dropped until the next delimiter, which resynchronises the stream.
    A peer cannot make the host's buffer grow without limit.
  * **Empty frames are skipped.** A lone `0x00` (from line noise, or a peer
    flushing its delimiter twice) yields nothing rather than an empty frame.
  """

  defstruct buffer: <<>>, max_wire_bytes: 1024, discarding: false

  @type t :: %__MODULE__{buffer: binary(), max_wire_bytes: pos_integer(), discarding: boolean()}

  @doc "A fresh decoder. `max_wire_bytes` bounds one frame, delimiter included."
  @spec new(pos_integer()) :: t()
  def new(max_wire_bytes \\ 1024) when is_integer(max_wire_bytes) and max_wire_bytes > 1,
    do: %__MODULE__{max_wire_bytes: max_wire_bytes}

  @doc """
  Feed bytes. Returns `{events, decoder}` where each event is
  `{:frame, wire_bytes}` or `{:error, :frame_too_large}`, in stream order.
  """
  @spec push(t(), binary()) :: {[{:frame, binary()} | {:error, :frame_too_large}], t()}
  def push(%__MODULE__{} = dec, bytes) when is_binary(bytes), do: scan(dec, bytes, [])

  defp scan(dec, <<>>, events), do: {Enum.reverse(events), dec}

  defp scan(dec, bytes, events) do
    case :binary.match(bytes, <<0>>) do
      :nomatch ->
        append(dec, bytes, events)

      {at, 1} ->
        <<head::binary-size(at), 0, rest::binary>> = bytes
        {events, dec} = complete(dec, head, events)
        scan(dec, rest, events)
    end
  end

  # No delimiter in this chunk: keep it, unless that would exceed the bound.
  defp append(%{discarding: true} = dec, _bytes, events), do: {Enum.reverse(events), dec}

  defp append(dec, bytes, events) do
    buffer = <<dec.buffer::binary, bytes::binary>>

    if byte_size(buffer) >= dec.max_wire_bytes do
      dec = %{dec | buffer: <<>>, discarding: true}
      {Enum.reverse([{:error, :frame_too_large} | events]), dec}
    else
      {Enum.reverse(events), %{dec | buffer: buffer}}
    end
  end

  # A delimiter arrived. The frame is buffer ++ head ++ <<0>>.
  defp complete(%{discarding: true} = dec, _head, events),
    do: {events, %{dec | buffer: <<>>, discarding: false}}

  defp complete(dec, head, events) do
    frame = <<dec.buffer::binary, head::binary>>
    dec = %{dec | buffer: <<>>}

    cond do
      frame == <<>> -> {events, dec}
      byte_size(frame) + 1 > dec.max_wire_bytes -> {[{:error, :frame_too_large} | events], dec}
      true -> {[{:frame, <<frame::binary, 0>>} | events], dec}
    end
  end

  @doc "Bytes buffered while waiting for a delimiter."
  @spec pending(t()) :: non_neg_integer()
  def pending(%__MODULE__{buffer: buffer}), do: byte_size(buffer)
end
