defmodule CodingAdventures.BoardVm.Test.LoopbackServer do
  @moduledoc """
  A virtual board behind a real TCP socket on 127.0.0.1, for testing
  `Transport.Tcp` end to end without hardware.

  It listens on an ephemeral port, accepts connections one at a time, and
  hands the bytes it reads to a `Sim` board (the real Rust device, through
  the NIF) and writes back whatever the board answers. `:mode` makes it
  misbehave the way a network peer can:

  * `:normal` — answer every frame;
  * `:silent` — read requests, never answer (a reply that never comes);
  * `:close` — close the connection on the first request;
  * `:flood` — answer with a run of nonzero bytes longer than any frame;
  * `{:trickle, ms}` — send each reply one byte at a time, `ms` apart;
  * `:deaf` — accept the connection and never read from it, so the host's
    sends fill the window and block.
  """

  alias CodingAdventures.BoardVm.{Sim, StreamDecoder}

  # The server cuts the stream into frames itself only so the misbehaving
  # modes can act per request; each whole frame then goes to the board.

  @doc "Start a server; returns `{pid, port}`."
  def start(mode \\ :normal) do
    parent = self()

    pid =
      spawn_link(fn ->
        {:ok, listen} =
          :gen_tcp.listen(0, [
            :binary,
            active: false,
            reuseaddr: true,
            ip: {127, 0, 0, 1},
            recbuf: 4_096
          ])

        {:ok, port} = :inet.port(listen)
        send(parent, {:listening, self(), port})
        accept_loop(listen, mode)
      end)

    receive do
      {:listening, ^pid, port} -> {pid, port}
    after
      2_000 -> raise "loopback server did not start"
    end
  end

  defp accept_loop(listen, mode) do
    case :gen_tcp.accept(listen) do
      {:ok, socket} when mode == :deaf ->
        # Hold the socket open, unread, until the test process ends.
        receive do
          :never -> :gen_tcp.close(socket)
        end

      {:ok, socket} ->
        serve(socket, mode, StreamDecoder.new(1024), Sim.new())
        accept_loop(listen, mode)

      {:error, _} ->
        :ok
    end
  end

  defp serve(socket, mode, decoder, sim) do
    case :gen_tcp.recv(socket, 0) do
      {:ok, bytes} ->
        {events, decoder} = StreamDecoder.push(decoder, bytes)

        sim =
          Enum.reduce_while(events, sim, fn
            {:frame, wire}, sim -> answer(socket, mode, wire, sim)
            {:error, _}, sim -> {:cont, sim}
          end)

        if sim == :closed, do: :ok, else: serve(socket, mode, decoder, sim)

      {:error, _} ->
        :ok
    end
  end

  defp answer(socket, :close, _wire, _sim) do
    :gen_tcp.close(socket)
    {:halt, :closed}
  end

  defp answer(_socket, :silent, _wire, sim), do: {:cont, sim}

  defp answer(socket, :flood, _wire, sim) do
    :gen_tcp.send(socket, :binary.copy(<<0x55>>, 2_000))
    {:cont, sim}
  end

  defp answer(socket, mode, wire, sim) do
    {:ok, %{reply: replies}} = Sim.exchange(sim, wire)

    case mode do
      {:trickle, ms} ->
        for <<byte <- IO.iodata_to_binary(replies)>> do
          Process.sleep(ms)
          :gen_tcp.send(socket, <<byte>>)
        end

      :normal ->
        :gen_tcp.send(socket, replies)
    end

    {:cont, sim}
  end
end
