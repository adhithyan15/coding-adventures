defmodule CodingAdventures.BoardVm.NativeTest do
  # The native boundary. A NIF runs inside the BEAM's own OS process, so a
  # bug there is not one crashed Erlang process: it can be the whole VM.
  # These tests attack the boundary directly, with terms of every wrong
  # shape and size, deliberate panics, concurrent callers and long runs,
  # and check the three promises `Native` makes:
  #
  # 1. a term of the wrong shape or size is `ArgumentError`, never a crash;
  # 2. a panic inside Rust is `{:error, :native_panic}`, and a board that
  #    panicked while locked is refused afterwards;
  # 3. long calls run on dirty schedulers, so they cannot stall the normal
  #    ones.
  #
  # It runs synchronously: the scheduler measurements must not see other
  # tests' work.
  use ExUnit.Case, async: false

  alias CodingAdventures.BoardVm
  alias CodingAdventures.BoardVm.{Asm, Native, Session, Sim}

  import Bitwise, only: [<<<: 2]

  # Terms that are wrong for nearly every argument position. A function,
  # not an attribute: pids, refs and funs cannot be compiled in.
  defp junk do
    [
      nil,
      -1,
      1 <<< 70,
      1.5,
      :atom,
      "binary",
      [],
      [1, 2],
      [1 | 2],
      {},
      {1, 2, 3},
      %{},
      %{a: 1},
      self(),
      make_ref(),
      fn -> :ok end
    ]
  end

  # Call `fun` and classify the result: a promise-keeping outcome, or a
  # broken promise. The classifier is itself tested (negative controls).
  defp outcome(fun) do
    try do
      case fun.() do
        {:error, :native_panic} -> :panicked
        {:ok, _} -> :ok
        {:error, _} -> :error
        :ok -> :ok
        {pops, pushes} when is_integer(pops) and is_integer(pushes) -> :ok
        other -> {:unexpected, other}
      end
    rescue
      ArgumentError -> :badarg
      other -> {:raised, other}
    end
  end

  describe "the classifier (negative controls)" do
    test "flags panics, unexpected values and other exceptions" do
      assert outcome(fn -> Native.panic_probe() end) == :panicked
      assert outcome(fn -> :what end) == {:unexpected, :what}
      assert {:raised, %RuntimeError{}} = outcome(fn -> raise "boom" end)
      assert outcome(fn -> raise ArgumentError end) == :badarg
    end
  end

  describe "promise 1: bad terms are ArgumentError" do
    test "every NIF, every argument position, every junk term" do
      sim = Sim.new().ref

      good = %{
        assemble: [[:halt], 1, 0, "", [1], 32],
        validate: [<<"BVM1", 1, 0, 1, 0, 1, 0, 0>>, [1], 32],
        decode_module: [<<"BVM1", 1, 0, 1, 0, 1, 0, 0>>],
        stack_effect: [:halt],
        encode_request: [1, :ping],
        decode_response: [<<1, 1, 0>>],
        encode_frame: [0, 0x80, 1, ""],
        sim_new: [%{}],
        sim_exchange: [sim, ""],
        sim_poll: [sim, 10],
        sim_set_input: [sim, 1, true],
        # A port that does not exist, so nothing is opened. The other serial
        # functions need an open port: see serial_native_test.exs.
        serial_open: ["/nonexistent/port", 115_200]
      }

      for {fun, args} <- good, position <- 0..(length(args) - 1), junk <- junk() do
        bad = List.replace_at(args, position, junk)
        result = outcome(fn -> apply(Native, fun, bad) end)

        # Some junk is valid somewhere (`[]` is an empty item list, `%{}`
        # empty options, `""` an empty binary): anything but a broken
        # promise is fine. What matters is that none of it crashes.
        assert result in [:ok, :error, :badarg],
               "#{fun}/#{length(args)} arg #{position} = #{inspect(junk)}: #{inspect(result)}"
      end

      # The BEAM, and the board resource, are still here.
      assert {:ok, %{reply: ""}} = Native.sim_exchange(sim, "")
    end

    test "inputs are bounded before Rust sees them" do
      many = List.duplicate(:nop, 65_537)
      assert_raise ArgumentError, fn -> Native.assemble(many, 1, 0, "", [], 32) end
      # The limit itself is accepted: 65,536 NOPs fall off the end, a legal halt.
      assert {:ok, _} = Native.assemble(List.duplicate(:nop, 65_536), 1, 0, "", [], 32)

      assert_raise ArgumentError, fn ->
        Native.assemble([:halt], 1, 0, :binary.copy(<<0>>, 65_536), [], 32)
      end

      assert_raise ArgumentError, fn ->
        Native.validate(:binary.copy(<<0>>, 1_048_577), [], 32)
      end

      assert {:error, _} = Native.validate(:binary.copy(<<0>>, 1_048_576), [], 32)
      assert_raise ArgumentError, fn -> Native.decode_module(:binary.copy(<<0>>, 1_048_577)) end
      assert_raise ArgumentError, fn -> Native.decode_response(:binary.copy(<<1>>, 70_001)) end

      assert_raise ArgumentError, fn ->
        Native.encode_frame(0, 0x80, 1, :binary.copy(<<1>>, 65_536))
      end

      assert_raise ArgumentError, fn -> Native.validate("", Enum.to_list(0..65_536), 32) end

      # Label numbers are bounded by the item limit too; an item is data,
      # so a bad one is refused by value.
      assert Native.assemble([{:label, 65_536}], 1, 0, "", [], 32) ==
               {:error, {:invalid_instruction, {:label, 65_536}}}

      # A proper list only: an improper tail is refused, not walked off.
      assert_raise ArgumentError, fn -> Native.assemble([:halt | :tail], 1, 0, "", [], 32) end
      assert_raise ArgumentError, fn -> Native.validate("", [1 | 2], 32) end
    end

    test "integers are range-checked, not truncated" do
      assert_raise ArgumentError, fn -> Native.encode_request(0x1_0000, :ping) end
      assert_raise ArgumentError, fn -> Native.encode_request(1, {:run, 1, 256, 1, 0}) end
      assert_raise ArgumentError, fn -> Native.encode_request(1, {:run, 1, 0, 1 <<< 32, 0}) end
      assert_raise ArgumentError, fn -> Native.encode_frame(256, 0, 1, "") end
      assert_raise ArgumentError, fn -> Native.stack_effect({:push_i16, 0x8000}) end
      assert_raise ArgumentError, fn -> Native.stack_effect({:jump_s8, 128}) end
      assert_raise ArgumentError, fn -> Native.sim_poll(Sim.new().ref, -1) end
    end

    test "a resource argument must be a virtual board" do
      assert_raise ArgumentError, fn -> Native.sim_exchange(make_ref(), "") end
      assert_raise ArgumentError, fn -> Native.sim_exchange(%Sim{ref: make_ref()}, "") end
    end
  end

  describe "promise 2: panics are contained" do
    test "a panic is an error value, and the BEAM goes on" do
      for _ <- 1..100, do: assert(Native.panic_probe() == {:error, :native_panic})
      assert {:ok, _} = Asm.assemble([:halt], max_stack: 1)
    end

    test "a board that panicked while locked is refused from then on; others are not" do
      poisoned = Sim.new()
      healthy = Sim.new()
      assert Native.sim_poison_probe(poisoned.ref) == {:error, :native_panic}

      assert Sim.exchange(poisoned, "") == {:error, :sim_poisoned}
      assert Sim.poll(poisoned, 1) == {:error, :sim_poisoned}
      assert Sim.set_input(poisoned, 1, true) == {:error, :sim_poisoned}

      {:ok, ping, _} = Session.request(Session.new(), :ping)
      assert {:ok, %{reply: reply}} = Sim.exchange(healthy, ping.wire)
      assert {:ok, %{message_type: :pong}} = Session.decode(reply)
    end

    test "a board is freed when nothing holds it" do
      # Thousands of boards, each dropped at once: the destructor runs, or
      # this would hold gigabytes.
      before = :erlang.memory(:total)

      for _ <- 1..5_000 do
        sim = Sim.new()
        {:ok, _} = Sim.exchange(sim, "")
      end

      :erlang.garbage_collect()
      assert :erlang.memory(:total) - before < 50_000_000
    end
  end

  describe "promise 3: long calls run on dirty schedulers" do
    # Active time of the normal and the dirty CPU schedulers, summed.
    defp busy do
      normal = :erlang.system_info(:schedulers)
      dirty = :erlang.system_info(:dirty_cpu_schedulers)

      Enum.reduce(:erlang.statistics(:scheduler_wall_time), {0, 0}, fn {id, active, _}, {n, d} ->
        cond do
          id <= normal -> {n + active, d}
          id <= normal + dirty -> {n, d + active}
          true -> {n, d}
        end
      end)
    end

    defp measure(fun) do
      :erlang.system_flag(:scheduler_wall_time, true)
      {n0, d0} = busy()
      fun.()
      {n1, d1} = busy()
      {n1 - n0, d1 - d0}
    end

    test "a long virtual-board run is dirty-scheduler time" do
      {:ok, spin} = Asm.assemble([{:label, :top}, :nop, {:jump, :top}], max_stack: 1, flags: 1)

      {normal, dirty} =
        measure(fn ->
          for _ <- 1..3,
              do: assert(BoardVm.simulate(spin, budget: 4_000_000).status == :budget_exceeded)
        end)

      assert dirty > 5 * normal, "normal #{normal}, dirty #{dirty}"
    end

    # A program that never ends, loaded into a board, and the frame that runs
    # it: the whole run then happens inside one `Sim.exchange`.
    defp spinning_board do
      {:ok, spin} = Asm.assemble([{:label, :top}, :nop, {:jump, :top}], max_stack: 1, flags: 1)
      sim = Sim.new(max_instruction_budget: 100_000_000)
      s = Session.new()
      {:ok, begin, s} = Session.request(s, {:program_begin, 1, spin})
      {:ok, chunk, _, s} = Session.program_chunk(s, 1, spin, 0, 256)
      {:ok, done, s} = Session.request(s, {:program_end, 1})
      {:ok, _} = Sim.exchange(sim, [begin.wire, chunk.wire, done.wire])
      {:ok, run, _} = Session.request(s, {:run, 1, 0x01, 60_000_000, 0})
      {sim, run.wire}
    end

    defp assert_budget_exceeded(reply) do
      assert {:ok, %{body: {:run_report, %{status: :budget_exceeded}}}} = Session.decode(reply)
    end

    test "a run inside Sim.exchange is dirty-scheduler time" do
      {sim, run} = spinning_board()

      {normal, dirty} =
        measure(fn ->
          assert {:ok, %{reply: reply}} = Sim.exchange(sim, run)
          assert_budget_exceeded(reply)
        end)

      assert dirty > 5 * normal, "normal #{normal}, dirty #{dirty}"
    end

    test "negative control: a NIF that is not dirty is normal-scheduler time" do
      {normal, dirty} =
        measure(fn ->
          Enum.each(1..200_000, fn _ -> {:ok, _} = Native.encode_frame(0, 1, 1, "ping") end)
        end)

      assert normal > 5 * dirty, "normal #{normal}, dirty #{dirty}"
    end

    # The NIF's scheduling table (`FUNCS` in the Rust crate), written out. The
    # wall-time ratio above needs a call that does real work; most dirty calls
    # are too short for it (the hand-over costs the normal schedulers as much
    # as the call). So each is traced instead: a process that enters a dirty
    # NIF is scheduled in, at that function, on scheduler 0, and one that
    # calls a normal NIF never is. Neither load nor the arguments matter.
    @scheduling %{
      {:assemble, 6} => :dirty,
      {:validate, 3} => :dirty,
      {:decode_module, 1} => :dirty,
      {:stack_effect, 1} => :normal,
      {:encode_request, 2} => :dirty,
      {:decode_response, 1} => :dirty,
      {:encode_frame, 4} => :normal,
      {:sim_new, 1} => :dirty,
      {:sim_exchange, 2} => :dirty,
      {:sim_poll, 2} => :dirty,
      {:sim_set_input, 3} => :dirty,
      {:sim_hung, 1} => :dirty,
      {:sim_restart, 1} => :dirty,
      {:serial_open, 2} => :dirty,
      {:serial_clear_input, 1} => :dirty,
      {:serial_write, 3} => :dirty,
      {:serial_read, 3} => :dirty,
      {:serial_close, 1} => :dirty,
      {:panic_probe, 0} => :normal,
      {:sim_poison_probe, 1} => :dirty
    }

    # Call one NIF with `nil` for every argument, in a traced process. The
    # call is refused (nothing is opened, locked or poisoned), after the BEAM
    # has already chosen its scheduler.
    defp scheduled_on(name, arity) do
      pid =
        spawn(fn ->
          receive do
            :go ->
              try do
                apply(Native, name, List.duplicate(nil, arity))
              rescue
                ArgumentError -> :refused
              end
          end
        end)

      monitor = Process.monitor(pid)
      :erlang.trace(pid, true, [:running, :scheduler_id])
      send(pid, :go)
      assert_receive {:DOWN, ^monitor, :process, ^pid, :normal}, 10_000
      delivered = :erlang.trace_delivered(pid)
      assert_receive {:trace_delivered, ^pid, ^delivered}, 10_000
      if entered_dirty?(pid, {Native, name, arity}, false), do: :dirty, else: :normal
    end

    defp entered_dirty?(pid, mfa, seen) do
      receive do
        {:trace, ^pid, :in, ^mfa, 0} -> entered_dirty?(pid, mfa, true)
        {:trace, ^pid, :in, 0, ^mfa} -> entered_dirty?(pid, mfa, true)
        {:trace, ^pid, _, _, _} -> entered_dirty?(pid, mfa, seen)
      after
        0 -> seen
      end
    end

    test "every NIF is listed in the scheduling table" do
      exported = Native.module_info(:exports) -- [load_nif: 0, module_info: 0, module_info: 1]
      exported = Enum.reject(exported, fn {name, _} -> name == :__info__ end)
      assert Enum.sort(exported) == @scheduling |> Map.keys() |> Enum.sort()
    end

    test "each NIF runs on the scheduler the table says (a lost dirty flag fails)" do
      actual =
        Map.new(@scheduling, fn {{name, arity} = f, _} -> {f, scheduled_on(name, arity)} end)

      assert actual == @scheduling
    end

    test "negative control: Elixir work of similar length is normal-scheduler time" do
      {normal, dirty} = measure(fn -> Enum.reduce(1..10_000_000, 0, &(&1 + &2)) end)
      assert normal > 5 * dirty, "normal #{normal}, dirty #{dirty}"
    end

    # Liveness only: with several normal schedulers one busy one would not
    # stop this ticker. Which scheduler the run is on is measured above.
    test "while a board runs, other processes keep being scheduled" do
      {sim, run} = spinning_board()

      runner = Task.async(fn -> Sim.exchange(sim, run) end)

      # A ticker on the normal schedulers: its gaps stay small while the run
      # holds a dirty scheduler. Not every gap: the operating system may
      # preempt the whole VM on a loaded machine (180 ms seen at a load
      # average of 100).
      gaps =
        for _ <- 1..40 do
          t0 = System.monotonic_time(:millisecond)
          Process.sleep(2)
          System.monotonic_time(:millisecond) - t0
        end

      assert {:ok, %{reply: reply}} = Task.await(runner, 30_000)
      assert_budget_exceeded(reply)
      assert Enum.count(gaps, &(&1 < 100)) >= 30, inspect(gaps)
    end
  end

  describe "reply bodies Rust decodes" do
    # RUN_REPORT payloads written out from BVM01: program id, status,
    # instructions, elapsed ms, stack depth, open handles, return count,
    # then tagged values (0 unit, 1 bool, 6 handle u16, 7 bytes, 8 string).
    defp run_report(status, count, values) do
      payload = <<1::little-16, status, 9::little-32, 0::little-32, 0, 0, count>> <> values
      {:ok, wire} = Native.encode_frame(0x02, 0x09, 1, payload)
      {:ok, %{body: body}} = Native.decode_response(wire)
      body
    end

    test "every value kind and the faulted status" do
      values = <<0, 6, 5::little-16, 7, 2, "ab", 8, 2, "hi">>

      assert {:run_report, %{status: :faulted, returns: returns}} = run_report(4, 4, values)
      assert returns == [unit: nil, handle: 5, bytes: "ab", string: "hi"]
    end

    test "bad values and statuses are malformed bodies, with the header kept" do
      assert run_report(0, 1, <<1, 2>>) == {:malformed, {:invalid_bool, 2}}
      assert run_report(0, 1, <<9>>) == {:malformed, {:unsupported_value, 9}}
      assert run_report(9, 0, <<>>) == {:malformed, {:unsupported_value, 9}}
    end

    test "a message type Rust does not know is a raw body with its length" do
      {:ok, wire} = Native.encode_frame(0x02, 0x7F, 1, "zz")

      assert {:ok, %{message_type: 0x7F, body: {:raw, 2}, payload: "zz"}} =
               Native.decode_response(wire)
    end
  end

  describe "concurrent callers" do
    test "many processes share one board; every reply is whole" do
      sim = Sim.new()

      replies =
        1..64
        |> Task.async_stream(
          fn i ->
            {:ok, ping, _} = Session.request(%Session{next_request_id: i}, :ping)
            {:ok, out} = Sim.exchange(sim, ping.wire)
            {i, Session.decode(out.reply)}
          end,
          max_concurrency: 32
        )
        |> Enum.map(fn {:ok, r} -> r end)

      for {i, decoded} <- replies do
        assert {:ok, %{message_type: :pong, request_id: ^i}} = decoded
      end
    end
  end
end
