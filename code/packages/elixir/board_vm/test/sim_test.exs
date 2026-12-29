defmodule CodingAdventures.BoardVm.SimTest do
  # The virtual board is the firmware's own Rust device and VM, so what it
  # does with a program is Rust's to test (board-vm-device and
  # board-vm-runtime have their own suites). These tests cover what the BEAM
  # adds: the resource, its limits, the recording HAL as Elixir sees it,
  # and that a whole conversation over real frames does what a board does.
  use ExUnit.Case, async: true

  alias CodingAdventures.BoardVm
  alias CodingAdventures.BoardVm.{Asm, Native, Session, Sim, Workloads}
  import Bitwise, only: [<<<: 2]

  doctest CodingAdventures.BoardVm.Sim

  # One request and its admitted reply, over the virtual board's stream.
  defp talk(sim, session, request, expected) do
    {:ok, built, session} = Session.request(session, request)
    {:ok, out} = Sim.exchange(sim, built.wire)
    {:ok, response} = Session.decode(out.reply)
    {Session.admit(response, built.request_id, expected), out, session}
  end

  defp upload(sim, module, program_id \\ 1) do
    s = Session.new()
    {{:ok, _}, _, s} = talk(sim, s, {:program_begin, program_id, module}, :program_begin)
    {:ok, chunk, _bytes, s} = Session.program_chunk(s, program_id, module, 0, 256)
    {:ok, out} = Sim.exchange(sim, chunk.wire)
    {:ok, response} = Session.decode(out.reply)
    {:ok, _} = Session.admit(response, chunk.request_id, :program_chunk)
    {{:ok, _}, _, s} = talk(sim, s, {:program_end, program_id}, :program_end)
    s
  end

  defp blink do
    {:ok, module} =
      Asm.assemble(
        [
          {:push_u8, 2},
          {:push_u8, 1},
          {:call_u8, 0x01},
          :dup,
          :push_true,
          {:call_u8, 0x02},
          {:call_u8, 0x04},
          :halt
        ],
        max_stack: 3
      )

    module
  end

  describe "a conversation" do
    test "HELLO and CAPS_QUERY describe the virtual board" do
      sim = Sim.new(board_nonce: 0xABCD)

      {{:ok, ack}, _, s} = talk(sim, Session.new(), {:hello, "t", 7}, :hello_ack)
      assert ack.board_name == "esp32-devkit-v1"
      assert ack.runtime_name == "board-vm-esp32"
      assert ack.host_nonce == 7
      assert ack.board_nonce == 0xABCD
      assert ack.max_frame_payload == 256

      {{:ok, caps}, _, _} = talk(sim, s, :caps_query, :caps_report)
      assert caps.max_stack_values == 32
      assert caps.max_program_bytes == 8192
      callable = for c <- caps.capabilities, c.bytecode_callable, do: c.id
      assert Enum.sort(callable) == [0x01, 0x02, 0x03, 0x04, 0x10, 0x11]
    end

    test "upload, run in the foreground, and see what the program did" do
      sim = Sim.new()
      s = upload(sim, blink())
      {{:ok, report}, out, _} = talk(sim, s, {:run, 1, 0x01, 1_000, 0}, :run_report)
      assert report.status == :halted
      assert report.program_id == 1
      assert out.events == [{:gpio_open, 2, :output}, {:gpio_write, 2, true}, {:gpio_close, 2}]
      assert out.events_dropped == 0
    end

    test "a background run continues in poll slices, then STOP ends it" do
      {:ok, forever} =
        Asm.assemble(
          [
            {:push_u8, 2},
            {:push_u8, 1},
            {:call_u8, 0x01},
            {:label, :top},
            :dup,
            :push_true,
            {:call_u8, 0x02},
            {:jump, :top}
          ],
          max_stack: 3,
          flags: 0x01
        )

      sim = Sim.new()
      s = upload(sim, forever)
      {{:ok, first}, _, s} = talk(sim, s, {:run, 1, 0x05, 50, 0}, :run_report)
      assert first.status == :running

      assert {:ok, %{report: %{status: :running}, events: events}} = Sim.poll(sim, 50)
      assert events != []
      assert Enum.all?(events, &(&1 == {:gpio_write, 2, true}))

      {{:ok, stopped}, _, _} = talk(sim, s, :stop, :run_report)
      assert stopped.status == :stopped
      assert {:ok, %{report: :idle, events: []}} = Sim.poll(sim, 50)
    end

    test "a background run that finishes reports its return value at the next poll" do
      # Ten thousand trips round a countdown, then return 7: longer than the
      # first 50-instruction slice, so the result arrives through poll/2.
      {:ok, module} =
        Asm.assemble(
          [
            {:push_u16, 10_000},
            {:label, :top},
            {:push_u8, 1},
            :sub_u32,
            :dup,
            :nez_u32,
            {:jump_if_true, :top},
            :drop,
            {:push_u32, 7},
            :return_top
          ],
          max_stack: 3
        )

      sim = Sim.new()
      s = upload(sim, module)
      {{:ok, %{status: :running}}, _, _} = talk(sim, s, {:run, 1, 0x05, 50, 0}, :run_report)
      assert poll_until_done(sim) == {:ok, %{status: :halted, returns: [u32: 7]}}
    end

    test "a background run that faults reports the fault at the next poll" do
      # Admitted (the stack depth agrees on every path) but adds a boolean
      # to a number: a fault only running finds. The first slice stops at
      # the loop's jump back, which leaves the fault for poll/2.
      {:ok, module} =
        Asm.assemble(after_one_lap([{:push_u8, 1}, :push_true, :add_u32, :halt]), max_stack: 2)

      sim = Sim.new()
      s = upload(sim, module)
      {{:ok, %{status: :running}}, _, _} = talk(sim, s, {:run, 1, 0x05, 1, 0}, :run_report)
      # The runtime's own fault kind and the offset of the ADD.
      assert poll_until_done(sim) == {:error, {:runtime, :type_mismatch, 13}}
    end

    test "a program whose stack depth differs between paths is refused before it runs" do
      # Each lap pushes one more; before admission checked every path, this
      # was a runtime stack overflow.
      assert Asm.assemble([{:label, :top}, {:push_u8, 1}, {:jump, :top}], max_stack: 32) ==
               {:error, {:validate, {:stack_depth_mismatch, 0}}}

      # The second lap drops from an empty stack; before, a runtime underflow.
      assert Asm.assemble([{:push_u8, 1}, {:label, :l}, :drop, {:jump, :l}], max_stack: 32) ==
               {:error, {:validate, {:stack_depth_mismatch, 2}}}
    end

    # Foreground (RUN_REPORT or ERROR frame) and background (poll) are two
    # Rust paths out of the same runtime; they must agree on what a program
    # returned and where it faulted. The background path also names the
    # fault kind, which the device's ERROR frame does not (it reports every
    # runtime fault as INVALID_PROGRAM, "runtime rejected program").
    @agree [
      {[:push_true, :return_top], {:returns, [bool: true]}},
      {[{:push_u8, 3}, :return_top], {:returns, [u8: 3]}},
      {[{:push_u16, 300}, :return_top], {:returns, [u16: 300]}},
      {[{:push_i16, -3}, :return_top], {:returns, [i16: -3]}},
      {[{:push_u32, 70_000}, :return_top], {:returns, [u32: 70_000]}},
      {[{:push_bytes, 0, 2}, :return_top], {:returns, [bytes: "ab"]}},
      {[{:push_u8, 2}, {:push_u8, 1}, {:call_u8, 0x01}, :return_top], {:returns, [handle: 256]}},
      {[:halt], {:returns, []}},
      {[:push_true, {:push_u8, 1}, :add_u32, :halt], {:fault, :type_mismatch}},
      {[{:push_u8, 9}, :push_true, {:call_u8, 0x02}, :halt], {:fault, :type_mismatch}},
      # 9 is not a GPIO mode: the runtime sees the wrong type, not a mode.
      {[{:push_u8, 2}, {:push_u8, 9}, {:call_u8, 0x01}, :halt], {:fault, :type_mismatch}}
    ]

    test "foreground and background runs agree on returns and fault offsets" do
      for {items, expected} <- @agree do
        {:ok, module} =
          Asm.assemble(after_one_lap(items), max_stack: 32, const_pool: "ab", flags: 0x01)

        fore = BoardVm.simulate(module, budget: 1_000)

        sim = Sim.new()
        s = upload(sim, module)
        # The first slice stops at the loop's jump back, so every program's
        # result comes through poll.
        {{:ok, %{status: :running}}, _, _} = talk(sim, s, {:run, 1, 0x05, 1, 0}, :run_report)
        back = poll_until_done(sim)

        case expected do
          {:returns, returns} ->
            assert {fore.status, fore.returns} == {:halted, returns}, inspect(items)
            assert back == {:ok, %{status: :halted, returns: returns}}, inspect(items)

          {:fault, kind} ->
            assert %{reason: :invalid_program, message: "runtime rejected program"} = fore.fault

            assert back == {:error, {:runtime, kind, fore.fault.bytecode_offset}},
                   inspect({items, back, fore.fault})
        end
      end
    end

    test "a poll slice above the instruction cap is refused" do
      sim = Sim.new(max_instruction_budget: 10)
      assert Sim.poll(sim, 11) == {:error, {:instruction_budget, 11}}
      assert {:ok, %{report: :idle}} = Sim.poll(sim, 10)
    end

    test "inputs: a pin reads what the host set, and a pull holds it otherwise" do
      read = fn mode -> read_pin_4(mode) end

      # Mode 0 input, 2 pull-up, 3 pull-down.
      assert BoardVm.simulate(read.(2)).returns == [bool: true]
      assert BoardVm.simulate(read.(3)).returns == [bool: false]
      assert BoardVm.simulate(read.(0), inputs: %{4 => true}).returns == [bool: true]
      assert BoardVm.simulate(read.(0), inputs: %{4 => false}).returns == [bool: false]
      assert BoardVm.simulate(read.(2), inputs: %{4 => false}).returns == [bool: false]

      assert BoardVm.simulate(read.(0), inputs: %{4 => true}).events |> Enum.at(1) ==
               {:gpio_read, 4, true}
    end

    test "an input nothing drives and nothing pulls reads as noise" do
      sim = Sim.new()
      s = upload(sim, read_pin_4(0))

      levels =
        for _ <- 1..64 do
          {{:ok, %{returns: [bool: level]}}, _, _} =
            talk(sim, s, {:run, 1, 0x01, 100, 0}, :run_report)

          level
        end

      assert Enum.sort(Enum.uniq(levels)) == [false, true]
    end
  end

  describe "limits" do
    test "one exchange stops serving once its admitted RUN budgets reach the cap" do
      sim = Sim.new(max_instruction_budget: 100)
      s = upload(sim, blink())
      {:ok, a, s} = Session.request(s, {:run, 1, 0x01, 60, 0})
      {:ok, b, s} = Session.request(s, {:run, 1, 0x01, 60, 0})
      {:ok, c, _} = Session.request(s, {:run, 1, 0x01, 60, 0})

      # 60 admitted: under the cap, so b is served too; 120 is past it, so
      # c waits for the next call.
      assert {:ok, first} = Sim.exchange(sim, [a.wire, b.wire, c.wire])
      assert first.pending == byte_size(c.wire)
      assert {:ok, second} = Sim.exchange(sim, "")
      assert second.pending == 0
      assert second.reply != ""
    end

    test "a RUN above the budget cap is refused: no reply, no state change" do
      sim = Sim.new(max_instruction_budget: 100)
      s = upload(sim, blink())
      {:ok, run, s} = Session.request(s, {:run, 1, 0x01, 101, 0})
      assert {:ok, out} = Sim.exchange(sim, run.wire)
      assert out.reply == ""
      assert out.refused == [{:instruction_budget, 101}]
      assert out.events == []

      # At the cap it runs.
      {{:ok, %{status: :halted}}, _, _} = talk(sim, s, {:run, 1, 0x01, 100, 0}, :run_report)
    end

    test "events past max_events are counted, not kept" do
      sim = Sim.new(max_events: 2)
      s = upload(sim, blink())
      {{:ok, _}, out, _} = talk(sim, s, {:run, 1, 0x01, 1_000, 0}, :run_report)
      assert out.events == [{:gpio_open, 2, :output}, {:gpio_write, 2, true}]
      assert out.events_dropped == 1
    end

    test "one call serves at most 32 frames; the rest wait" do
      sim = Sim.new()

      {wires, _} =
        Enum.map_reduce(1..40, Session.new(), fn _, s ->
          {:ok, built, s} = Session.request(s, :ping)
          {built.wire, s}
        end)

      assert {:ok, first} = Sim.exchange(sim, wires)
      assert first.pending > 0
      assert {:ok, second} = Sim.exchange(sim, "")
      assert second.pending == 0
      assert length(split(first.reply)) + length(split(second.reply)) == 40
    end

    test "a partial frame waits for the rest" do
      sim = Sim.new()
      {:ok, ping, _} = Session.request(Session.new(), :ping)
      {head, tail} = String.split_at(ping.wire, 3)
      # The device's stream reader holds the partial frame itself.
      assert {:ok, %{reply: "", pending: 0}} = Sim.exchange(sim, head)
      assert {:ok, %{reply: reply, pending: 0}} = Sim.exchange(sim, tail)
      assert {:ok, %{message_type: :pong}} = Session.decode(reply)
    end

    test "one call takes at most 70,000 bytes, and unread input at most 1 MiB" do
      sim = Sim.new()
      assert_raise ArgumentError, fn -> Sim.exchange(sim, :binary.copy(<<1>>, 70_001)) end

      # 35,000 two-byte frames per call, of which each call serves 32: the
      # queue grows by about 70 KB a call until the 1 MiB bound refuses more.
      flood = :binary.copy(<<1, 0>>, 35_000)

      results = Enum.map(1..16, fn _ -> Sim.exchange(sim, flood) end)
      assert {:error, :input_overflow} in results
      {:ok, last_ok} = results |> Enum.filter(&match?({:ok, _}, &1)) |> List.last()
      assert last_ok.pending > 900_000
      assert last_ok.pending <= 1_048_576
    end

    test "inputs are bounded by the fake hardware's pins" do
      sim = Sim.new()
      for pin <- 0..47, do: :ok = Sim.set_input(sim, pin, true)
      assert Sim.set_input(sim, 48, true) == {:error, :no_such_pin}
      assert Sim.set_input(sim, 0xFFFF, true) == {:error, :no_such_pin}
      # Changing a pin already set is always allowed.
      assert Sim.set_input(sim, 7, false) == :ok
    end

    test "options are checked" do
      assert_raise ArgumentError, ~r/unknown Sim options/, fn -> Sim.new(max_budget: 5) end
      assert_raise ArgumentError, fn -> Sim.new(max_events: -1) end
      assert_raise ArgumentError, fn -> Sim.new(max_events: 1_000_001) end
      assert_raise ArgumentError, fn -> Sim.new(board_nonce: 1 <<< 32) end
      assert_raise ArgumentError, fn -> Sim.new(max_instruction_budget: :lots) end
      # A u32 budget would hold a dirty scheduler and the lock for minutes.
      assert_raise ArgumentError, fn -> Sim.new(max_instruction_budget: 100_000_001) end
      assert %Sim{} = Sim.new(max_instruction_budget: 100_000_000)
      assert %Sim{} = Sim.new(%{max_events: 0})
    end
  end

  describe "simulate/2" do
    test "BVM20 workloads" do
      assert %{status: :halted, executed: 94} = BoardVm.simulate(Workloads.pulse())
    end

    test "a runtime fault is reported, with BVM01's reason" do
      # gpio.write on a handle that was never opened.
      {:ok, module} =
        Asm.assemble([{:push_u8, 9}, :push_true, {:call_u8, 0x02}, :halt],
          max_stack: 2
        )

      run = BoardVm.simulate(module)
      assert run.status == :faulted
      assert run.returns == []
      assert %{code: code, reason: reason} = run.fault
      assert Native.encode_frame(0, 0, 0, "") |> elem(0) == :ok
      assert reason == CodingAdventures.BoardVm.Session.error_reason(code)
      assert reason != :unknown
    end

    test "the budget limits a run" do
      run = BoardVm.simulate(Workloads.toggle(), budget: 100)
      assert run.status == :budget_exceeded
      # The budget is looked at when the loop jumps back, not at every
      # instruction, as on a board.
      assert run.executed == 104
    end

    test "Sim.run reports what the board refused, and a zero budget runs nothing" do
      {:ok, big} = Asm.assemble(List.duplicate(:nop, 9_000) ++ [:halt], max_stack: 1)
      assert {:error, {:board, %{message: "payload too large"}}} = Sim.run(big)

      assert {:ok, %{status: :budget_exceeded, instructions_executed: 0}} =
               Sim.run(Workloads.pulse(), budget: 0)
    end

    test "simulate's other refusals are ArgumentErrors too" do
      # Past the NIF's bound: an ArgumentError naming the size, not a
      # MatchError holding the whole module.
      big = :binary.copy(<<0>>, 1_048_577)
      error = assert_raise ArgumentError, fn -> BoardVm.simulate(big) end
      assert byte_size(Exception.message(error)) < 200

      inputs = Map.new(0..48, &{&1, true})

      assert_raise ArgumentError, ~r/input 48: :no_such_pin/, fn ->
        BoardVm.simulate(Workloads.pulse(), inputs: inputs)
      end

      # Past the virtual board's 8,192 program bytes: the board refuses it
      # (PROGRAM_BEGIN), which simulate reports as an ArgumentError.
      {:ok, long} = Asm.assemble(List.duplicate(:nop, 9_000) ++ [:halt], max_stack: 1)
      assert_raise ArgumentError, ~r/would load/, fn -> BoardVm.simulate(long) end

      # Option shapes: ArgumentError, not FunctionClauseError or a protocol error.
      m = Workloads.pulse()
      assert_raise ArgumentError, ~r/keyword list/, fn -> BoardVm.simulate(m, %{budget: 1}) end
      assert_raise ArgumentError, ~r/map of pin/, fn -> BoardVm.simulate(m, inputs: 5) end
      assert_raise ArgumentError, ~r/pairs/, fn -> BoardVm.simulate(m, inputs: [{1, 2, 3}]) end
      improper = [{1, true} | :x]
      assert_raise ArgumentError, ~r/map of pin/, fn -> BoardVm.simulate(m, inputs: improper) end
      assert_raise ArgumentError, ~r/map of pin/, fn -> BoardVm.simulate(m, inputs: %URI{}) end
    end

    test "unknown simulate options raise instead of being ignored" do
      assert_raise ArgumentError, ~r/unknown simulate options: \[:input\]/, fn ->
        BoardVm.simulate(Workloads.pulse(), input: %{4 => true})
      end
    end

    test "modules the board would not load raise" do
      assert_raise ArgumentError, ~r/would load/, fn -> BoardVm.simulate("nope") end
      too_big = <<"BVM1", 1, 0, 1, 0, 0x81, 0x40>> <> :binary.copy(<<1>>, 8193) <> <<0>>
      assert_raise ArgumentError, ~r/would load/, fn -> BoardVm.simulate(too_big) end
      {:ok, bad} = Asm.assemble([:halt], max_stack: 1)
      # A stack bound the board cannot give.
      bad = binary_part(bad, 0, 6) <> <<33>> <> binary_part(bad, 7, byte_size(bad) - 7)
      assert_raise ArgumentError, ~r/would load/, fn -> BoardVm.simulate(bad) end
    end
  end

  describe "trace/1" do
    test "names every event kind numerically" do
      events = [
        {:gpio_open, 2, :output},
        {:gpio_open, 3, :input},
        {:gpio_open, 4, :input_pullup},
        {:gpio_open, 5, :input_pulldown},
        {:gpio_write, 2, false},
        {:gpio_read, 4, true},
        {:gpio_close, 2},
        {:sleep_ms, 9}
      ]

      assert Sim.trace(events) ==
               [
                 {1, 2, 1},
                 {1, 3, 0},
                 {1, 4, 2},
                 {1, 5, 3},
                 {2, 2, 0},
                 {3, 4, 1},
                 {4, 2, 0},
                 {5, 0, 9}
               ]
    end
  end

  # `items` behind a loop that goes round once: a background run's first
  # slice stops at the jump back, so what `items` do is left for poll/2. The
  # loop is ten bytes of code.
  defp after_one_lap(items) do
    [{:push_u8, 2}, {:label, :lap}, {:push_u8, 1}, :sub_u32, :dup, :nez_u32] ++
      [{:jump_if_true, :lap}, :drop] ++ items
  end

  # Read pin 4, opened with GPIO `mode`, and return the level.
  defp read_pin_4(mode) do
    {:ok, module} =
      Asm.assemble(
        [{:push_u8, 4}, {:push_u8, mode}, {:call_u8, 0x01}, {:call_u8, 0x03}, :return_top],
        max_stack: 2
      )

    module
  end

  defp split(bytes), do: :binary.split(bytes, <<0>>, [:global, :trim_all])

  # Poll until the background run is over; returns its report's status and
  # returns, or the poll's error.
  defp poll_until_done(sim, tries \\ 10_000) do
    case Sim.poll(sim, 1_000) do
      {:ok, %{report: %{status: :running}}} when tries > 0 ->
        poll_until_done(sim, tries - 1)

      {:ok, %{report: %{status: status, returns: returns}}} ->
        {:ok, %{status: status, returns: returns}}

      {:ok, %{report: {:error, reason}}} ->
        {:error, reason}
    end
  end
end
