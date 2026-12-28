defmodule CodingAdventures.BoardVm.SimTest do
  # The virtual board: the interpreter's fault model and the BVM01 endpoint
  # in front of it. Faults here are the board's answers to bad programs
  # that slipped past (or never met) a validator.
  use ExUnit.Case, async: true

  alias CodingAdventures.BoardVm.{Bvm1, Frame, Op, Payload, Session, Sim, Workloads}
  alias CodingAdventures.BoardVm.Sim.Machine

  import Bitwise, only: [|||: 2]

  defp module(ops, max_stack \\ 8, pool \\ <<>>) do
    Bvm1.encode(%{flags: 0, max_stack: max_stack, code: Op.encode_all(ops), const_pool: pool})
  end

  defp exec(ops, opts \\ []) do
    {:ok, m} =
      Machine.execute(
        module(ops, Keyword.get(opts, :max_stack, 8), Keyword.get(opts, :pool, <<>>)),
        opts
      )

    m
  end

  defp fault(ops, opts \\ []) do
    m = exec(ops, opts)
    assert m.status == :faulted
    m.fault
  end

  describe "Machine" do
    test "stack and type faults" do
      assert fault([:drop]) == {:stack_underflow, 0}
      assert fault([:push_true, :push_true], max_stack: 1) == {:stack_overflow, 1}
      assert fault([:push_true, :nez_u32]) == {:type_mismatch, 1}
      assert fault([{:push_u8, 1}, :bool_to_u32]) == {:type_mismatch, 2}
      assert fault([{:push_u8, 1}, {:jump_if_true_s8, 0}]) == {:type_mismatch, 2}
      assert fault([{:local_get, 0}, {:push_u8, 1}, :add_u32]) == {:type_mismatch, 4}
    end

    test "bytecode faults the validator would have caught" do
      assert fault([{:jump_s8, 5}]) == {:invalid_bytecode, 0}
      assert fault([{:local_get, 9}]) == {:invalid_bytecode, 0}
      assert fault([{:push_bytes, 0, 4}], pool: "ab") == {:invalid_bytecode, 0}

      {:ok, m} = Machine.execute(Bvm1.encode(%{flags: 0, max_stack: 2, code: <<0x02>>}))
      assert m.fault == {:invalid_bytecode, 0}
    end

    test "capability faults" do
      open = [{:push_u8, 2}, {:push_u8, 1}, {:call_u8, 0x01}]
      assert fault([{:push_u8, 2}, {:push_u8, 9}, {:call_u8, 0x01}]) == {:type_mismatch, 4}
      assert fault(open ++ open) == {:resource_busy, 10}
      assert fault(open, max_handles: 0) == {:resource_busy, 4}

      assert fault([{:push_u8, 1}, {:push_u8, 1}, {:call_u8, 0x20}]) ==
               {:unsupported_capability, 4}

      # Close a handle, then use it.
      assert fault(open ++ [:dup, {:call_u8, 0x04}, :push_true, {:call_u8, 0x02}]) ==
               {:handle_not_found, 10}

      assert fault([:push_true, {:call_u8, 0x10}]) == {:type_mismatch, 1}
    end

    test "every arithmetic op, with wrapping" do
      run = fn op, a, b -> exec([{:push_u32, a}, {:push_u32, b}, op, :return_top]).returns end
      assert run.(:sub_u32, 0, 1) == [u32: 0xFFFF_FFFF]
      assert run.(:mul_u32, 0x1_0000, 0x1_0000) == [u32: 0]
      assert run.(:and_u32, 6, 3) == [u32: 2]
      assert run.(:or_u32, 6, 3) == [u32: 7]
      assert run.(:xor_u32, 6, 3) == [u32: 5]
      assert run.(:shl_u32, 1, 33) == [u32: 2]
      assert run.(:shr_u32, 8, 35) == [u32: 1]
      assert run.(:eq_u32, 4, 4) == [bool: true]
      assert run.(:lt_u32, 5, 4) == [bool: false]
    end

    test "stack shuffles, bytes and time" do
      assert exec([{:push_u8, 1}, {:push_u8, 2}, :swap, :return_top]).returns == [u8: 1]
      assert exec([{:push_u8, 1}, {:push_u8, 2}, :over, :return_top]).returns == [u8: 1]
      assert exec([{:push_bytes, 1, 2}, :return_top], pool: "abc").returns == [bytes: "bc"]
      assert exec([{:push_i16, -2}, :push_false, :drop, :return_top]).returns == [i16: -2]

      m = exec([{:push_u16, 250}, {:call_u8, 0x10}, {:call_u8, 0x11}, :return_top])
      assert m.returns == [u32: 250]
      assert m.elapsed_ms == 250
    end

    test "a budget pauses the machine and run/2 resumes it" do
      {:ok, parsed} = Bvm1.parse(Workloads.toggle())
      m = parsed |> Machine.new() |> Machine.run(100)
      assert m.status == :budget_exceeded
      assert m.executed == 100
      m = Machine.run(m, 1_000_000)
      assert m.status == :halted
      assert m.executed == 7009
    end

    test "running off the end halts; reads follow the injected level" do
      assert exec([:nop]).status == :halted

      read = [{:push_u8, 4}, {:push_u8, 0}, {:call_u8, 0x01}, {:call_u8, 0x03}, :return_top]
      assert exec(read).returns == [bool: false]
      assert exec(read, read_level: fn 4, 0 -> 1 end).returns == [bool: true]
      assert Machine.default_read_level(4, 2) == 1
    end

    test "execute refuses what does not parse" do
      assert Machine.execute("nope") == {:error, :too_short}
    end
  end

  describe "endpoint" do
    defp send_req(sim, session, build) do
      {id, wire, session} = build.(session)
      {[reply], sim} = Sim.handle_wire(sim, wire)
      {:ok, frame} = Frame.decode_wire(reply)
      {Session.admit(frame, id, :pong) |> unwrap(frame), sim, session}
    end

    # Admit any reply type: return {:ok, frame} or {:board_error, error}.
    defp unwrap({:board_error, error}, _frame), do: {:board_error, error}
    defp unwrap(_, frame), do: {:ok, frame}

    defp upload(sim, session, id, bytes) do
      {{:ok, _}, sim, session} = send_req(sim, session, &Session.program_begin(&1, id, bytes))
      {{:ok, _}, sim, session} = send_req(sim, session, &Session.program_chunk(&1, id, 0, bytes))
      send_req(sim, session, &Session.program_end(&1, id))
    end

    # A program the validator accepts that loops forever around a write: the
    # cheapest way for a peer to ask the board for unbounded work.
    defp forever_writing do
      {:ok, module} =
        CodingAdventures.BoardVm.Asm.assemble(
          [
            {:push_u8, 2},
            {:push_u8, 1},
            {:call_u8, 0x01},
            {:local_set, 0},
            {:label, :top},
            {:local_get, 0},
            :push_true,
            {:call_u8, 0x02},
            {:jump, :top}
          ],
          max_stack: 2
        )

      module
    end

    test "a RUN cannot buy more work than the board allows" do
      sim = Sim.new(max_instruction_budget: 10_000, max_events: 500)
      s = Session.new()
      {{:ok, _}, sim, s} = upload(sim, s, 1, forever_writing())

      # The largest budget the wire can carry is clamped, and the history keeps
      # only the newest events, however many runs ask.
      {{:ok, frame}, sim, s} = send_req(sim, s, &Session.run(&1, 1, 0x02, 0xFFFF_FFFF, 1))
      {:ok, report} = Payload.decode_run_report(frame.payload)
      assert report.instructions_executed <= 10_000
      assert length(Sim.events(sim)) == 500

      {{:ok, _}, sim, _} = send_req(sim, s, &Session.run(&1, 1, 0x02, 0xFFFF_FFFF, 1))
      assert length(Sim.events(sim)) == 500
      assert sim.machine.events_dropped > 0
    end

    test "HELLO with no common version, and a malformed HELLO" do
      sim = Sim.new()
      s = Session.new()

      bad_version =
        Payload.encode_hello(%{min_version: 2, max_version: 3, host_name: "h", host_nonce: 1})

      {{:board_error, %{code: 2}}, _, s} =
        send_req(sim, s, &Session.request(&1, :hello, bad_version))

      {{:board_error, %{code: 1}}, _, _} = send_req(sim, s, &Session.request(&1, :hello, <<1>>))
    end

    test "unsupported messages and board-only types" do
      sim = Sim.new()
      s = Session.new()

      {{:board_error, %{code: 3}}, _, _} =
        send_req(sim, s, &Session.request(&1, :store_program, <<1, 0, 0, 0>>))

      # A board-to-host type sent as a request is dropped without a reply.
      {_id, wire, _} = Session.request(s, :hello_ack, <<>>)
      assert Sim.handle_wire(sim, wire) == {[], sim}
      assert Sim.handle_wire(sim, <<1, 2, 3, 0>>) == {[], sim}
      assert Sim.handle_wire(sim, <<0x55>>) == {[], sim}
    end

    test "upload refusals" do
      sim = Sim.new(max_program_bytes: 8)
      s = Session.new()
      big = Workloads.pulse()

      {{:board_error, %{code: 4}}, sim, s} = send_req(sim, s, &Session.program_begin(&1, 1, big))

      {{:board_error, %{code: 1}}, sim, s} =
        send_req(sim, s, &Session.request(&1, :program_begin, <<1>>))

      {{:board_error, %{code: 0x200}}, sim, s} =
        send_req(sim, s, &Session.program_chunk(&1, 1, 0, "x"))

      {{:board_error, %{code: 1}}, sim, s} =
        send_req(sim, s, &Session.request(&1, :program_chunk, <<1>>))

      {{:board_error, %{code: 0x200}}, sim, s} = send_req(sim, s, &Session.program_end(&1, 1))

      {{:board_error, %{code: 1}}, _, _} =
        send_req(sim, s, &Session.request(&1, :program_end, <<1>>))
    end

    test "an incomplete upload, a bad CRC and invalid bytecode are refused at END" do
      sim = Sim.new()
      s = Session.new()
      mod = Workloads.pulse()

      {{:ok, _}, sim, s} = send_req(sim, s, &Session.program_begin(&1, 1, mod))

      {{:ok, _}, sim, s} =
        send_req(sim, s, &Session.program_chunk(&1, 1, 0, binary_part(mod, 0, 10)))

      {{:board_error, %{code: 0x200}}, sim, s} = send_req(sim, s, &Session.program_end(&1, 1))

      {{:board_error, %{code: 0x200}}, sim, s} =
        upload(sim, s, 1, mod)
        |> then(fn {_, sim, s} ->
          # Re-upload with a lying CRC.
          begin =
            Payload.encode_program_begin(%{
              program_id: 2,
              format: 1,
              total_len: byte_size(mod),
              program_crc32: 0
            })

          {{:ok, _}, sim, s} = send_req(sim, s, &Session.request(&1, :program_begin, begin))
          {{:ok, _}, sim, s} = send_req(sim, s, &Session.program_chunk(&1, 2, 0, mod))
          send_req(sim, s, &Session.program_end(&1, 2))
        end)

      bad = module([:drop])
      {{:board_error, %{code: 0x201}}, _, _} = upload(sim, s, 3, bad)
    end

    test "chunks may arrive out of order and overlap" do
      sim = Sim.new()
      s = Session.new()
      mod = Workloads.pulse()
      half = div(byte_size(mod), 2)

      {{:ok, _}, sim, s} = send_req(sim, s, &Session.program_begin(&1, 1, mod))

      {{:ok, _}, sim, s} =
        send_req(
          sim,
          s,
          &Session.program_chunk(&1, 1, half, binary_part(mod, half, byte_size(mod) - half))
        )

      {{:ok, _}, sim, s} =
        send_req(sim, s, &Session.program_chunk(&1, 1, 0, binary_part(mod, 0, half + 3)))

      {{:ok, _}, sim, s} = send_req(sim, s, &Session.program_end(&1, 1))
      {{:ok, frame}, _sim, _} = send_req(sim, s, &Session.run(&1, 1, 1, 0, 0))
      assert {:ok, %{status: :halted}} = Payload.decode_run_report(frame.payload)
    end

    test "background runs continue across RUN requests, then STOP" do
      sim = Sim.new()
      s = Session.new()
      {{:ok, _}, sim, s} = upload(sim, s, 1, Workloads.toggle())

      # reset + background, a small slice
      {{:ok, f1}, sim, s} = send_req(sim, s, &Session.run(&1, 1, 0x01 ||| 0x04, 50, 0))

      assert {:ok, %{status: :running, instructions_executed: 50}} =
               Payload.decode_run_report(f1.payload)

      # continue (no reset)
      {{:ok, f2}, sim, s} = send_req(sim, s, &Session.run(&1, 1, 0x04, 50, 0))
      assert {:ok, %{instructions_executed: 100}} = Payload.decode_run_report(f2.payload)

      {{:ok, f3}, sim, s} = send_req(sim, s, &Session.stop/1)
      assert {:ok, %{status: :stopped, program_id: 1}} = Payload.decode_run_report(f3.payload)
      assert sim.machine == nil

      # keep_handles (0x02) keeps a halted machine around.
      {{:ok, _}, sim, s} = send_req(sim, s, &Session.run(&1, 1, 0x01 ||| 0x02, 0, 0))
      assert sim.machine != nil
      {{:ok, _}, sim, _} = send_req(sim, s, &Session.reset_vm/1)
      assert sim.machine == nil
    end

    test "RUN for a missing program, a malformed RUN, and a STOP with nothing loaded" do
      sim = Sim.new()
      s = Session.new()
      {{:board_error, %{code: 0x200}}, sim, s} = send_req(sim, s, &Session.run(&1, 9, 1, 0, 0))
      {{:board_error, %{code: 1}}, sim, s} = send_req(sim, s, &Session.request(&1, :run, <<1>>))
      {{:ok, f}, _, _} = send_req(sim, s, &Session.stop/1)
      assert {:ok, %{program_id: 0, status: :stopped}} = Payload.decode_run_report(f.payload)
    end

    test "events accumulate across runs, oldest first" do
      sim = Sim.new()
      s = Session.new()
      {{:ok, _}, sim, s} = upload(sim, s, 1, Workloads.pulse())
      {{:ok, _}, sim, _} = send_req(sim, s, &Session.run(&1, 1, 1, 0, 0))
      assert hd(Sim.events(sim)) == {1, 2, 1}
      assert List.last(Sim.events(sim)) == {4, 2, 0}
    end

    test "a CAPS report lists vendor ids too" do
      sim = Sim.new(capabilities: [0x01, 0xFF00])
      {_id, wire, _} = Session.caps_query(Session.new())
      {[reply], _} = Sim.handle_wire(sim, wire)
      {:ok, frame} = Frame.decode_wire(reply)
      {:ok, report} = Payload.decode_caps_report(frame.payload)
      assert Enum.any?(report.capabilities, &(&1.name == "vendor"))
    end
  end
end
