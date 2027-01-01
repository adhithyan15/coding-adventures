defmodule CodingAdventures.BoardVm.Transport.Tcp do
  @moduledoc """
  Board VM over TCP with `:gen_tcp` — no native code at all.

  Used for a networked board, or the Rust `board-vm-tcp-server` virtual
  board. The socket is opened in *passive* binary mode: the board process
  asks for bytes when it is waiting for a reply (`:gen_tcp.recv/3` with a
  timeout) instead of having them pushed into its mailbox. That keeps the
  one-request-in-flight rule of BVM01 easy to see: send, then read until a
  frame arrives or the deadline passes.

  Options:

  * `:host` — charlist, string or IP tuple (required);
  * `:port` — integer (required);
  * `:connect_timeout_ms` — default 5,000;
  * `:send_timeout_ms` — how long one send may block on a peer that is not
    reading, default 5,000; on timeout the socket is closed and the send
    fails, which the board process treats as a broken link;
  * `:max_wire_bytes` — frame bound for the `StreamDecoder`, 2..70,000,
    default 1024 (the Rust TCP server's `MAX_WIRE_BYTES`).

  `connect/1` refuses an unknown key with `{:error, {:unknown_option,
  key}}` and a bad value with `{:error, {:bad_option, key, value}}`, before
  any socket opens, so a misspelt `send_timeout_ms` is not silently
  replaced by the default.

  **Plain TCP, no authentication.** BVM01 has no authentication: the HELLO
  nonce correlates replies, it does not authenticate them, and request ids
  start at 1. Anyone on the network path can read the traffic and forge
  replies. Use it on a trusted network or inside a tunnel you trust.

  The deadline for a reply covers the whole frame, not each `recv`: a peer
  that trickles one byte per second cannot hold the board process forever.
  Sends have a deadline too, for a peer that stops reading.
  """

  @behaviour CodingAdventures.BoardVm.Transport

  alias CodingAdventures.BoardVm.StreamDecoder

  @impl true
  def connect(opts) when is_map(opts) do
    with :ok <- check_options(opts) do
      open(opts)
    end
  end

  def connect(opts) when is_list(opts) do
    if Keyword.keyword?(opts),
      do: connect(Map.new(opts)),
      else: {:error, {:bad_option, :opts, opts}}
  end

  def connect(opts), do: {:error, {:bad_option, :opts, opts}}

  defp open(opts) do
    host = host(opts.host)
    timeout = Map.get(opts, :connect_timeout_ms, 5_000)

    # A send needs a deadline as much as a receive does: a peer that stops
    # reading fills its window, and without `send_timeout` `:gen_tcp.send/2`
    # would block the board process forever, out of its supervisor's reach.
    # `send_timeout_close` closes the socket on that timeout, because a frame
    # may have been half sent and the stream can no longer be trusted.
    socket_opts = [
      :binary,
      active: false,
      nodelay: true,
      send_timeout: Map.get(opts, :send_timeout_ms, 5_000),
      send_timeout_close: true
    ]

    case :gen_tcp.connect(host, opts.port, socket_opts, timeout) do
      {:ok, socket} ->
        {:ok,
         %{
           socket: socket,
           decoder: StreamDecoder.new(Map.get(opts, :max_wire_bytes, 1024)),
           ready: []
         }}

      {:error, reason} ->
        {:error, {:connect_failed, reason}}
    end
  end

  # Checked before any socket opens, as values a Board's init reports:
  # {:unknown_option, key} or {:bad_option, key, value}.
  @ranges %{
    port: 1..65_535,
    connect_timeout_ms: 1..3_600_000,
    send_timeout_ms: 1..3_600_000,
    max_wire_bytes: 2..70_000
  }

  defp check_options(opts) do
    with :ok <- check_known(opts),
         :ok <- check_host(opts) do
      Enum.find_value(@ranges, :ok, fn {key, range} -> check_range(opts, key, range) end)
    end
  end

  defp check_known(opts) do
    case Map.keys(opts) -- [:host | Map.keys(@ranges)] do
      [] -> :ok
      [key | _] -> {:error, {:unknown_option, key}}
    end
  end

  # A host name is printable text; an address is a tuple :inet can format.
  # Anything else would crash inside to_charlist or :gen_tcp.connect.
  defp check_host(%{host: host} = opts) do
    if valid_host?(host), do: :ok, else: {:error, {:bad_option, :host, Map.get(opts, :host)}}
  end

  defp check_host(_opts), do: {:error, {:bad_option, :host, nil}}

  # Host names and address literals are ASCII with no spaces; anything
  # else makes :gen_tcp.connect exit with :badarg.
  defp valid_host?(host) when is_binary(host), do: host =~ ~r/\A[\x21-\x7E]{1,253}\z/

  defp valid_host?(host) when is_list(host),
    do:
      List.ascii_printable?(host) and length(host) in 1..253 and
        Enum.all?(host, &(&1 in 0x21..0x7E))

  defp valid_host?(host) when is_tuple(host), do: is_list(:inet.ntoa(host))
  defp valid_host?(_host), do: false

  # :port is required; the rest are optional.
  defp check_range(opts, key, range) do
    case Map.fetch(opts, key) do
      {:ok, value} when is_integer(value) -> if value in range, do: nil, else: bad(key, value)
      {:ok, value} -> bad(key, value)
      :error when key == :port -> bad(:port, nil)
      :error -> nil
    end
  end

  defp bad(key, value), do: {:error, {:bad_option, key, value}}

  defp host(host) when is_binary(host), do: String.to_charlist(host)
  defp host(host), do: host

  @impl true
  def send_frame(state, wire) do
    case :gen_tcp.send(state.socket, wire) do
      :ok -> {:ok, state}
      {:error, reason} -> {:error, {:send_failed, reason}}
    end
  end

  @impl true
  def recv_frame(%{ready: [frame | rest]} = state, _timeout_ms),
    do: {:ok, frame, %{state | ready: rest}}

  def recv_frame(state, timeout_ms) do
    deadline = System.monotonic_time(:millisecond) + timeout_ms
    await(state, deadline)
  end

  defp await(state, deadline) do
    remaining = max(deadline - System.monotonic_time(:millisecond), 0)

    with {:ok, bytes} <- recv(state.socket, remaining) do
      {events, decoder} = StreamDecoder.push(state.decoder, bytes)
      state = %{state | decoder: decoder}

      case Enum.find(events, &match?({:error, _}, &1)) do
        {:error, reason} ->
          {:error, reason}

        nil ->
          case Enum.map(events, fn {:frame, f} -> f end) do
            [] -> await(state, deadline)
            [frame | rest] -> {:ok, frame, %{state | ready: rest}}
          end
      end
    end
  end

  defp recv(_socket, 0), do: {:error, :timeout}

  defp recv(socket, remaining) do
    case :gen_tcp.recv(socket, 0, remaining) do
      {:ok, bytes} -> {:ok, bytes}
      {:error, :timeout} -> {:error, :timeout}
      {:error, :closed} -> {:error, :closed}
      {:error, reason} -> {:error, {:recv_failed, reason}}
    end
  end

  @impl true
  def close(%{socket: socket}) do
    _ = :gen_tcp.close(socket)
    :ok
  end
end
