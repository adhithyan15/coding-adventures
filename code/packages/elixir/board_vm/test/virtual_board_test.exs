defmodule CodingAdventures.BoardVm.VirtualBoardTest do
  # The virtual board is `board-vm-virtual`, and what each profile, scenario
  # and fault does is that crate's to test. These tests cover what reaches
  # the BEAM: which board `Sim.new/1` builds, how a refused scenario is
  # reported, and that a fault injected from a scenario is seen from Elixir
  # and recovered from.
  use ExUnit.Case, async: true

  alias CodingAdventures.BoardVm.{Asm, Board, Native, Session, Sim}
  alias CodingAdventures.BoardVm.Transport.Fake
  alias CodingAdventures.BoardVm.Transport.Fake.Link

  # An I²C transaction: open bus 0, then write one register address to the
  # BME280 and read its one-byte chip id (i2c.open 0x23, i2c.transfer 0x28).
  @chip_id [
    {:push_u8, 0},
    {:call_u8, 0x23},
    {:push_u8, 0x76},
    {:push_bytes, 0, 1},
    {:push_u8, 1},
    {:call_u8, 0x28},
    :return_top
  ]

  @with_bme280 "board uno-r4-wifi\ni2c 0 0x76 bme280"

  defp talk(sim, session, request, expected) do
    {:ok, built, session} = Session.request(session, request)
    {:ok, out} = Sim.exchange(sim, built.wire)

    case Session.decode(out.reply) do
      {:ok, response} -> {Session.admit(response, built.request_id, expected), out, session}
      {:error, _} -> {:silence, out, session}
    end
  end

  defp upload(sim, module) do
    {{:ok, _}, _, s} = talk(sim, Session.new(), {:program_begin, 1, module}, :program_begin)
    {:ok, chunk, bytes, s} = Session.program_chunk(s, 1, module, 0, 256)
    assert bytes == module
    {:ok, _} = Sim.exchange(sim, chunk.wire)
    {{:ok, _}, _, s} = talk(sim, s, {:program_end, 1}, :program_end)
    s
  end

  # Upload a program that reads the sensor's chip id, and run it.
  defp read_chip_id(sim) do
    {:ok, module} =
      Asm.assemble(@chip_id,
        max_stack: 4,
        const_pool: <<0xD0>>,
        capabilities: [0x23, 0x28]
      )

    s = upload(sim, module)
    talk(sim, s, {:run, 1, 0x01, 1_000, 0}, :run_report)
  end

  defp hello_name(sim) do
    {{:ok, ack}, _, _} = talk(sim, Session.new(), {:hello, "t", 1}, :hello_ack)
    ack.board_name
  end

  describe "which board" do
    test "the Elixir and Rust scenario limits are the same number" do
      # `n` bytes of a valid scenario: the board line and then comments, each
      # within the scenario's line limit.
      scenario = fn n ->
        comment = "#" <> String.duplicate("x", 98) <> "\n"
        binary_part("board esp32\n" <> String.duplicate(comment, 200), 0, n)
      end

      limit = 16 * 1024
      assert %Sim{} = Sim.new(scenario: scenario.(limit))
      assert {:ok, _} = Native.sim_new(%{scenario: scenario.(limit)})
      assert_raise ArgumentError, fn -> Native.sim_new(%{scenario: scenario.(limit + 1)}) end

      assert_raise ArgumentError, ~r/at most #{limit}/, fn ->
        Sim.new(scenario: scenario.(limit + 1))
      end
    end

    test "every profile, esp32 unless said" do
      assert hello_name(Sim.new()) == "esp32-devkit-v1"
      assert hello_name(Sim.new(profile: :esp32)) == "esp32-devkit-v1"
      assert hello_name(Sim.new(profile: :pico)) == "raspberry-pi-pico"
      assert hello_name(Sim.new(profile: :pico_w)) == "raspberry-pi-pico-w"
      assert hello_name(Sim.new(profile: :uno_r4_wifi)) == "arduino-uno-r4-wifi"
    end

    test "a scenario names its own" do
      assert hello_name(Sim.new(scenario: "board pico\n")) == "raspberry-pi-pico"
    end

    test "what cannot be a board is an ArgumentError that says why" do
      refusals = [
        {[profile: :minima], ~r/unknown Sim profile: :minima/},
        {[profile: String.to_atom(String.duplicate("x", 40))], ~r/unknown Sim profile/},
        {[profile: "esp32"], ~r/a Sim profile is an atom/},
        {[scenario: ~c"board esp32"], ~r/a scenario is a string/},
        {[scenario: "board esp32", profile: :esp32], ~r/not both/},
        {[scenario: <<0xFF, 0xFE>>], ~r/UTF-8/},
        {[scenario: "board esp32\n\nwire 1 2"], ~r/scenario line 3: unknown statement/},
        # Unreachable on this board: refused at load, on its own line.
        {[scenario: "board esp32\ni2c 0 0x76 bme280"], ~r/scenario line 2: .*cannot reach/},
        {[scenario: String.duplicate("#", 16_385)], ~r/16385 bytes; at most 16384/}
      ]

      for {opts, message} <- refusals do
        assert_raise ArgumentError, message, fn -> Sim.new(opts) end
      end

      assert %Sim{} = Sim.new(scenario: "board esp32\n" <> String.duplicate("\n", 200))
    end

    test "the NIF measures a term before it looks at it" do
      long = String.duplicate("x", 33)
      assert_raise ArgumentError, fn -> Native.sim_new(%{profile: long}) end
      huge = String.duplicate("#", 16_385)
      assert_raise ArgumentError, fn -> Native.sim_new(%{scenario: huge}) end
      assert_raise ArgumentError, fn -> Native.sim_new(%{}) end
      assert_raise ArgumentError, fn -> Native.sim_new(%{profile: "esp32", scenario: ""}) end
      assert Native.sim_new(%{profile: <<0xFF>>}) == {:error, :unknown_profile}
    end
  end

  describe "a board process over the virtual board" do
    defp start_board(sim_opts) do
      {:ok, link} = Link.start_link(sim_opts: sim_opts)
      {link, Board.start_link(transport: {Fake, link: link})}
    end

    test "HELLO and CAPS_QUERY succeed on the default profile" do
      {_link, {:ok, board}} = start_board([])
      info = Board.info(board)
      assert info.hello.board_name == "esp32-devkit-v1"
      assert info.caps.max_program_bytes == 8192
      assert MapSet.member?(info.callable, 0x01)
      assert Board.ping(board) == :ok
    end

    # The firmware's reply buffer cannot hold its capability list (#24245),
    # and the virtual board is no kinder.
    test "the Uno R4 WiFi cannot answer CAPS_QUERY, as its firmware cannot" do
      Process.flag(:trap_exit, true)
      {_link, result} = start_board(profile: :uno_r4_wifi)

      assert {:error,
              {:board_link_failed,
               {:board, %{code: 0x0400, message: "response too large for the board"}}}} = result
    end
  end

  # #24258: the fake link gives the board's loop the time a request takes to
  # cross, so a background run moves between requests as it does on `sim://`.
  describe "a background run over Transport.Fake" do
    # The schedule `board-vm-session`'s sim:// link is held to as well.
    @schedule Path.expand(
                "../../../../fixtures/board-vm/sim-background-blink.txt",
                __DIR__
              )
    @external_resource @schedule

    test "a blink advances between requests, as the same program does over sim://" do
      ["module " <> hex | wanted] =
        @schedule |> File.read!() |> String.split("\n", trim: true) |> Enum.reject(&comment?/1)

      module = Base.decode16!(hex, case: :lower)
      {:ok, link} = Link.start_link()
      {:ok, transport} = Fake.connect(link: link)

      {request, session} = ask(link, transport, Session.new(), {:hello, "t", 1})
      assert request == []
      {_, session} = ask(link, transport, session, {:program_begin, 1, module})
      {:ok, chunk, ^module, session} = Session.program_chunk(session, 1, module, 0, 256)
      {:ok, transport} = Fake.send_frame(transport, chunk.wire)
      {:ok, _, transport} = Fake.recv_frame(transport, 0)
      {_, session} = ask(link, transport, session, {:program_end, 1})

      {seen, _} =
        Enum.flat_map_reduce(
          [run: {:run, 1, 0x04, 1, 0}, ping: :ping, ping: :ping, ping: :ping, stop: :stop],
          session,
          fn {name, request}, session ->
            {events, session} = ask(link, transport, session, request)
            # Every ping finds the blink further on than the last one left it.
            assert events != []
            {["request #{name}" | Enum.map(events, &event_line/1)], session}
          end
        )

      assert seen == wanted
    end

    test "what the time on the link has no room for is counted" do
      {:ok, link} = Link.start_link(sim_opts: [max_events: 0])
      {:ok, transport} = Fake.connect(link: link)

      ["module " <> hex] =
        @schedule |> File.read!() |> String.split("\n") |> Enum.filter(&(&1 =~ ~r/^module /))

      module = Base.decode16!(hex, case: :lower)

      {_, session} = ask(link, transport, Session.new(), {:program_begin, 1, module})
      {:ok, chunk, ^module, session} = Session.program_chunk(session, 1, module, 0, 256)
      {:ok, transport} = Fake.send_frame(transport, chunk.wire)
      {:ok, _, transport} = Fake.recv_frame(transport, 0)
      {_, session} = ask(link, transport, session, {:program_end, 1})
      {_, session} = ask(link, transport, session, {:run, 1, 0x04, 1, 0})

      # A PING runs no program, so what it lost was lost on the way to it.
      lost = Link.events_dropped(link)
      {[], _} = ask(link, transport, session, :ping)
      assert Link.events_dropped(link) > lost
    end

    test "with nothing running, the time on the link does nothing" do
      {:ok, link} = Link.start_link()
      {:ok, transport} = Fake.connect(link: link)
      {events, session} = ask(link, transport, Session.new(), :ping)
      assert events == []
      assert {[], _} = ask(link, transport, session, :ping)
      assert {:ok, %{events: [], events_dropped: 0}} = Sim.link_time(Link.sim(link))
    end

    defp comment?(line), do: String.starts_with?(line, "#")

    # One request and its reply; returns the events that came with it.
    defp ask(link, transport, session, request) do
      seen = length(Link.events(link))
      {:ok, built, session} = Session.request(session, request)
      {:ok, transport} = Fake.send_frame(transport, built.wire)
      {:ok, reply, _} = Fake.recv_frame(transport, 0)
      assert {:ok, %{message_type: type}} = Session.decode(reply)
      refute type == :error
      {Enum.drop(Link.events(link), seen), session}
    end

    defp event_line({:gpio_open, pin, :output}), do: "D#{pin} open Output"
    defp event_line({:gpio_write, pin, true}), do: "D#{pin} HIGH"
    defp event_line({:gpio_write, pin, false}), do: "D#{pin} LOW"
    defp event_line({:gpio_close, pin}), do: "D#{pin} close"
    defp event_line({:sleep_ms, ms}), do: "sleep #{ms} ms"
  end

  describe "faults, and coming back from them" do
    test "a healthy part answers" do
      assert {{:ok, %{status: :halted, returns: [bytes: <<0x60>>]}}, _, _} =
               read_chip_id(Sim.new(scenario: @with_bme280))
    end

    test "a part that does not acknowledge fails the run once, and then answers" do
      sim = Sim.new(scenario: @with_bme280 <> "\nfault i2c 0 0x76 nack count=1")
      assert {{:board_error, _}, _, _} = read_chip_id(sim)
      refute Sim.hung?(sim)
      assert {{:ok, %{returns: [bytes: <<0x60>>]}}, _, _} = read_chip_id(sim)
    end

    test "a stuck bus hangs the board in silence until it is restarted" do
      sim = Sim.new(scenario: @with_bme280 <> "\nfault i2c 0 0x76 stuck count=1")
      refute Sim.hung?(sim)

      assert {:silence, %{reply: ""}, s} = read_chip_id(sim)
      assert Sim.hung?(sim)
      assert {:silence, %{reply: "", events: []}, _} = talk(sim, s, :ping, :pong)
      assert {:ok, %{report: :idle, events: []}} = Sim.poll(sim, 100)

      assert Sim.restart(sim) == :ok
      refute Sim.hung?(sim)
      assert {{:ok, _}, _, _} = talk(sim, Session.new(), :ping, :pong)
    end

    test "a scheduled board reset loses the program; the board then takes another" do
      sim = Sim.new(scenario: "board esp32\nfault board reset at_ms=1")
      {:ok, sleeps} = Asm.assemble([{:push_u16, 5}, {:call_u8, 0x10}, :halt], max_stack: 1)
      s = upload(sim, sleeps)
      # The reset comes during the sleep, so this RUN has no reply.
      assert {:silence, _, _} = talk(sim, s, {:run, 1, 0x01, 100, 0}, :run_report)
      refute Sim.hung?(sim)
      s = upload(sim, sleeps)

      assert {{:ok, %{status: :halted}}, _, _} =
               talk(sim, s, {:run, 1, 0x01, 100, 0}, :run_report)
    end

    # A stuck bus cannot be reached through a Board process: only the Uno R4
    # WiFi profile has I2C, and its capability reply does not fit a frame
    # (#24245), so no Board can start on it. The stuck path is covered on the
    # raw Sim above; a reset is the silence a Board process can meet.
    test "over a board process, a reset during a run is a timeout" do
      {:ok, link} =
        Link.start_link(sim_opts: [scenario: "board esp32\nfault board reset at_ms=1"])

      {:ok, board} = Board.start_link(transport: {Fake, link: link})
      Process.flag(:trap_exit, true)
      {:ok, sleeps} = Asm.assemble([{:push_u16, 5}, {:call_u8, 0x10}, :halt], max_stack: 1)
      assert {:error, :timeout} = Board.load_and_run(board, sleeps)
    end

    test "a module byte past one reply buffer is not echoed, as on a board" do
      for {size, echoed} <- [{248, true}, {249, false}] do
        sim = Sim.new()
        module = :binary.copy(<<0>>, size)
        {{:ok, _}, _, s} = talk(sim, Session.new(), {:program_begin, 1, module}, :program_begin)
        {result, _, _} = talk(sim, s, {:program_chunk, 1, 0, module}, :program_chunk)
        assert match?({:ok, _}, result) == echoed, "#{size}: #{inspect(result)}"
      end
    end

    test "a level cannot be held where the scenario's fault would be lost" do
      sim =
        Sim.new(
          scenario: "board uno-r4-wifi\nadc A5 constant 1\nfault adc A5 out_of_range value=high"
        )

      assert Sim.set_input(sim, 19, true) == {:error, :pin_refused}
    end

    test "a board that panicked while locked says so to hung? and restart too" do
      sim = Sim.new()
      assert Native.sim_poison_probe(sim.ref) == {:error, :native_panic}
      assert Sim.hung?(sim) == {:error, :sim_poisoned}
      assert Sim.restart(sim) == {:error, :sim_poisoned}
    end
  end
end
