defmodule CodingAdventures.BoardVm.BoardTest do
  # The Board process from below: a fake link delivers exactly the faults a
  # real cable does — a lost frame, a flipped bit, a board that resets, line
  # noise, a stale duplicate, a reply for someone else — and each test
  # checks the failure policy: answer what can be answered, crash on what
  # leaves the link's state ambiguous, and come back clean under the
  # supervisor.
  #
  # Nothing here patches a module: the fault plan is data handed to the
  # injected transport (CI-S16).
  use ExUnit.Case, async: true

  # A Board that stops on purpose logs its crash report; keep test output
  # quiet (the reports are still shown for a failing test).
  @moduletag :capture_log

  alias CodingAdventures.BoardVm.{Board, BoardSupervisor, Frame, Payload, Workloads}
  alias CodingAdventures.BoardVm.Transport.Fake
  alias CodingAdventures.BoardVm.Transport.Fake.Link

  defp link(opts \\ []) do
    {:ok, link} = Link.start_link(opts)
    link
  end

  defp board(link, opts \\ []) do
    {:ok, board} = GenServer.start(Board, [transport: {Fake, link: link}] ++ opts)
    # Monitor at once, so a board that stops reports its real exit reason
    # rather than :noproc.
    Process.monitor(board)
    board
  end

  defp request_types(link) do
    link
    |> Link.requests()
    |> Enum.map(fn raw ->
      {:ok, frame} = Frame.decode_raw(raw)
      frame.message_type
    end)
  end

  # The exit reason of a board started by board/2, whose monitor was set
  # while it was alive.
  defp await_down(pid) do
    assert_receive {:DOWN, _ref, :process, ^pid, reason}, 1_000
    reason
  end

  # Wait for any process to be gone, whatever the reason.
  defp await_gone(pid) do
    ref = Process.monitor(pid)
    assert_receive {:DOWN, ^ref, :process, ^pid, _reason}, 1_000
  end

  describe "the happy path" do
    test "start handshakes: HELLO then CAPS_QUERY" do
      link = link()
      board = board(link, nonce: fn -> 0xABCD end)

      assert request_types(link) == [0x01, 0x03]
      info = Board.info(board)
      assert info.hello.host_nonce == 0xABCD
      assert info.caps.max_stack_values == 32
      assert MapSet.member?(info.callable, 0x01)
    end

    test "ping, in the legacy and the strict form" do
      board = board(link())
      assert Board.ping(board) == :ok
      assert Board.ping(board, nonce: 0x1234_5678) == :ok
    end

    test "load_and_run runs the BVM20 workloads with the Rust VM's results" do
      board = board(link())

      assert {:ok, report} =
               Board.load_and_run(board, Workloads.mix(), instruction_budget: 100_000)

      assert report.status == :halted
      assert report.returns == [{:u32, 991_168_396}]
      assert report.instructions_executed == 7445

      assert {:ok, %{status: :halted}} =
               Board.load_and_run(board, Workloads.pulse(), program_id: 9)
    end

    test "an upload larger than one frame is sent in offset chunks" do
      link = link(sim_opts: [max_frame_payload: 32])
      board = board(link)
      module = Workloads.mix()

      assert {:ok, %{total_len: len}} = Board.upload(board, 3, module)
      assert len == byte_size(module)

      chunks =
        for raw <- Link.requests(link),
            {:ok, %{message_type: 0x06, payload: p}} <- [Frame.decode_raw(raw)],
            {:ok, chunk} <- [Payload.decode_program_chunk(p)],
            do: chunk

      assert length(chunks) > 1
      assert Enum.map_join(chunks, & &1.bytes) == module

      # Each chunk starts where the previous one ended.
      ends = Enum.scan(chunks, 0, fn chunk, _ -> chunk.offset + byte_size(chunk.bytes) end)
      assert Enum.map(chunks, & &1.offset) == [0 | Enum.drop(ends, -1)]
      assert {:ok, %{status: :halted}} = Board.run(board, 3)
    end

    test "a budget-limited run, then stop and reset_vm" do
      board = board(link())
      assert {:ok, _} = Board.upload(board, 1, Workloads.toggle())

      assert {:ok, %{status: status}} = Board.run(board, 1, instruction_budget: 10)
      assert status in [:budget_exceeded, :running]
      assert {:ok, %{}} = Board.stop(board)
      assert Board.reset_vm(board) == :ok
      assert Process.alive?(board)
    end
  end

  describe "run options" do
    test "booleans choose the RUN flags; a background run is stopped with stop/1" do
      link = link()
      board = board(link)
      {:ok, _} = Board.upload(board, 1, Workloads.toggle())

      assert {:ok, %{status: :running}} =
               Board.run(board, 1, background: true, keep_handles: true, instruction_budget: 50)

      {:ok, run} = Link.requests(link) |> List.last() |> Frame.decode_raw()
      {:ok, request} = Payload.decode_run_request(run.payload)
      assert request.flags == 0x01 + 0x02 + 0x04

      assert {:ok, %{status: status}} = Board.stop(board)
      assert status in [:stopped, :halted]

      assert {:ok, %{status: :halted}} = Board.run(board, 1, reset_vm: true)
      {:ok, run} = Link.requests(link) |> List.last() |> Frame.decode_raw()
      assert {:ok, %{flags: 0x01}} = Payload.decode_run_request(run.payload)

      assert {:ok, _} = Board.run(board, 1, flags: 0x00)
      {:ok, run} = Link.requests(link) |> List.last() |> Frame.decode_raw()
      assert {:ok, %{flags: 0x00}} = Payload.decode_run_request(run.payload)
    end
  end

  describe "bad run options" do
    test "are refused in the caller, and the board keeps working" do
      link = link()
      board = board(link)
      before = length(Link.requests(link))

      for {opts, bad} <- [
            {[reset_vm: nil], {:reset_vm, nil}},
            {[background: "yes"], {:background, "yes"}},
            {[flags: 256], {:flags, 256}},
            {[flags: 0x08], {:flags, 0x08}},
            {[reset_vm: true, reset_vm: :x], {:reset_vm, :x}},
            {[instruction_budget: -1], {:instruction_budget, -1}},
            {[time_budget_ms: 1.5], {:time_budget_ms, 1.5}},
            {[program_id: 0x1_0000], {:program_id, 0x1_0000}}
          ] do
        {key, value} = bad

        assert Board.load_and_run(board, Workloads.pulse(), opts) ==
                 {:error, {:bad_option, key, value}}

        assert Board.run(board, 1, opts) == {:error, {:bad_option, key, value}}
      end

      odd = [{:flags, 1, :x}]
      assert Board.run(board, 1, odd) == {:error, {:bad_option, :opts, odd}}

      assert Board.load_and_run(board, Workloads.pulse(), odd) ==
               {:error, {:bad_option, :opts, odd}}

      for nonce <- [-1, 0x1_0000_0000, "x"] do
        assert Board.ping(board, nonce: nonce) == {:error, {:bad_option, :nonce, nonce}}
      end

      assert Board.upload(board, 1, :not_binary) == {:error, {:bad_option, :module, :not_binary}}

      for id <- [-1, 0x1_0000, "x"] do
        assert Board.run(board, id) == {:error, {:bad_option, :program_id, id}}

        assert Board.upload(board, id, Workloads.pulse()) ==
                 {:error, {:bad_option, :program_id, id}}
      end

      assert length(Link.requests(link)) == before
      assert Board.ping(board) == :ok
    end
  end

  describe "refusals from above" do
    test "a program the board cannot run is refused before any byte is sent" do
      link = link()
      board = board(link)
      before = length(Link.requests(link))

      deep = CodingAdventures.BoardVm.Dsl.compile_ast(quote(do: halt()), :any, max_stack: 200)

      assert {:error, {:invalid_program, :declared_stack_too_large}} =
               Board.load_and_run(board, deep)

      assert {:error, {:invalid_program, :bad_magic}} = Board.load_and_run(board, "not a module")
      assert {:error, {:invalid_program, {:not_a_module, 7}}} = Board.load_and_run(board, 7)

      pwm = CodingAdventures.BoardVm.Dsl.compile_ast(quote(do: pwm_write(1, 2)), :any)

      assert {:error, {:invalid_program, {:unsupported_capability, _}}} =
               Board.load_and_run(board, pwm)

      assert length(Link.requests(link)) == before
      assert Process.alive?(board)
    end

    test "a board error is an answer, not a crash" do
      board = board(link())
      # No program 42 was uploaded: the board says so, by name and by number.
      assert {:error, {:board, %{reason: :invalid_program, code: 0x200}}} = Board.run(board, 42)
      assert Process.alive?(board)
      assert Board.ping(board) == :ok
    end
  end

  describe "faults from below" do
    test "a board that advertises almost no frame room is refused at the handshake" do
      # Eight bytes of payload would leave one byte per upload chunk: a board
      # could stretch a 4 KB upload into hours of round trips.
      link = link(sim_opts: [max_frame_payload: 8])

      assert {:error, {:board_link_failed, {:frame_payload_too_small, 8}}} =
               Board.start(transport: {Fake, link: link})

      assert {:ok, board} =
               Board.start(transport: {Fake, link: link}, min_frame_payload: 8)

      assert Board.ping(board) == :ok
    end

    test "start/1 does not link, so a failed handshake does not reach the caller" do
      link = link(refuse_connects: 1)
      Process.flag(:trap_exit, true)
      assert {:error, {:board_link_failed, _}} = Board.start(transport: {Fake, link: link})
      refute_receive {:EXIT, _, _}, 50
    end

    for {fault, reason} <- [
          {:drop, :timeout},
          {{:corrupt, 3}, :bad_crc},
          {:reset, :closed},
          {{:garbage, <<1, 2, 3, 0>>}, :any},
          {:duplicate, {:request_id_mismatch, :_, :_}}
        ] do
      @fault fault
      @reason reason
      test "#{inspect(fault)} fails the call and stops the process" do
        link = link()
        board = board(link)
        Link.add_faults(link, [@fault])

        assert {:error, got} = Board.ping(board)

        case @reason do
          :any -> :ok
          {:request_id_mismatch, _, _} -> assert match?({:request_id_mismatch, _, _}, got)
          other -> assert got == other
        end

        assert {:board_link_failed, ^got} = await_down(board)
      end
    end

    test "a reply for another request is refused" do
      link = link()
      board = board(link)

      stray =
        Frame.encode(%{flags: 0x02, message_type: 0x15, request_id: 0x7777, payload: <<>>})

      Link.add_faults(link, [{:reply, stray}])
      assert {:error, {:request_id_mismatch, _, 0x7777}} = Board.ping(board)
      assert {:board_link_failed, _} = await_down(board)
    end

    test "a strict PONG with the wrong nonce is refused" do
      link = link()
      board = board(link)

      # Request id 3: after HELLO (1) and CAPS_QUERY (2).
      wrong =
        Frame.encode(%{flags: 0x02, message_type: 0x15, request_id: 3, payload: <<9, 9, 9, 9>>})

      Link.add_faults(link, [{:reply, wrong}])
      assert {:error, {:pong_nonce_mismatch, 1, _}} = Board.ping(board, nonce: 1)
    end

    test "any fault in the middle of an upload is fatal" do
      link = link(sim_opts: [max_frame_payload: 32])
      board = board(link)
      Link.add_faults(link, [:pass, :pass, :drop])

      assert {:error, :timeout} = Board.upload(board, 1, Workloads.mix())
      assert {:board_link_failed, :timeout} = await_down(board)
    end

    test "a board that refuses the upload is fatal too" do
      link = link(sim_opts: [max_program_bytes: 16])
      board = board(link)
      assert {:error, {:board, _}} = Board.upload(board, 1, Workloads.mix())
      assert {:board_link_failed, {:board, _}} = await_down(board)
    end

    test "a RUN_REPORT for another program is refused" do
      link = link()
      board = board(link)
      {:ok, _} = Board.upload(board, 1, Workloads.pulse())

      # Upload took ids 3..6 (begin, one chunk, end); RUN is id 6.
      report =
        Payload.encode_run_report(%{
          program_id: 2,
          status: :halted,
          instructions_executed: 1,
          elapsed_ms: 0,
          stack_depth: 0,
          open_handles: 0,
          returns: []
        })

      wrong = Frame.encode(%{flags: 0x02, message_type: 0x09, request_id: 6, payload: report})
      Link.add_faults(link, [{:reply, wrong}])
      assert {:error, {:run_report_program_mismatch, 2}} = Board.run(board, 1)
      assert {:board_link_failed, _} = await_down(board)
    end

    test "a fault during load_and_run's upload is fatal" do
      link = link()
      board = board(link)
      Link.add_faults(link, [:pass, :drop])
      assert {:error, :timeout} = Board.load_and_run(board, Workloads.pulse())
      assert {:board_link_failed, :timeout} = await_down(board)
    end

    test "a wrong upload echo is fatal" do
      link = link()
      board = board(link)

      echo =
        Payload.encode_program_begin(%{program_id: 1, format: 1, total_len: 1, program_crc32: 0})

      wrong = Frame.encode(%{flags: 0x02, message_type: 0x05, request_id: 3, payload: echo})
      Link.add_faults(link, [{:reply, wrong}])

      assert {:error, {:echo_mismatch, :program_begin, _}} =
               Board.upload(board, 1, Workloads.pulse())
    end

    test "a board that answers HELLO with an ERROR" do
      err =
        Payload.encode_error(%{
          code: 2,
          request_id: 1,
          program_id: 0xFFFF,
          bytecode_offset: 0xFFFF_FFFF,
          message: "no"
        })

      reply = Frame.encode(%{flags: 0x06, message_type: 0x13, request_id: 1, payload: err})

      assert {:error, {:board_link_failed, {:board, %{code: 2, reason: :unsupported_version}}}} =
               GenServer.start(Board, transport: {Fake, link: link(faults: [{:reply, reply}])})
    end

    test "a handshake that fails stops init" do
      Process.flag(:trap_exit, true)

      assert {:error, {:board_link_failed, :econnrefused}} =
               GenServer.start(Board, transport: {Fake, link: link(refuse_connects: 1)})

      assert {:error, {:board_link_failed, :timeout}} =
               GenServer.start(Board, transport: {Fake, link: link(faults: [:drop])})

      assert {:error, {:board_link_failed, :timeout}} =
               GenServer.start(Board, transport: {Fake, link: link(faults: [:pass, :drop])})

      bad_ack =
        Frame.encode(%{
          flags: 0x02,
          message_type: 0x02,
          request_id: 1,
          payload:
            Payload.encode_hello_ack(%{
              selected_version: 1,
              board_name: "b",
              runtime_name: "r",
              host_nonce: 999,
              board_nonce: 1,
              max_frame_payload: 256
            })
        })

      assert {:error, {:board_link_failed, _}} =
               GenServer.start(Board,
                 transport: {Fake, link: link(faults: [{:reply, bad_ack}])},
                 nonce: fn -> 1 end
               )
    end
  end

  describe "under a supervisor" do
    test "a link failure restarts the board, which reconnects and handshakes" do
      link = link()
      {:ok, sup} = BoardSupervisor.start_link(board: [transport: {Fake, link: link}])
      first = BoardSupervisor.board(sup)
      assert Link.connections(link) == 1

      Link.add_faults(link, [:reset])
      assert {:error, :closed} = Board.ping(first)
      await_gone(first)

      second = wait_for_board(sup, first)
      assert second != first
      assert Link.connections(link) == 2
      assert Board.ping(second) == :ok
      assert {:ok, %{status: :halted}} = Board.load_and_run(second, Workloads.pulse())
    end

    test "a link that never comes back exhausts the restart intensity" do
      Process.flag(:trap_exit, true)
      link = link()

      {:ok, sup} =
        BoardSupervisor.start_link(
          board: [transport: {Fake, link: link}],
          max_restarts: 2,
          max_seconds: 5
        )

      Link.add_faults(link, List.duplicate(:drop, 10))
      assert {:error, :timeout} = Board.ping(BoardSupervisor.board(sup))
      assert_receive {:EXIT, ^sup, :shutdown}, 2_000
    end

    test "a named supervisor" do
      name = :"sup_#{System.unique_integer([:positive])}"
      {:ok, _} = BoardSupervisor.start_link(name: name, board: [transport: {Fake, link: link()}])
      assert Board.ping(BoardSupervisor.board(name)) == :ok
    end

    test "a named board and a child spec" do
      link = link()
      name = :"board_#{System.unique_integer([:positive])}"
      start_supervised!({Board, id: :b, name: name, transport: {Fake, link: link}})
      assert Board.ping(name) == :ok
    end
  end

  defp wait_for_board(sup, old, tries \\ 50) do
    case BoardSupervisor.board(sup) do
      pid when is_pid(pid) and pid != old ->
        pid

      _ when tries > 0 ->
        Process.sleep(10)
        wait_for_board(sup, old, tries - 1)
    end
  end
end
