defmodule CodingAdventures.BoardVm.SerialNativeTest do
  # The Rust port code, through the NIF, on a pseudo-terminal the test makes
  # itself. No serial or USB device is opened. Unix only (Windows has no
  # pseudo-terminals).
  use ExUnit.Case, async: true
  @moduletag :capture_log
  if match?({:win32, _}, :os.type()), do: @moduletag(:skip)

  alias CodingAdventures.BoardVm.{Board, Native, Sim, Workloads}
  alias CodingAdventures.BoardVm.Test.PtyPeer
  alias CodingAdventures.BoardVm.Transport.Serial
  alias CodingAdventures.BoardVm.Transport.Serial.{Line, NativePort}

  # NativePort at the pseudo-terminal's line speed: Transport.Serial rightly
  # refuses the 0 that macOS needs here.
  defmodule PtyBackend do
    @behaviour CodingAdventures.BoardVm.Transport.Serial.Port
    def open(baud, path, _), do: NativePort.open(nil, path, baud)
    defdelegate clear_input(port), to: NativePort
    defdelegate write(port, bytes, timeout), to: NativePort
    defdelegate read(port, max, timeout), to: NativePort
    defdelegate close(port), to: NativePort
  end

  defp open(path), do: NativePort.open(nil, path, PtyPeer.baud())

  defp receive_bytes(peer, count, acc \\ <<>>) do
    if byte_size(acc) >= count do
      acc
    else
      receive do
        {^peer, {:data, bytes}} -> receive_bytes(peer, count, acc <> bytes)
      after
        5_000 -> flunk("got only #{inspect(acc)}")
      end
    end
  end

  defp read_until(port, count, acc \\ <<>>, tries \\ 100) do
    cond do
      byte_size(acc) >= count ->
        acc

      tries == 0 ->
        flunk("read only #{inspect(acc)}")

      true ->
        {:ok, bytes} = NativePort.read(port, 64, 100)
        read_until(port, count, acc <> bytes, tries - 1)
    end
  end

  test "write, read, timeout, clear and close" do
    {peer, path} = PtyPeer.start()
    assert {:ok, port} = open(path)

    assert NativePort.write(port, <<1, 2, 0>>, 1_000) == {:ok, 3}
    assert receive_bytes(peer, 3) == <<1, 2, 0>>

    PtyPeer.send_bytes(peer, "hello")
    assert read_until(port, 5) == "hello"
    assert NativePort.read(port, 64, 20) == {:ok, <<>>}
    assert NativePort.read(port, 64, 0) == {:ok, <<>>}

    PtyPeer.send_bytes(peer, "stale")
    Process.sleep(200)
    assert NativePort.clear_input(port) == :ok
    assert NativePort.read(port, 64, 20) == {:ok, <<>>}

    # Held: a second open is refused until this one is closed.
    assert {:error, {kind, message}} = open(path)
    assert is_atom(kind) and is_binary(message)

    assert NativePort.close(port) == :ok
    assert NativePort.close(port) == :ok
    assert NativePort.clear_input(port) == {:error, :closed}
    assert NativePort.write(port, "x", 10) == {:error, :closed}
    assert NativePort.read(port, 1, 10) == {:error, :closed}

    assert {:ok, again} = open(path)
    assert NativePort.close(again) == :ok
  end

  # Each serial NIF panics once, while working on a port where it has one.
  # The answer is a value, the port reads as closed, and it is really closed:
  # the same path opens again, which a held port refuses.
  test "a panic in each serial NIF is a value and leaves the port closed" do
    {_peer, path} = PtyPeer.start()
    :ok = Native.serial_panic_arm("serial_open")
    assert open(path) == {:error, :native_panic}

    calls = [
      {"serial_clear_input", &NativePort.clear_input/1},
      {"serial_write", &NativePort.write(&1, "x", 100)},
      {"serial_read", &NativePort.read(&1, 16, 10)},
      {"serial_close", &NativePort.close/1}
    ]

    for {entry, call} <- calls do
      assert {:ok, port} = open(path), entry
      :ok = Native.serial_panic_arm(entry)
      assert call.(port) == {:error, :native_panic}, entry
      assert NativePort.read(port, 16, 10) == {:error, :closed}, entry
      assert NativePort.close(port) == :ok, entry
    end

    assert {:ok, again} = open(path)
    assert NativePort.close(again) == :ok
  end

  test "a port dropped without close is released" do
    {_peer, path} = PtyPeer.start()
    test = self()

    {pid, monitor} =
      spawn_monitor(fn ->
        {:ok, _port} = open(path)
        send(test, :opened)

        receive do
          :done -> :ok
        end
      end)

    # Control: while its owner lives, the port is held.
    assert_receive :opened, 5_000
    assert {:error, _} = probe(path)
    send(pid, :done)
    assert_receive {:DOWN, ^monitor, _, _, :normal}
    wait_until(fn -> probe(path) == :ok end)
  end

  # The BEAM calls a resource's destructor from C, when the last process
  # holding it lets go. It has no one to answer, so what shows the net is that
  # the VM is still here, the port was released, and the armed panic is gone.
  test "a panic in a resource's destructor does not take the VM down" do
    {_peer, path} = PtyPeer.start()

    for {entry, make} <- [
          {"serial_dtor", fn -> {:ok, _} = open(path) end},
          {"sim_dtor", fn -> %Sim{} = Sim.new() end}
        ] do
      :ok = Native.serial_panic_arm(entry)
      {_pid, monitor} = spawn_monitor(fn -> make.() end)
      assert_receive {:DOWN, ^monitor, _, _, :normal}, 5_000
      # Arming the same entry again answers :ok only once the first is spent.
      wait_until(fn -> Native.serial_panic_arm(entry) == :ok end)
      Native.serial_panic_arm("")
      wait_until(fn -> probe(path) == :ok end)
    end
  end

  # The control for the test above: an armed panic that nothing trips is
  # reported as still pending.
  test "an untripped probe stays armed" do
    :ok = Native.serial_panic_arm("nothing_trips_this")
    assert Native.serial_panic_arm("") == :pending
  end

  defp probe(path) do
    with {:ok, port} <- open(path), do: NativePort.close(port)
  end

  defp wait_until(fun, tries \\ 500) do
    cond do
      fun.() -> :ok
      tries == 0 -> flunk("condition never held")
      true -> Process.sleep(10) && wait_until(fun, tries - 1)
    end
  end

  # The write timeout against a board that stops reading. A blocking write(2)
  # would sit in the NIF for ever, so the write runs in its own process and a
  # watchdog unplugs the pty (which frees a stuck write) and fails the test.
  # `Line.write_all` is what `Transport.Serial.send_frame/2` calls; connecting
  # would need a board that answers HELLO first.
  test "a write to a peer that stops reading gives up at the deadline" do
    {peer, path} = PtyPeer.start(:deaf)
    test = self()

    {_, monitor} =
      spawn_monitor(fn ->
        {:ok, port} = open(path)
        clock = fn -> System.monotonic_time(:millisecond) end
        started = clock.()
        bytes = :binary.copy(<<1>>, 66_000)
        result = Line.write_all(NativePort, port, bytes, started + 200, clock)
        took = clock.() - started
        :ok = NativePort.close(port)
        send(test, {:sent, result, took})
      end)

    receive do
      {:sent, result, took} ->
        assert result == {:error, :short_write}
        assert took >= 200 and took < 2_000, "took #{took} ms"
    after
      3_000 ->
        PtyPeer.stop(peer)
        flunk("the write was still blocked after 3 s")
    end

    assert_receive {:DOWN, ^monitor, _, _, :normal}
    assert {:ok, again} = open(path)
    assert NativePort.close(again) == :ok
    PtyPeer.stop(peer)
  end

  # The port a supervisor's brutal kill leaves behind: nobody closes it, the
  # garbage collector drops it, and the drop drains a talking line first.
  test "a dropped port is held until its line is quiet or the limit passes" do
    {peer, path} = PtyPeer.start(:chatter)
    test = self()

    {pid, monitor} =
      spawn_monitor(fn ->
        {:ok, _port} = open(path)
        send(test, :opened)

        receive do
          :done -> :ok
        end
      end)

    assert_receive :opened, 5_000
    send(pid, :done)
    assert_receive {:DOWN, ^monitor, _, _, :normal}
    Process.sleep(300)
    assert {:error, _} = probe(path), "closed while the board was still sending"
    wait_until(fn -> probe(path) == :ok end)
    PtyPeer.stop(peer)
  end

  test "a port shared between processes answers :busy rather than queueing" do
    {peer, path} = PtyPeer.start()
    {:ok, port} = open(path)
    test = self()

    spawn_link(fn ->
      send(test, :reading)
      send(test, {:read, NativePort.read(port, 16, 1_500)})
    end)

    assert_receive :reading
    Process.sleep(200)
    started = System.monotonic_time(:millisecond)
    assert NativePort.read(port, 16, 1_000) == {:error, :busy}
    assert NativePort.write(port, "x", 1_000) == {:error, :busy}
    assert NativePort.clear_input(port) == {:error, :busy}
    assert System.monotonic_time(:millisecond) - started < 500

    PtyPeer.send_bytes(peer, "done")
    assert_receive {:read, {:ok, _}}, 3_000
    assert NativePort.close(port) == :ok
  end

  test "a device that goes away is an error, not a hang or a spin" do
    {peer, path} = PtyPeer.start()
    assert {:ok, port} = open(path)
    PtyPeer.stop(peer)

    wait_until(fn -> match?({:error, _}, NativePort.read(port, 16, 10)) end)
    assert NativePort.close(port) == :ok
  end

  test "a path that is no serial port is a typed open error" do
    assert {:error, {kind, message}} = Native.serial_open("/nonexistent/port", 115_200)
    assert is_atom(kind) and is_binary(message)
    assert {:error, {_, _}} = Native.serial_open("/dev/null", 115_200)
  end

  test "arguments are bounded before Rust opens anything" do
    for args <- [["", 1], ["a\0", 1], [<<255>>, 1], ["x", -1], ["x", 4_000_001]] do
      assert_raise ArgumentError, fn -> apply(Native, :serial_open, args) end
    end

    for call <- [
          fn -> Native.serial_read(make_ref(), 1, 1) end,
          fn -> Native.serial_write(Sim.new().ref, "", 1) end,
          fn -> Native.serial_clear_input(:port) end,
          fn -> Native.serial_close(nil) end
        ] do
      assert_raise ArgumentError, call
    end

    {_peer, path} = PtyPeer.start()
    {:ok, port} = open(path)
    assert_raise ArgumentError, fn -> Native.serial_read(port, 0, 1) end
    assert_raise ArgumentError, fn -> Native.serial_read(port, 65_537, 1) end
    assert_raise ArgumentError, fn -> Native.serial_read(port, 1, 60_001) end
    assert_raise ArgumentError, fn -> Native.serial_write(port, "x", 0) end

    assert_raise ArgumentError, fn ->
      Native.serial_write(port, :binary.copy("x", 70_001), 1)
    end

    NativePort.close(port)
  end

  test "Board, Transport.Serial, the NIF and a virtual board, end to end" do
    test = self()

    # The far end owns the pseudo-terminal and answers with the virtual board.
    board_end =
      spawn_link(fn ->
        {peer, path} = PtyPeer.start()
        send(test, {:path, path})
        serve(peer, Sim.new(), <<>>)
      end)

    assert_receive {:path, path}, 10_000

    assert {:ok, board} =
             Board.start_link(
               transport:
                 {Serial,
                  path: path,
                  backend: {PtyBackend, PtyPeer.baud()},
                  settle_ms: 10,
                  console_prefix: "#BVM"}
             )

    assert Board.ping(board) == :ok
    assert {:ok, %{returns: [u32: 991_168_396]}} = Board.load_and_run(board, Workloads.mix())
    GenServer.stop(board)
    Process.unlink(board_end)
    Process.exit(board_end, :kill)
  end

  defp serve(peer, sim, buffer) do
    receive do
      {^peer, {:data, bytes}} -> serve(peer, sim, answer(peer, sim, buffer <> bytes))
    end
  end

  # Answer every complete frame; returns what is left over.
  defp answer(peer, sim, buffer) do
    case :binary.split(buffer, <<0>>) do
      [partial] ->
        partial

      [frame, rest] ->
        {:ok, %{reply: reply}} = Sim.exchange(sim, frame <> <<0>>)
        if reply != <<>>, do: PtyPeer.send_bytes(peer, "#BVM working\0" <> reply)
        answer(peer, sim, rest)
    end
  end
