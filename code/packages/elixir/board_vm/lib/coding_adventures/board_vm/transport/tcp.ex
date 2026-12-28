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
  * `:max_wire_bytes` — frame bound for the `StreamDecoder`, default 1024
    (the Rust TCP server's `MAX_WIRE_BYTES`).

  The deadline for a reply covers the whole frame, not each `recv`: a peer
  that trickles one byte per second cannot hold the board process forever.
  """

  @behaviour CodingAdventures.BoardVm.Transport

  alias CodingAdventures.BoardVm.StreamDecoder

  @impl true
  def connect(opts) do
    opts = Map.new(opts)
    host = opts |> Map.fetch!(:host) |> host()
    port = Map.fetch!(opts, :port)
    timeout = Map.get(opts, :connect_timeout_ms, 5_000)

    case :gen_tcp.connect(host, port, [:binary, active: false, nodelay: true], timeout) do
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
