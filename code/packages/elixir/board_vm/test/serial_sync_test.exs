defmodule CodingAdventures.BoardVm.SerialSyncTest do
  # Starting in step on a dirty line, and closing only a quiet one. Each fault
  # is scripted on the fake port; a control shows that the same line defeats a
  # host that only clears and then believes the first frame (`naive/1`), and
  # then a new Board is shown to work (HELLO and PING). The clock and the
  # nonces are injected, so nothing here waits in real time. No device.
  use ExUnit.Case, async: true
  @moduletag :capture_log

  alias CodingAdventures.BoardVm.{Board, Native, Session}
  alias CodingAdventures.BoardVm.Test.FakeSerialPort, as: Port
  alias CodingAdventures.BoardVm.Transport.Serial
  alias CodingAdventures.BoardVm.Transport.Serial.{Line, Sync}

  defp port(opts \\ []) do
    {ref, clock} = Port.clock()
    {:ok, port} = Port.start_link([clock: ref] ++ opts)
    {port, clock}
  end

  defp opts({port, clock}, extra \\ []),
    do: [path: "/dev/fake", backend: {Port, port}, settle_ms: 0, clock: clock] ++ extra

  # The line comes right (the fault is over) and a new Board does HELLO, PING.
  defp assert_recovers({port, _} = line, extra \\ []) do
    Agent.update(port, &%{&1 | faults: %{}, mute: false, chatter: nil, flood: nil, rx: <<>>})
    assert {:ok, board} = Board.start(transport: {Serial, opts(line, extra)})
    assert Board.ping(board) == :ok
    GenServer.stop(board)
    assert Port.open_count(port) == 0
  end

  # The first Board on the faulted line must work: HELLO and PING.
  defp assert_works(line, extra \\ []) do
    assert {:ok, board} = Board.start(transport: {Serial, opts(line, extra)})
    assert Board.ping(board) == :ok
    GenServer.stop(board)
  end

  # What the transport did before: clear, send HELLO with id 1, and take the
  # first frame that arrives as the answer.
  defp naive({port, _}, filter \\ nil) do
    {:ok, handle} = Port.open(port, "/dev/fake", 115_200)
    :ok = Port.clear_input(handle)
    {:ok, %{wire: wire}, _} = Session.hello(Session.new(), 42)
    {:ok, _} = Port.write(handle, wire, 100)
    result = first_frame(handle, filter, <<>>, 50)
    Port.close(handle)

    with {:ok, frame} <- result,
         {:ok, reply} <- Session.decode(frame),
         {:ok, ack} <- Session.admit(reply, 1, :hello_ack),
         do: Session.check_hello_ack(ack, 42)
  end

  defp first_frame(_handle, _filter, _acc, 0), do: {:error, :timeout}

  defp first_frame(handle, filter, acc, tries) do
    case :binary.split(acc, <<0>>) do
      [chunk, rest] ->
        if chunk == <<>> or (filter && String.contains?(chunk, filter)),
          do: first_frame(handle, filter, rest, tries),
          else: {:ok, chunk <> <<0>>}

      [_] ->
        {:ok, bytes} = Port.read(handle, 4096, 10)
        first_frame(handle, filter, acc <> bytes, tries - 1)
    end
  end

  defp stale_ack(nonce) do
    {:ok, %{wire: hello}} = Native.encode_request(1, {:hello, "earlier", nonce})

    {:ok, %{reply: reply}} =
      CodingAdventures.BoardVm.Sim.exchange(CodingAdventures.BoardVm.Sim.new(), hello)

    reply
  end

  defp hellos({port, _}),
    do: for({:write, <<0, frame::binary>>} <- Port.log(port), do: frame)

  describe "a dirty line" do
    test "an answer to an aborted session's HELLO" do
      line = port()
      {fake, _} = line
      Port.fault(fake, :read, [{:data, stale_ack(123)}])
      # The control is the failure seen on an ESP32: a nonce mismatch.
      assert naive(line) == {:error, {:hello_nonce_mismatch, 42, 123}}

      Port.fault(fake, :read, [{:data, stale_ack(123)}])
      assert {:ok, state} = Serial.connect(opts(line))
      assert Serial.recv_frame(state, 100) == {:error, :timeout}
      Serial.close(state)
      assert_recovers(line)
    end

    test "half a frame left in the board's decoder" do
      {fake, _} = line = port()
      half = fn -> Agent.update(fake, &%{&1 | tx: <<9, 5, 1>>}) end

      # The board glues our HELLO to it and can only complain.
      half.()
      assert {:error, _} = naive(line)

      # The leading 00 ends the half frame, so the first HELLO is heard.
      half.()
      assert_works(line)
      assert length(hellos(line)) == 1
      assert_recovers(line)
    end

    test "half a frame still on its way to the host" do
      {fake, _} = line = port()
      Port.fault(fake, :read, [{:data, <<9, 5, 1>>}])
      assert {:error, _} = naive(line)

      Port.fault(fake, :read, [{:data, <<9, 5, 1>>}])
      assert_works(line)
      assert_recovers(line)
    end

    test "the tail of a console chunk" do
      line = port(console: "#BVM working\0")
      {fake, _} = line
      Port.fault(fake, :read, [{:data, "dy\0"}])
      assert {:error, _} = naive(line, "#BVM")

      Port.fault(fake, :read, [{:data, "dy\0"}])
      assert_works(line, console_prefix: "#BVM")
      assert_recovers(line, console_prefix: "#BVM")
    end

    test "a driver replaying old input until something really arrives" do
      junk = :binary.copy(<<0, 0, 3, 7, 7>>, 100)
      # The real write count that ends it: the control's HELLO is write 1.
      line = port(flood: {junk, 3})
      assert {:error, _} = naive(line)

      {fake, _} = line
      assert {:ok, state} = Serial.connect(opts(line))
      assert Agent.get(fake, & &1.writes) == 3
      Serial.close(state)
      assert_recovers(line)
    end

    test "a replay that never ends is reported as faster than the line" do
      line = port(flood: {:binary.copy(<<7, 0>>, 2048), 1_000_000})

      # Every read is 2048 tiny frames, each decoded, and moves the fake clock
      # 1 ms. The default 3 000 ms is six million decodes, which on a loaded
      # machine outlasts ExUnit's 60 s. One 250 ms round shows the same thing.
      assert {:error, {:sync_failed, {:unanswered, seen}}} =
               Serial.connect(opts(line, sync_timeout_ms: 250))

      assert %{faster_than_line: true, hellos: hellos, bytes: bytes} = seen
      assert hellos >= 1 and bytes > 100_000
      assert_recovers(line)
    end

    test "a silent board" do
      line = port(mute: true)
      {fake, clock} = line
      assert naive(line) == {:error, :timeout}

      started = clock.()

      assert Board.start(transport: {Serial, opts(line)}) ==
               {:error,
                {:board_link_failed,
                 {:sync_failed,
                  {:silent,
                   %{
                     waited_ms: 3_000,
                     hellos: 4,
                     bytes: 0,
                     frames: 0,
                     faster_than_line: false
                   }}}}}

      assert clock.() - started < 5_000
      assert Port.open_count(fake) == 0
      assert List.last(Port.log(fake)) == :close
      assert_recovers(line)
    end

    test "at most eight HELLOs, however long the timeout" do
      line = port(mute: true)

      assert {:error, {:sync_failed, {:silent, %{hellos: 8, waited_ms: waited}}}} =
               Serial.connect(opts(line, sync_timeout_ms: 60_000))

      assert waited == 60_000
      assert length(hellos(line)) == Sync.max_rounds()
    end

    test "text that never stops" do
      line = port(chatter: "#BVM spam\0")
      {fake, _} = line

      assert {:error, {:sync_failed, {:never_quiet, %{hellos: 8, faster_than_line: false}}}} =
               Serial.connect(opts(line, console_prefix: "#BVM"))

      assert Port.open_count(fake) == 0
      assert_recovers(line, console_prefix: "#BVM")
    end

    test "answers somebody else, and never us" do
      line = port(mute: true, chatter: stale_ack(5))

      assert {:error, {:sync_failed, {:unanswered, %{frames: frames}}}} =
               Serial.connect(opts(line))

      assert frames > 0
      assert_recovers(line)
    end

    test "each HELLO has a fresh nonce and a request id the board process never uses" do
      line = port(mute: true)
      counter = :counters.new(1, [])

      nonce = fn ->
        :counters.add(counter, 1, 1)
        :counters.get(counter, 1)
      end

      assert {:error, _} = Serial.connect(opts(line, nonce: nonce))

      frames =
        for wire <- hellos(line) do
          {:ok, frame} = Native.decode_response(wire)
          <<_versions::16, size, _name::binary-size(size), nonce::little-32>> = frame.payload
          {frame.request_id, nonce}
        end

      assert frames == [{0xB000, 1}, {0xB001, 2}, {0xB002, 3}, {0xB003, 4}]
    end

    test "a nonce source that is not a u32, and a port that fails while starting" do
      line = port()

      assert Serial.connect(opts(line, nonce: fn -> -1 end)) ==
               {:error, {:bad_option, :nonce, -1}}

      assert_recovers(line)

      for {op, fault, reason} <- [
            {:read, {:error, :closed}, :closed},
            {:write, {:error, :broken_pipe}, {:send_failed, :broken_pipe}}
          ] do
        {fake, _} = line = port(faults: [{op, [fault]}])
        assert Serial.connect(opts(line)) == {:error, {:sync_failed, reason}}
        assert Port.open_count(fake) == 0
        assert_recovers(line)
      end

      # The answer arrives, and the port fails while waiting for quiet.
      {fake, _} = line = port()
      Port.fault(fake, :read, [:pass, {:error, :io}])
      assert Serial.connect(opts(line)) == {:error, {:sync_failed, :io}}
      assert_recovers(line)
    end

    test "clock, nonce and sync_timeout_ms are checked" do
      {fake, _} = line = port()

      for {key, value} <- [clock: 1, nonce: fn _ -> 1 end, sync_timeout_ms: 0] do
        given = Keyword.put(opts(line), key, value)
        assert Serial.connect(given) == {:error, {:bad_option, key, value}}
      end

      assert Port.log(fake) == []
    end
  end

  describe "closing" do
    test "waits for the line to be quiet, reading what is still arriving" do
      {fake, clock} = line = port()
      assert {:ok, state} = Serial.connect(opts(line))
      Port.fault(fake, :read, List.duplicate({:data, "trace"}, 20))

      started = clock.()
      assert Serial.close(state) == :ok
      assert Agent.get(fake, & &1.faults.read) == []
      assert clock.() - started >= 20 + Line.quiet_ms()
      assert List.last(Port.log(fake)) == :close
    end

    test "but not for ever" do
      {fake, clock} = line = port()
      assert {:ok, state} = Serial.connect(opts(line))
      Agent.update(fake, &%{&1 | chatter: "x"})

      started = clock.()
      assert Serial.close(state) == :ok
      assert (clock.() - started) in Line.close_limit_ms()..(Line.close_limit_ms() + 20)
      assert List.last(Port.log(fake)) == :close
      assert_recovers(line)
    end

    test "a port that fails while draining is still closed" do
      {fake, _} = line = port()
      assert {:ok, state} = Serial.connect(opts(line))
      Port.fault(fake, :read, [{:error, :closed}])
      assert Serial.close(state) == :ok
      assert Port.open_count(fake) == 0
    end
  end
end
