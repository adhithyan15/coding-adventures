defmodule CodingAdventures.BoardVm.TcpTest do
  # Transport.Tcp end to end against a virtual board on 127.0.0.1. These
  # tests open loopback sockets only; no serial or USB device is touched.
  use ExUnit.Case, async: true
  @moduletag :capture_log

  alias CodingAdventures.BoardVm.{Board, Native, Session, Workloads}
  alias CodingAdventures.BoardVm.Test.LoopbackServer
  alias CodingAdventures.BoardVm.Transport.Tcp

  defp ping_wire do
    {:ok, %{wire: wire}, _} = Session.request(Session.new(), :ping)
    wire
  end

  test "a Board drives the virtual board over TCP" do
    {_server, port} = LoopbackServer.start()

    {:ok, board} =
      Board.start_link(transport: {Tcp, host: "127.0.0.1", port: port})

    assert Board.ping(board) == :ok
    assert {:ok, %{returns: [u32: 991_168_396]}} = Board.load_and_run(board, Workloads.mix())
    GenServer.stop(board)
  end

  test "options are checked before any socket opens" do
    for {opts, expected} <- [
          {[host: "127.0.0.1", port: 1, send_timout_ms: 5], {:unknown_option, :send_timout_ms}},
          {[host: "127.0.0.1", port: 1, max_wire_bytes: 70_001],
           {:bad_option, :max_wire_bytes, 70_001}},
          {[host: "127.0.0.1", port: 1, send_timeout_ms: :infinity],
           {:bad_option, :send_timeout_ms, :infinity}},
          {[host: "127.0.0.1", port: 0], {:bad_option, :port, 0}},
          {[host: "127.0.0.1"], {:bad_option, :port, nil}},
          {[port: 1], {:bad_option, :host, nil}}
        ] do
      assert Tcp.connect(opts) == {:error, expected}, inspect(opts)
    end

    assert Board.start(transport: {Tcp, host: "127.0.0.1", port: 1, x: 1}) ==
             {:error, {:unknown_option, :x}}

    # Shapes that used to raise inside init (a restart loop under a
    # supervisor) are option errors now.
    assert Tcp.connect(:foo) == {:error, {:bad_option, :opts, :foo}}
    assert Tcp.connect([:x]) == {:error, {:bad_option, :opts, [:x]}}

    # max_wire_bytes 1 cannot hold a frame and its delimiter.
    assert Tcp.connect(host: "127.0.0.1", port: 1, max_wire_bytes: 1) ==
             {:error, {:bad_option, :max_wire_bytes, 1}}

    # Non-ASCII and spaced names made :gen_tcp.connect exit with :badarg.
    improper = [?a | ?b]

    for host <- [
          {1, 2},
          <<255>>,
          "",
          ~c"",
          [0x1F600],
          42,
          "é",
          "☃.example",
          ~c"a b",
          "a b",
          improper
        ] do
      assert Tcp.connect(host: host, port: 1) == {:error, {:bad_option, :host, host}}
    end

    assert Board.start(transport: {Tcp, :foo}) == {:error, {:bad_option, :opts, :foo}}
  end

  test "host may be a charlist or an address tuple" do
    {_server, port} = LoopbackServer.start()
    assert {:ok, link} = Tcp.connect(host: ~c"127.0.0.1", port: port)
    assert :ok = Tcp.close(link)
    assert {:ok, link} = Tcp.connect(%{host: {127, 0, 0, 1}, port: port})
    assert :ok = Tcp.close(link)
  end

  test "a reply trickled one byte at a time is reassembled" do
    {_server, port} = LoopbackServer.start({:trickle, 1})
    {:ok, link} = Tcp.connect(host: "127.0.0.1", port: port)
    {:ok, link} = Tcp.send_frame(link, ping_wire())
    assert {:ok, reply, _link} = Tcp.recv_frame(link, 2_000)
    assert {:ok, %{message_type: :pong}} = Native.decode_response(reply)
  end

  test "the deadline covers the whole frame, not each read" do
    {_server, port} = LoopbackServer.start({:trickle, 30})
    {:ok, link} = Tcp.connect(host: "127.0.0.1", port: port)
    {:ok, link} = Tcp.send_frame(link, ping_wire())
    assert Tcp.recv_frame(link, 60) == {:error, :timeout}
  end

  test "frames that arrive together are handed out one at a time" do
    {_server, port} = LoopbackServer.start()
    {:ok, link} = Tcp.connect(host: "127.0.0.1", port: port)
    {:ok, %{wire: a}, s} = Session.request(Session.new(), :ping)
    {:ok, %{wire: b}, _} = Session.request(s, :ping)
    {:ok, link} = Tcp.send_frame(link, [a, b])
    Process.sleep(50)
    assert {:ok, first, link} = Tcp.recv_frame(link, 1_000)
    assert {:ok, second, _link} = Tcp.recv_frame(link, 1_000)
    assert {:ok, %{request_id: 1}} = Native.decode_response(first)
    assert {:ok, %{request_id: 2}} = Native.decode_response(second)
  end

  test "a peer that stops reading cannot block a send forever" do
    {_server, port} = LoopbackServer.start(:deaf)
    {:ok, link} = Tcp.connect(host: "127.0.0.1", port: port, send_timeout_ms: 100)
    # The driver queues one send whole; once its queue is over the high
    # watermark the *next* send waits for a window the peer never opens.
    # Without a send timeout that wait is forever.
    frame = :binary.copy(<<1>>, 1024 * 1024)
    started = System.monotonic_time(:millisecond)
    assert send_big_until_error(link, frame, 64) == {:error, {:send_failed, :timeout}}
    assert System.monotonic_time(:millisecond) - started < 5_000
  end

  defp send_big_until_error(_link, _frame, 0), do: :never_blocked

  defp send_big_until_error(link, frame, n) do
    case Tcp.send_frame(link, frame) do
      {:ok, link} -> send_big_until_error(link, frame, n - 1)
      error -> error
    end
  end

  test "silence, a closed connection and a flood are errors" do
    {_server, port} = LoopbackServer.start(:silent)
    {:ok, link} = Tcp.connect(host: "127.0.0.1", port: port)
    {:ok, link} = Tcp.send_frame(link, ping_wire())
    assert Tcp.recv_frame(link, 50) == {:error, :timeout}

    {_server, port} = LoopbackServer.start(:close)
    {:ok, link} = Tcp.connect(host: "127.0.0.1", port: port)
    {:ok, link} = Tcp.send_frame(link, ping_wire())
    assert Tcp.recv_frame(link, 1_000) == {:error, :closed}
    assert {:error, {:send_failed, _}} = send_until_error(link, 20)

    {_server, port} = LoopbackServer.start(:flood)
    {:ok, link} = Tcp.connect(host: "127.0.0.1", port: port, max_wire_bytes: 64)
    {:ok, link} = Tcp.send_frame(link, ping_wire())
    assert Tcp.recv_frame(link, 1_000) == {:error, :frame_too_large}
  end

  test "a refused connection and a Board that cannot connect" do
    # Bind and close a listener: its port is now very likely refused.
    {:ok, l} = :gen_tcp.listen(0, ip: {127, 0, 0, 1})
    {:ok, port} = :inet.port(l)
    :gen_tcp.close(l)

    assert {:error, {:connect_failed, _}} =
             Tcp.connect(host: "127.0.0.1", port: port, connect_timeout_ms: 500)

    assert {:error, {:board_link_failed, {:connect_failed, _}}} =
             GenServer.start(Board, transport: {Tcp, host: "127.0.0.1", port: port})
  end

  defp send_until_error(link, 0), do: Tcp.send_frame(link, ping_wire())

  defp send_until_error(link, n) do
    case Tcp.send_frame(link, ping_wire()) do
      {:ok, link} ->
        Process.sleep(5)
        send_until_error(link, n - 1)

      error ->
        error
    end
  end
end
