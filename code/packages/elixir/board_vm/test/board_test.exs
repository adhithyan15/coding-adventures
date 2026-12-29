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

  alias CodingAdventures.BoardVm.{Asm, Board, BoardSupervisor, Native, Workloads}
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

  # The requests the board process sent, decoded by Rust.
  defp sent(link) do
    for wire <- Link.requests(link) do
      {:ok, frame} = Native.decode_response(wire)
      frame
    end
  end

  defp request_types(link), do: link |> sent() |> Enum.map(& &1.message_type)

  # The RUN flag byte of the last request: RUN's payload is program id
  # (u16 LE), then the flags.
  defp last_run_flags(link) do
    %{message_type: :run, payload: <<_id::little-16, flags, _::binary>>} =
      link |> sent() |> List.last()

    flags
  end

  # Reply frames no correct board sends, built by Rust from payloads
  # written out here from BVM01's layouts (little-endian, strings
  # ULEB-prefixed), so a test can say exactly what is wrong with them.
  defp reply(type, id, payload, flags \\ 0x02) do
    {:ok, wire} = Native.encode_frame(flags, type, id, payload)
    wire
  end

  defp str(s), do: <<byte_size(s), s::binary>>

  defp hello_ack(host_nonce, max_frame_payload) do
    <<1, str("b")::binary, str("r")::binary, host_nonce::little-32, 1::little-32,
      max_frame_payload::little-16>>
  end

  defp error_payload(code, request_id),
    do:
      <<code::little-16, request_id::little-16, 0xFFFF::little-16, 0xFFFF_FFFF::little-32,
        str("no")::binary>>

  # Halted (0), one instruction, no returns.
  defp run_report(program_id),
    do: <<program_id::little-16, 0, 1::little-32, 0::little-32, 0, 0, 0>>

  # A module larger than one 256-byte frame: a run of NOPs, then HALT.
  defp big_module(n) do
    {:ok, module} = Asm.assemble(List.duplicate(:nop, n) ++ [:halt], max_stack: 1)
    module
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

      assert request_types(link) == [:hello, :caps_query]
      info = Board.info(board)
      assert info.hello.host_nonce == 0xABCD
      assert info.caps.max_stack_values == 32
      assert MapSet.member?(info.callable, 0x01)
    end

    test "ping" do
      link = link()
      board = board(link)
      assert Board.ping(board) == :ok
      # The empty PING: the Rust host builds no nonce form.
      assert %{message_type: :ping, payload: ""} = link |> sent() |> List.last()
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
      link = link()
      board = board(link)
      module = big_module(1_000)

      assert {:ok, %{total_len: len}} = Board.upload(board, 3, module)
      assert len == byte_size(module)

      # PROGRAM_CHUNK: program id (u16), offset (u32 LE), ULEB length, bytes.
      chunks =
        for %{message_type: :program_chunk, payload: p} <- sent(link) do
          <<_id::little-16, offset::little-32, rest::binary>> = p
          %{offset: offset, bytes: uleb_bytes(rest)}
        end

      assert length(chunks) > 1
      assert Enum.map_join(chunks, & &1.bytes) == module

      # Each chunk starts where the previous one ended.
      ends = Enum.scan(chunks, 0, fn chunk, _ -> chunk.offset + byte_size(chunk.bytes) end)
      assert Enum.map(chunks, & &1.offset) == [0 | Enum.drop(ends, -1)]
      assert {:ok, %{status: :halted}} = Board.run(board, 3)
      # Every chunk filled the board's 256-byte payload but the last.
      assert Enum.all?(Enum.drop(chunks, -1), &(byte_size(&1.bytes) > 240))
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

      assert last_run_flags(link) == 0x01 + 0x02 + 0x04

      assert {:ok, %{status: status}} = Board.stop(board)
      assert status in [:stopped, :halted]

      assert {:ok, %{status: :halted}} = Board.run(board, 1, reset_vm: true)
      assert last_run_flags(link) == 0x01

      assert {:ok, _} = Board.run(board, 1, flags: 0x00)
      assert last_run_flags(link) == 0x00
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

        # run/3 takes the program id as an argument, not an option.
        expected =
          if key == :program_id,
            do: {:error, {:unknown_option, :program_id}},
            else: {:error, {:bad_option, key, value}}

        assert Board.run(board, 1, opts) == expected
      end

      odd = [{:flags, 1, :x}]
      assert Board.run(board, 1, odd) == {:error, {:bad_option, :opts, odd}}

      assert Board.load_and_run(board, Workloads.pulse(), odd) ==
               {:error, {:bad_option, :opts, odd}}

      # Options a call does not take are refused, not ignored: a PING has
      # no nonce form (the Rust host builds none), and a misspelt run
      # option is not silently dropped.
      assert Board.ping(board, nonce: 1) == {:error, {:unknown_option, :nonce}}
      assert Board.run(board, 1, budget: 5) == {:error, {:unknown_option, :budget}}
      assert Board.stop(board, x: 1) == {:error, {:unknown_option, :x}}
      assert Board.reset_vm(board, [:x]) == {:error, {:bad_option, :opts, [:x]}}

      assert Board.upload(board, 1, "m", program_id: 2) ==
               {:error, {:unknown_option, :program_id}}

      assert Board.run(board, 1, program_id: 2) == {:error, {:unknown_option, :program_id}}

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

      assert {:error, {:invalid_program, {:module, :bad_magic}}} =
               Board.load_and_run(board, "not a module")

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
      tiny = reply(0x02, 1, hello_ack(1, 8))

      assert {:error, {:board_link_failed, {:frame_payload_too_small, 8}}} =
               Board.start(
                 transport: {Fake, link: link(faults: [{:reply, tiny}])},
                 nonce: fn -> 1 end
               )

      link = link(faults: [{:reply, tiny}])

      assert {:ok, board} =
               Board.start(
                 transport: {Fake, link: link},
                 min_frame_payload: 8,
                 nonce: fn -> 1 end
               )

      assert Board.ping(board) == :ok
    end

    test "start mistakes that used to crash init are option errors" do
      assert Board.start(transport: {NoSuchTransport, []}) ==
               {:error, {:bad_option, :transport, {NoSuchTransport, []}}}

      assert Board.start(transport: {String, []}) ==
               {:error, {:bad_option, :transport, {String, []}}}

      assert Board.start(transport: {Fake, []}) == {:error, {:bad_option, :link, nil}}
      assert Board.start(transport: {Fake, link: "x"}) == {:error, {:bad_option, :link, "x"}}
      assert Board.start(transport: {Fake, :x}) == {:error, {:bad_option, :link, nil}}

      assert Board.start(transport: {Fake, link: link()}, name: "x") ==
               {:error, {:bad_option, :name, "x"}}

      # A name nobody holds and a dead link are bad links, not :noproc in init.
      assert Board.start(transport: {Fake, link: :nobody_holds_this}) ==
               {:error, {:bad_option, :link, :nobody_holds_this}}

      assert Board.start(transport: {Fake, link: nil}) == {:error, {:bad_option, :link, nil}}

      for bad <- [
            {:global},
            {:via},
            {:via, 1},
            {:global, :a, :b},
            {:via, Registry, :noreg},
            {:via, NoSuchMod, :x},
            {:via, "s", 1},
            false,
            :undefined
          ] do
        assert Board.start(transport: {Fake, link: bad}) == {:error, {:bad_option, :link, bad}},
               inspect(bad)
      end

      assert Board.start(transport: {Fake, link: link()}, name: false) ==
               {:error, {:bad_option, :name, false}}

      via = {:via, NoSuchRegistry, :x}

      assert Board.start(transport: {Fake, link: link()}, name: via) ==
               {:error, {:bad_option, :name, via}}

      # A link registered globally is a valid link.
      {:ok, _} = Link.start_link(name: {:global, :board_vm_global_link})
      assert {:ok, board} = Board.start(transport: {Fake, link: {:global, :board_vm_global_link}})
      assert Board.ping(board) == :ok
      GenServer.stop(board)
    end

    test "crash logs show a module's size, not its bytes" do
      secret = "a constant-pool secret"
      status = %{message: {:upload, 1, secret}, state: %{}}

      assert Board.format_status(status).message ==
               {:upload, 1, {:module_bytes, byte_size(secret)}}

      assert Board.format_status(%{message: {:load_and_run, secret, []}}).message ==
               {:load_and_run, {:module_bytes, byte_size(secret)}, []}

      assert Board.format_status(%{message: :ping}) == %{message: :ping}

      # The :sys debug log records the same call inside its event tuples.
      log = [{:in, {:"$gen_call", {self(), :tag}, {:upload, 1, secret}}}, {:noreply, :s}]

      assert Board.format_status(%{log: log}).log == [
               {:in,
                {:"$gen_call", {self(), :tag}, {:upload, 1, {:module_bytes, byte_size(secret)}}}},
               {:noreply, :s}
             ]

      assert Board.format_status(%{state: :s}) == %{state: :s}
    end

    test "start options are checked before connecting: typos are not ignored" do
      link = link()
      t = {Fake, link: link}

      for {opts, expected} <- [
            {[transport: t, respnse_timeout_ms: 1], {:unknown_option, :respnse_timeout_ms}},
            {[transport: t, response_timeout_ms: "x"], {:bad_option, :response_timeout_ms, "x"}},
            {[transport: t, response_timeout_ms: 0], {:bad_option, :response_timeout_ms, 0}},
            {[transport: t, min_frame_payload: nil], {:bad_option, :min_frame_payload, nil}},
            {[transport: t, nonce: 5], {:bad_option, :nonce, 5}},
            {[transport: :nope], {:bad_option, :transport, :nope}},
            {[], {:bad_option, :transport, nil}},
            {[:x], {:bad_option, :opts, [:x]}}
          ] do
        assert Board.start(opts) == {:error, expected}, inspect(opts)
      end

      assert Link.connections(link) == 0
    end

    test "a module larger than the NIF takes is refused in the caller; the board lives" do
      link = link()
      board = board(link)
      before = length(Link.requests(link))
      big = :binary.copy(<<0>>, 1_048_577)

      assert Board.upload(board, 1, big) ==
               {:error, {:bad_option, :module, {:too_large, 1_048_577}}}

      assert Board.load_and_run(board, big) ==
               {:error, {:bad_option, :module, {:too_large, 1_048_577}}}

      assert length(Link.requests(link)) == before
      assert Board.ping(board) == :ok
    end

    test "a nonce function that returns a non-u32 stops init before connecting" do
      link = link()

      for bad <- [-1, 0x1_0000_0000, :x] do
        assert Board.start(transport: {Fake, link: link}, nonce: fn -> bad end) ==
                 {:error, {:bad_option, :nonce, bad}}
      end

      assert Link.connections(link) == 0
    end

    test "a board with too little frame room for any chunk refuses the upload" do
      # min_frame_payload lets the caller accept a 6-byte board, but a
      # PROGRAM_CHUNK needs 7 bytes of header before its first module byte.
      link = link(faults: [{:reply, reply(0x02, 1, hello_ack(1, 6))}])

      assert {:ok, board} =
               Board.start(
                 transport: {Fake, link: link},
                 min_frame_payload: 6,
                 nonce: fn -> 1 end
               )

      assert {:error, {:frame_payload_too_small, 6}} = Board.upload(board, 1, Workloads.pulse())
    end

    test "start/1 does not link, so a failed handshake does not reach the caller" do
      link = link(refuse_connects: 1)
      Process.flag(:trap_exit, true)
      assert {:error, {:board_link_failed, _}} = Board.start(transport: {Fake, link: link})
      refute_receive {:EXIT, _, _}, 50
    end

    for {fault, reason} <- [
          {:drop, :timeout},
          {{:corrupt, 3}, {:malformed_response, :bad_crc}},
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

    test "an echoed request is never taken for the board's reply" do
      # The program steps and STORE_PROGRAM share the request's message type,
      # and an echo carries its id: only the flags tell them apart.
      calls = [
        &Board.ping/1,
        &Board.stop/1,
        &Board.run(&1, 1),
        &Board.upload(&1, 1, Workloads.toggle())
      ]

      for call <- calls do
        link = link()
        board = board(link)
        Link.add_faults(link, [:echo])
        assert {:error, :response_not_marked} = call.(board)
        assert {:board_link_failed, :response_not_marked} = await_down(board)
      end
    end

    test "a reply for another request is refused" do
      link = link()
      board = board(link)

      stray = reply(0x15, 0x7777, <<>>)

      Link.add_faults(link, [{:reply, stray}])
      assert {:error, {:request_id_mismatch, _, 0x7777}} = Board.ping(board)
      assert {:board_link_failed, _} = await_down(board)
    end

    test "a PONG that carries a payload is refused" do
      link = link()
      board = board(link)
      # Request id 3: after HELLO (1) and CAPS_QUERY (2).
      Link.add_faults(link, [{:reply, reply(0x15, 3, <<9, 9, 9, 9>>)}])
      assert {:error, {:malformed_response, {:unexpected_payload, 4}}} = Board.ping(board)
    end

    test "any fault in the middle of an upload is fatal" do
      link = link()
      board = board(link)
      Link.add_faults(link, [:pass, :pass, :drop])

      assert {:error, :timeout} = Board.upload(board, 1, big_module(1_000))
      assert {:board_link_failed, :timeout} = await_down(board)
    end

    test "a module past the board's max_program_bytes is refused before any byte is sent" do
      link = link()
      board = board(link)
      before = length(Link.requests(link))

      # The virtual board advertises 8,192 program bytes. Sending it would
      # get PAYLOAD_TOO_LARGE mid-upload, which is fatal; refusing it here
      # keeps the board (and, retried, its supervisor) alive.
      for call <- [
            &Board.upload(&1, 1, big_module(9_000)),
            &Board.load_and_run(&1, big_module(9_000))
          ] do
        assert call.(board) == {:error, {:invalid_program, {:too_large, 9_012, 8_192}}}
      end

      assert length(Link.requests(link)) == before
      assert Board.ping(board) == :ok
    end

    test "upload checks the module as load_and_run does" do
      link = link()
      board = board(link)
      before = length(Link.requests(link))

      assert {:error, {:invalid_program, _}} = Board.upload(board, 1, "not a BVM1 module")
      assert length(Link.requests(link)) == before
      assert Board.ping(board) == :ok
    end

    test "a board that refuses the upload on its own is fatal too" do
      link = link()
      board = board(link)
      # Upload's PROGRAM_BEGIN is request 3; the board answers it with
      # ERROR PAYLOAD_TOO_LARGE although the module fits what it advertised.
      Link.add_faults(link, [{:reply, reply(0x13, 3, error_payload(4, 3), 0x06)}])
      assert {:error, {:board, _}} = Board.upload(board, 1, Workloads.pulse())
      assert {:board_link_failed, {:board, _}} = await_down(board)
    end

    test "an over-long frame after a good one in the same read fails the read" do
      link = link()
      board = board(link)
      # PING is request 3. Its PONG arrives, then 2,000 bytes with no frame
      # delimiter: past the Fake's 1,024-byte frame bound.
      junk = :binary.copy(<<1>>, 2_000) <> <<0>>
      Link.add_faults(link, [{:reply, reply(0x15, 3, <<>>) <> junk}])

      assert {:error, :frame_too_large} = Board.ping(board)
    end

    test "a bad call_timeout is an error value, not a crash in the caller" do
      link = link()
      board = board(link)
      assert Board.ping(board, call_timeout: -1) == {:error, {:bad_option, :call_timeout, -1}}

      assert Board.ping(board, call_timeout: :soon) ==
               {:error, {:bad_option, :call_timeout, :soon}}

      assert Board.ping(board, call_timeout: 5_000) == :ok

      # Past Erlang's receive limit GenServer.call would raise after the
      # request was queued, so the board would act on a call the caller
      # saw fail.
      before = length(Link.requests(link))
      too_long = 0x1_0000_0000

      assert Board.ping(board, call_timeout: too_long) ==
               {:error, {:bad_option, :call_timeout, too_long}}

      assert length(Link.requests(link)) == before
    end

    test "a RUN_REPORT for another program is refused" do
      link = link()
      board = board(link)
      {:ok, _} = Board.upload(board, 1, Workloads.pulse())

      # Upload took ids 3..6 (begin, one chunk, end); RUN is id 6.
      Link.add_faults(link, [{:reply, reply(0x09, 6, run_report(2))}])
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

      # PROGRAM_BEGIN echo: program id, format 1, total length 1, CRC 0.
      echo = <<1::little-16, 1, 1::little-32, 0::little-32>>
      Link.add_faults(link, [{:reply, reply(0x05, 3, echo)}])

      assert {:error, {:echo_mismatch, :program_begin, _}} =
               Board.upload(board, 1, Workloads.pulse())
    end

    test "a board that answers HELLO with an ERROR" do
      err = reply(0x13, 1, error_payload(2, 1), 0x06)

      assert {:error, {:board_link_failed, {:board, %{code: 2, reason: :unsupported_version}}}} =
               GenServer.start(Board, transport: {Fake, link: link(faults: [{:reply, err}])})
    end

    test "a handshake that fails stops init" do
      Process.flag(:trap_exit, true)

      assert {:error, {:board_link_failed, :econnrefused}} =
               GenServer.start(Board, transport: {Fake, link: link(refuse_connects: 1)})

      assert {:error, {:board_link_failed, :timeout}} =
               GenServer.start(Board, transport: {Fake, link: link(faults: [:drop])})

      assert {:error, {:board_link_failed, :timeout}} =
               GenServer.start(Board, transport: {Fake, link: link(faults: [:pass, :drop])})

      bad_ack = reply(0x02, 1, hello_ack(999, 256))

      assert {:error, {:board_link_failed, _}} =
               GenServer.start(Board,
                 transport: {Fake, link: link(faults: [{:reply, bad_ack}])},
                 nonce: fn -> 1 end
               )
    end
  end

  describe "under a supervisor" do
    test "BoardSupervisor refuses unknown and bad options" do
      board = [transport: {Fake, link: link()}]

      assert BoardSupervisor.start_link(board: board, max_restart: 100) ==
               {:error, {:unknown_option, :max_restart}}

      assert BoardSupervisor.start_link(board: board, max_restarts: -1) ==
               {:error, {:bad_option, :max_restarts, -1}}

      assert BoardSupervisor.start_link(board: board, max_seconds: 0) ==
               {:error, {:bad_option, :max_seconds, 0}}

      assert BoardSupervisor.start_link(max_restarts: 1) == {:error, {:bad_option, :board, nil}}
      assert BoardSupervisor.start_link([:x]) == {:error, {:bad_option, :opts, [:x]}}

      assert BoardSupervisor.start_link(board: board, name: "x") ==
               {:error, {:bad_option, :name, "x"}}
    end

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

  # The bytes after a ULEB128 length prefix.
  defp uleb_bytes(bin), do: uleb_bytes(bin, 0, 0)

  defp uleb_bytes(<<1::1, low::7, rest::binary>>, shift, acc),
    do: uleb_bytes(rest, shift + 7, acc + Bitwise.bsl(low, shift))

  defp uleb_bytes(<<0::1, low::7, rest::binary>>, shift, acc) do
    len = acc + Bitwise.bsl(low, shift)
    <<bytes::binary-size(len)>> = rest
    bytes
  end
end