end

defmodule CodingAdventures.BoardVm.SerialSchedulerTest do
  # A read that waits must wait on a dirty I/O scheduler. Alone (async:
  # false), so other tests do not add to the figures.
  use ExUnit.Case, async: false
  if match?({:win32, _}, :os.type()), do: @moduletag(:skip)

  alias CodingAdventures.BoardVm.Test.PtyPeer
  alias CodingAdventures.BoardVm.Transport.Serial.NativePort

  # Milliseconds of activity on {normal, dirty I/O} schedulers during `fun`.
  defp active(fun) do
    before = Enum.sort(:erlang.statistics(:scheduler_wall_time_all))
    fun.()
    later = Enum.sort(:erlang.statistics(:scheduler_wall_time_all))
    normal = :erlang.system_info(:schedulers)
    io = normal + :erlang.system_info(:dirty_cpu_schedulers)

    Enum.zip_reduce(before, later, {0, 0}, fn {id, a0, _}, {id, a1, _}, {n, d} ->
      ms = System.convert_time_unit(a1 - a0, :native, :millisecond)

      cond do
        id <= normal -> {n + ms, d}
        id > io -> {n, d + ms}
        true -> {n, d}
      end
    end)
  end

  test "a waiting read occupies a dirty I/O scheduler, not a normal one" do
    was = :erlang.system_flag(:scheduler_wall_time, true)
    {_peer, path} = PtyPeer.start()
    {:ok, port} = NativePort.open(nil, path, PtyPeer.baud())

    {normal, io} = active(fn -> {:ok, <<>>} = NativePort.read(port, 1, 600) end)
    assert io >= 500, "normal #{normal} ms, dirty I/O #{io} ms"
    assert normal < 300, "normal #{normal} ms, dirty I/O #{io} ms"

    # Control: an ordinary sleep shows on neither.
    {_, idle} = active(fn -> Process.sleep(600) end)
    assert idle < 300, "dirty I/O #{idle} ms"

    NativePort.close(port)
    :erlang.system_flag(:scheduler_wall_time, was)
  end
end
