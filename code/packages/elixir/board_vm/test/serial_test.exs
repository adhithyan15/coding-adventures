defmodule CodingAdventures.BoardVm.SerialTest do
  # Transport.Serial against a scripted port with a virtual board behind it.
  # Every fault is injected, its handling asserted, and then a new Board is
  # shown to work on the same port. No device is opened.
  use ExUnit.Case, async: true
  @moduletag :capture_log

  alias CodingAdventures.BoardVm.{Board, Workloads}
  alias CodingAdventures.BoardVm.Test.FakeSerialPort, as: Port
  alias CodingAdventures.BoardVm.Transport.Serial

  defp port(opts \\ []) do
    {:ok, port} = Port.start_link(opts)
    port
  end

  defp opts(port, extra \\ []),
    do: [path: "/dev/fake", backend: {Port, port}, settle_ms: 0] ++ extra

  defp start_board(port, extra \\ [], board_opts \\ []) do
    Board.start([transport: {Serial, opts(port, extra)}] ++ board_opts)
  end

  # After a fault: nothing left open, and a fresh Board works.
  defp assert_recovers(port, extra \\ []) do
    wait_until(fn -> Port.open_count(port) == 0 end)
    assert {:ok, board} = start_board(port, extra)
    assert Board.ping(board) == :ok
    GenServer.stop(board)
    assert Port.open_count(port) == 0
  end

  defp wait_until(fun, tries \\ 500) do
    cond do
      fun.() -> :ok
      tries == 0 -> flunk("condition never held")
      true -> Process.sleep(2) && wait_until(fun, tries - 1)
    end
  end

  # A call that must fail with `error` and take the board process down with a
  # typed reason, while the caller lives.
  defp assert_link_fails(board, call, error) do
    monitor = Process.monitor(board)
    assert call.(board) == {:error, error}
    assert_receive {:DOWN, ^monitor, :process, _, {:board_link_failed, ^error}}
  end

  describe "a healthy link" do
    test "a Board drives the board, through console text and boot noise" do
      console = "#BVM bench\0#BVM ready\0"
      port = port(console: console, read_size: 3)
      # Boot noise with no terminator, glued to the first console chunk.
      Port.fault(port, :read, [{:data, <<0xFF, 0x13, 0x55>>}])

      assert {:ok, board} = start_board(port, console_prefix: "#BVM")
      assert Board.ping(board) == :ok
      assert {:ok, %{returns: [u32: 991_168_396]}} = Board.load_and_run(board, Workloads.mix())
      GenServer.stop(board)
      assert List.last(Port.log(port)) == :close
    end

    test "open, clear, settle, clear, and only then write" do
      port = port()
      sleep = fn ms -> Port.note(port, {:sleep, ms}) end

      assert {:ok, board} =
               Board.start(
                 transport: {Serial, path: "/dev/fake", backend: {Port, port}, sleep: sleep}
               )

      assert [
               {:open, "/dev/fake", 115_200},
               :clear_input,
               {:sleep, 2_000},
               :clear_input,
               {:write, _} | _
             ] = Port.log(port)

      GenServer.stop(board)
    end

    test "a settle of zero does not sleep, and clears once" do
      port = port()
      sleep = fn _ -> flunk("slept") end
      assert {:ok, state} = Serial.connect(opts(port, sleep: sleep, baud: 9_600))
      assert [{:open, "/dev/fake", 9_600}, :clear_input, {:write, _} | _] = Port.log(port)
      assert Enum.count(Port.log(port), &(&1 == :clear_input)) == 1
      assert Serial.close(state) == :ok
    end

    test "bytes left from an earlier session are cleared, not read as a reply" do
      port = port()
      assert {:ok, state} = Serial.connect(opts(port))
      assert Serial.recv_frame(state, 5) == {:error, :timeout}
      assert Serial.recv_frame(state, 0) == {:error, :timeout}
    end

    test "several frames in one read are delivered one at a time" do
      port = port()
      assert {:ok, state} = Serial.connect(opts(port))
      Port.fault(port, :read, [{:data, <<2, 1, 0, 2, 2, 0>>}])
      assert {:ok, <<2, 1, 0>>, state} = Serial.recv_frame(state, 50)
      assert {:ok, <<2, 2, 0>>, _} = Serial.recv_frame(state, 0)
    end

    test "a short write that makes progress is completed" do
      port = port(faults: [write: [{:ok, 1}, {:ok, 2}]])
      assert {:ok, board} = start_board(port)
      assert Board.ping(board) == :ok
      assert Enum.count(Port.log(port), &match?({:write, _}, &1)) >= 4
      GenServer.stop(board)
    end

    test "options as a map, a charlist path and a bare backend module" do
      port = port()
      opts = %{path: ~c"/dev/fake", backend: {Port, port}, settle_ms: 0}
      assert {:ok, state} = Serial.connect(opts)
      assert Serial.close(state) == :ok
      assert hd(Port.log(port)) == {:open, "/dev/fake", 115_200}
    end
  end

  describe "bad options" do
    test "are typed errors, and nothing is opened" do
      port = port()

      bad = [
        {:path, nil},
        {:path, 42},
        {:path, ""},
        {:path, "a\0b"},
        {:path, <<255>>},
        {:path, ~c""},
        {:path, [?a | ?b]},
        {:path, String.duplicate("a", 1025)},
        {:baud, 299},
        {:baud, 4_000_001},
        {:baud, 115_200.0},
        {:baud, "115200"},
        {:console_prefix, ""},
        {:console_prefix, String.duplicate("a", 33)},
        {:console_prefix, "é"},
        {:console_prefix, :bvm},
        {:settle_ms, -1},
        {:settle_ms, 60_001},
        {:settle_ms, :infinity},
        {:write_timeout_ms, 0},
        {:max_wire_bytes, 1},
        {:sleep, :now},
        {:sleep, fn -> :ok end},
        {:backend, NoSuchModule},
        {:backend, "Port"},
        {:backend, {Enum, nil}}
      ]

      for {key, value} <- bad do
        given = Keyword.put(opts(port), key, value)
        assert Serial.connect(given) == {:error, {:bad_option, key, value}}, inspect({key, value})
      end

      assert Serial.connect(backend: {Port, port}) == {:error, {:bad_option, :path, nil}}
      assert Serial.connect(opts(port, buad: 1)) == {:error, {:unknown_option, :buad}}
      assert Serial.connect(:serial) == {:error, {:bad_option, :opts, :serial}}
      assert Serial.connect([:x]) == {:error, {:bad_option, :opts, [:x]}}

      assert start_board(port, baud: 1) == {:error, {:bad_option, :baud, 1}}
      assert start_board(port, x: 1) == {:error, {:unknown_option, :x}}
      assert Port.log(port) == []
    end
  end

  describe "faults, and recovery from each" do
    test "open fails" do
      port = port(faults: [open: [{:error, {:no_device, "busy"}}]])

      assert start_board(port) ==
               {:error, {:board_link_failed, {:open_failed, {:no_device, "busy"}}}}

      assert_recovers(port)
    end

    test "clearing fails, before or after the settle: the port is closed again" do
      for faults <- [[{:error, :io}], [nil, {:error, :io}]] do
        port = port(faults: [clear_input: faults])

        assert start_board(port, settle_ms: 1) ==
                 {:error, {:board_link_failed, {:configure_failed, :io}}}

        assert List.last(Port.log(port)) == :close
        assert_recovers(port)
      end
    end

    test "write fails" do
      port = port()
      assert {:ok, board} = start_board(port)
      Port.fault(port, :write, [{:error, :broken_pipe}])
      assert_link_fails(board, &Board.ping/1, {:send_failed, :broken_pipe})
      assert_recovers(port)
    end

    test "write stops short and takes nothing more" do
      port = port()
      # The limit bounds the start-up's writes too, on the real clock: at
      # 50 ms a preempted VM failed to start. Each empty write below costs at
      # least 1 ms, so there are still more than enough of them to outlast it.
      assert {:ok, board} = start_board(port, write_timeout_ms: 500)
      Port.fault(port, :write, [{:ok, 1} | List.duplicate({:ok, 0}, 1_000)])
      started = System.monotonic_time(:millisecond)
      assert_link_fails(board, &Board.ping/1, {:send_failed, :short_write})
      assert System.monotonic_time(:millisecond) - started < 2_000
      Agent.update(port, &%{&1 | faults: %{}})
      assert_recovers(port)
    end

    test "a port that is briefly full is offered the bytes again" do
      port = port(faults: [write: [{:ok, 0}, {:ok, 1}, {:ok, 0}, {:ok, 0}]])
      assert {:ok, board} = start_board(port)
      assert Board.ping(board) == :ok
      assert [a, a, b, b, b | _] = for({:write, bytes} <- Port.log(port), do: bytes)
      assert byte_size(b) == byte_size(a) - 1
      GenServer.stop(board)
    end

    test "a port that claims more than it was offered is not believed" do
      port = port()
      assert {:ok, state} = Serial.connect(opts(port))
      Port.fault(port, :write, [{:ok, 1_000}])
      assert Serial.send_frame(state, <<1, 0>>) == {:error, {:send_failed, :short_write}}
    end

    test "a write that trickles past its deadline fails" do
      port = port()
      assert {:ok, state} = Serial.connect(opts(port))
      state = %{state | write_timeout_ms: 1}
      Port.fault(port, :write, List.duplicate({:ok, 1}, 100_000))

      assert Serial.send_frame(state, :binary.copy(<<1>>, 100_000)) ==
               {:error, {:send_failed, :short_write}}
    end

    test "read timeout" do
      port = port()
      assert {:ok, board} = start_board(port, [], response_timeout_ms: 30)
      Port.fault(port, :read, List.duplicate(:silence, 1_000))
      assert_link_fails(board, &Board.ping/1, :timeout)
      Port.fault(port, :read, [])
      # Drain the queued silences before trying again.
      Agent.update(port, &%{&1 | faults: %{}})
      assert_recovers(port)
    end

    test "read returns garbage" do
      port = port()
      assert {:ok, board} = start_board(port)
      Port.fault(port, :read, [{:data, <<9, 9, 9, 0>>}])
      monitor = Process.monitor(board)
      assert {:error, {:malformed_response, _}} = Board.ping(board)
      assert_receive {:DOWN, ^monitor, :process, _, {:board_link_failed, _}}
      assert_recovers(port)
    end

    test "endless garbage with no terminator" do
      port = port()
      assert {:ok, board} = start_board(port)
      Port.fault(port, :read, [{:data, :binary.copy(<<7>>, 4096)}])
      assert_link_fails(board, &Board.ping/1, :frame_too_large)
      assert_recovers(port)
    end

    test "the port disappears in the middle of a frame" do
      port = port()
      assert {:ok, board} = start_board(port)
      Port.fault(port, :read, [{:data, <<5, 1>>}, {:error, :closed}])
      assert_link_fails(board, &Board.ping/1, :closed)
      assert_recovers(port)
    end

    test "another read error" do
      port = port()
      assert {:ok, board} = start_board(port)
      Port.fault(port, :read, [{:error, :io}])
      assert_link_fails(board, &Board.ping/1, {:recv_failed, :io})
      assert_recovers(port)
    end

    test "close fails: close still answers :ok" do
      port = port(faults: [close: [{:error, :io}]])
      assert {:ok, state} = Serial.connect(opts(port))
      assert Serial.close(state) == :ok
      assert_recovers(port)
    end

    test "a console chunk over the bound" do
      port = port()
      assert {:ok, board} = start_board(port, console_prefix: "#BVM")
      huge = :binary.copy("x", 4096)
      Port.fault(port, :read, List.duplicate({:data, huge}, 17))
      assert_link_fails(board, &Board.ping/1, :console_chunk_too_large)
      assert_recovers(port, console_prefix: "#BVM")
    end

    test "more console chunks than a board that is answering sends" do
      port = port()
      assert {:ok, board} = start_board(port, console_prefix: "#BVM")
      Port.fault(port, :read, [{:data, String.duplicate("#BVM hi\0", 17)}])
      assert_link_fails(board, &Board.ping/1, :too_many_console_chunks)
      assert_recovers(port, console_prefix: "#BVM")
    end

    test "without a prefix nothing is filtered" do
      port = port(console: "#BVM hi\0")
      assert {:error, {:board_link_failed, {:malformed_response, _}}} = start_board(port)
    end
  end
end
