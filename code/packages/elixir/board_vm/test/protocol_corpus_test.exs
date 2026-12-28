defmodule CodingAdventures.BoardVm.ProtocolCorpusTest do
  # The shared BVM09 corpus, consumed in full.
  #
  # Every expected value in these files was written by an independent Python
  # reference (`reference.py`), not by this codec or the Rust one. A row
  # passes when this SDK decodes the input to exactly the listed fields (or
  # fails with exactly the listed error category) and re-encodes the decoded
  # value back to the canonical bytes.
  use ExUnit.Case, async: true

  alias CodingAdventures.BoardVm.{Crc, Frame, Payload, Session, Sim}
  import CodingAdventures.BoardVm.Test.Fixtures

  @frames protocol_path("frames.tsv")

  describe "frames.tsv" do
    test "is the pinned 150-row slice-1 corpus" do
      text = File.read!(@frames)

      assert String.starts_with?(
               text,
               "# bvm-protocol-corpus-v1\nid\toperation\tinput_hex\texpected\n"
             )

      refute String.contains?(text, "\r")
      rows = tsv(@frames)
      assert length(rows) == 150
      assert rows |> Enum.map(& &1["id"]) |> Enum.uniq() |> length() == 150
    end

    for row <- tsv(Path.expand("../../../../fixtures/board-vm/protocol/v1/frames.tsv", __DIR__)) do
      @row row
      test "#{row["id"]} (#{row["operation"]})" do
        check_row(@row)
      end
    end
  end

  defp check_row(%{"operation" => "crc16", "input_hex" => input, "expected" => "crc16=" <> crc}) do
    assert Crc.crc16(unhex(input)) == String.to_integer(crc, 16)
  end

  defp check_row(%{"operation" => op, "input_hex" => input_hex, "expected" => expected} = row) do
    input = unhex(input_hex)

    case expected do
      "error=" <> category ->
        result = decode(op, input)

        assert match?({:error, _}, result),
               "#{row["id"]}: expected #{category}, got #{inspect(result)}"

        {:error, reason} = result
        assert category(reason) == category, "#{row["id"]}: #{inspect(reason)}"

      _ ->
        assert {:ok, decoded} = decode(op, input), "#{row["id"]}"
        accept(op, decoded, input, expected)
    end
  end

  # -- decoders by operation --------------------------------------------------

  defp decode("raw", input), do: Frame.decode_raw(input)
  defp decode("frame", input), do: Frame.decode_wire(input)
  defp decode("hello", input), do: with_frame(input, &Payload.decode_hello/1)
  defp decode("ping", input), do: with_frame(input, &Payload.decode_nonce/1)
  defp decode("pong", input), do: Payload.decode_nonce(input)
  defp decode("hello_ack", input), do: Payload.decode_hello_ack(input)
  defp decode("capability", input), do: Payload.decode_capability(input)

  defp decode("caps_header", input) do
    with {:ok, header, rest} <- Payload.decode_caps_header(input), do: {:ok, {header, rest}}
  end

  defp decode("program_begin", input), do: Payload.decode_program_begin(input)
  defp decode("program_chunk", input), do: Payload.decode_program_chunk(input)
  defp decode("program_end", input), do: Payload.decode_program_end(input)
  defp decode("run_request", input), do: Payload.decode_run_request(input)

  defp decode("run_report_header", input) do
    with {:ok, header, rest} <- Payload.decode_run_report_header(input), do: {:ok, {header, rest}}
  end

  defp decode("store_program", input), do: Payload.decode_store_program(input)
  defp decode("error", input), do: Payload.decode_error(input)
  defp decode("value", input), do: Payload.decode_value(input)

  defp with_frame(input, payload_decoder) do
    with {:ok, frame} <- Frame.decode_wire(input),
         {:ok, payload} <- payload_decoder.(frame.payload),
         do: {:ok, {frame, payload}}
  end

  # -- the closed error vocabulary (BVM09) -------------------------------------

  defp category({tag, detail}) when is_atom(tag) and is_integer(detail), do: "#{tag}:#{detail}"
  defp category(tag) when is_atom(tag), do: Atom.to_string(tag)

  # -- accepted rows ------------------------------------------------------------

  defp fields(expected, name) do
    [prefix | canonical] = String.split(expected, ";canonical=")
    tag = name <> "="
    ^tag <> values = prefix
    {String.split(values, ","), Enum.map(canonical, &unhex/1)}
  end

  defp assert_frame(frame, ["v1", flags, type, id, payload_hex]) do
    assert frame.flags == String.to_integer(flags)
    assert frame.message_type == String.to_integer(type)
    assert frame.request_id == String.to_integer(id)
    assert frame.payload == unhex(payload_hex)
  end

  defp accept("raw", frame, input, expected) do
    {values, canonical} = fields(expected, "raw")
    assert_frame(frame, values)
    assert Frame.encode_raw(frame) == List.first(canonical, input)
  end

  defp accept("frame", frame, input, expected) do
    {values, canonical} = fields(expected, "frame")
    assert_frame(frame, values)
    assert Frame.encode(frame) == List.first(canonical, input)
  end

  defp accept("hello", {frame, hello}, input, expected) do
    {values, []} = fields(expected, "hello")
    {frame_values, [min, max, name, nonce]} = Enum.split(values, 5)
    assert_frame(frame, frame_values)

    assert hello == %{
             min_version: String.to_integer(min),
             max_version: String.to_integer(max),
             host_name: unhex(name),
             host_nonce: String.to_integer(nonce)
           }

    assert Frame.encode(%{frame | payload: Payload.encode_hello(hello)}) == input
  end

  defp accept("ping", {frame, nonce}, input, expected) do
    {values, []} = fields(expected, "ping")
    {frame_values, [want]} = Enum.split(values, 5)
    assert_frame(frame, frame_values)
    assert nonce == String.to_integer(want)
    assert Frame.encode(%{frame | payload: Payload.encode_nonce(nonce)}) == input
  end

  defp accept("pong", nonce, input, "pong=" <> want) do
    assert nonce == String.to_integer(want)
    assert Payload.encode_nonce(nonce) == input
  end

  defp accept("hello_ack", ack, input, expected) do
    {[version, board, runtime, host, board_nonce, max], []} = fields(expected, "hello_ack")

    assert ack == %{
             selected_version: String.to_integer(version),
             board_name: unhex(board),
             runtime_name: unhex(runtime),
             host_nonce: String.to_integer(host),
             board_nonce: String.to_integer(board_nonce),
             max_frame_payload: String.to_integer(max)
           }

    assert Payload.encode_hello_ack(ack) == input
  end

  defp accept("capability", cap, input, expected) do
    {[id, version, flags, name], []} = fields(expected, "capability")

    assert cap == %{
             id: String.to_integer(id),
             version: String.to_integer(version),
             flags: String.to_integer(flags),
             name: unhex(name)
           }

    assert Payload.encode_capability(cap) == input
  end

  defp accept("caps_header", {header, rest}, input, expected) do
    {[board, runtime, max_program, max_stack, handles, store, count], []} =
      fields(expected, "caps_header")

    assert rest == <<>>

    assert header == %{
             board_id: unhex(board),
             runtime_id: unhex(runtime),
             max_program_bytes: String.to_integer(max_program),
             max_stack_values: String.to_integer(max_stack),
             max_handles: String.to_integer(handles),
             supports_store_program: store == "1",
             capability_count: String.to_integer(count)
           }

    report = header |> Map.delete(:capability_count) |> Map.put(:capabilities, [])
    assert Payload.encode_caps_report(report) == input
  end

  defp accept("program_begin", begin, input, expected) do
    {[id, format, len, crc], []} = fields(expected, "program_begin")

    assert begin == %{
             program_id: String.to_integer(id),
             format: String.to_integer(format),
             total_len: String.to_integer(len),
             program_crc32: String.to_integer(crc)
           }

    assert Payload.encode_program_begin(begin) == input
  end

  defp accept("program_chunk", chunk, input, expected) do
    {[id, offset, bytes], []} = fields(expected, "program_chunk")

    assert chunk == %{
             program_id: String.to_integer(id),
             offset: String.to_integer(offset),
             bytes: unhex(bytes)
           }

    assert Payload.encode_program_chunk(chunk) == input
  end

  defp accept("program_end", end_, input, "program_end=" <> id) do
    assert end_ == %{program_id: String.to_integer(id)}
    assert Payload.encode_program_end(end_) == input
  end

  defp accept("run_request", run, input, expected) do
    {[id, flags, budget, time], []} = fields(expected, "run_request")

    assert run == %{
             program_id: String.to_integer(id),
             flags: String.to_integer(flags),
             instruction_budget: String.to_integer(budget),
             time_budget_ms: String.to_integer(time)
           }

    assert Payload.encode_run_request(run) == input
  end

  defp accept("run_report_header", {header, rest}, input, expected) do
    {[id, status, executed, elapsed, depth, handles, count], []} =
      fields(expected, "run_report_header")

    assert rest == <<>>

    assert header == %{
             program_id: String.to_integer(id),
             status: Payload.status_name(String.to_integer(status)),
             instructions_executed: String.to_integer(executed),
             elapsed_ms: String.to_integer(elapsed),
             stack_depth: String.to_integer(depth),
             open_handles: String.to_integer(handles),
             return_count: String.to_integer(count)
           }

    report = header |> Map.delete(:return_count) |> Map.put(:returns, [])
    assert Payload.encode_run_report(report) == input
  end

  defp accept("store_program", store, input, expected) do
    {[id, slot, policy], []} = fields(expected, "store_program")

    assert store == %{
             program_id: String.to_integer(id),
             slot: String.to_integer(slot),
             boot_policy: String.to_integer(policy)
           }

    assert Payload.encode_store_program(store) == input
  end

  defp accept("error", error, input, expected) do
    {[code, request_id, program_id, offset, message], []} = fields(expected, "error_payload")

    assert error == %{
             code: String.to_integer(code),
             request_id: String.to_integer(request_id),
             program_id: String.to_integer(program_id),
             bytecode_offset: String.to_integer(offset),
             message: unhex(message)
           }

    assert Payload.encode_error(error) == input
  end

  defp accept("value", value, input, expected) do
    want =
      case fields(expected, "value") do
        {["unit"], []} -> :unit
        {["bool", b], []} -> {:bool, b == "1"}
        {["bytes", h], []} -> {:bytes, unhex(h)}
        {["string", h], []} -> {:string, unhex(h)}
        {[tag, n], []} -> {String.to_existing_atom(tag), String.to_integer(n)}
      end

    assert value == want
    assert Payload.encode_value(value) == input
  end

  # ---------------------------------------------------------------------------
  # response-exchanges.tsv: how a client admits a correlated reply.
  # ---------------------------------------------------------------------------

  describe "response-exchanges.tsv" do
    for row <-
          tsv(
            Path.expand(
              "../../../../fixtures/board-vm/protocol/v1/response-exchanges.tsv",
              __DIR__
            ),
            header: :comment
          ) do
      @row row
      test "#{row["name"]}" do
        check_exchange(@row)
      end
    end
  end

  # The PING request carries id 7; the corpus says whether the reply's outer
  # and inner (ERROR payload) ids match it.
  @request_id 7
  defp check_exchange(row) do
    outer = if row["outer_id"] == "match", do: @request_id, else: @request_id + 1
    inner = if row["inner_id"] == "match", do: @request_id, else: @request_id + 1

    payload =
      case row["payload"] do
        "none" ->
          <<>>

        "error" ->
          Payload.encode_error(%{
            code: 4,
            request_id: inner,
            program_id: 0xFFFF,
            bytecode_offset: 0xFFFF_FFFF,
            message: "x"
          })
      end

    frame = %{
      flags: String.to_integer(row["flags"]),
      message_type: String.to_integer(row["type"]),
      request_id: outer,
      payload: payload
    }

    assert outcome(Session.admit(frame, @request_id, :pong)) == row["expected"]
  end

  # This SDK's admission results, named in the corpus's words.
  defp outcome({:ok, _}), do: "ok"
  defp outcome({:board_error, %{code: 4}}), do: "board-error"
  defp outcome({:error, {:response_flags_mismatch, _}}), do: "flags-mismatch"
  defp outcome({:error, :response_not_marked}), do: "response-not-marked"
  defp outcome({:error, {:error_payload_request_id_mismatch, _, _}}), do: "error-id-mismatch"
  defp outcome({:error, {:error_response_wrong_type, _}}), do: "error-wrong-type"
  defp outcome({:error, :error_response_not_marked}), do: "error-not-marked"
  defp outcome({:error, {:request_id_mismatch, _, _}}), do: "outer-id-mismatch"

  # ---------------------------------------------------------------------------
  # ping-session.tsv: the nine endpoint rows run against the simulated board
  # and are compared byte-for-byte with the literal response frames; the four
  # host-only rows run against this SDK's PONG checks.
  # ---------------------------------------------------------------------------

  describe "ping-session.tsv" do
    test "has thirteen rows" do
      assert length(tsv(protocol_path("ping-session.tsv"))) == 13
    end

    for row <-
          tsv(Path.expand("../../../../fixtures/board-vm/protocol/v1/ping-session.tsv", __DIR__)) do
      @row row
      test "#{row["case"]} (#{row["endpoint"]})" do
        check_ping(@row)
      end
    end
  end

  defp check_ping(%{"endpoint" => "device+loopback"} = row) do
    sim = Sim.new()
    {responses, after_sim} = Sim.handle_wire(sim, unhex(row["request_wire_hex"]))

    case row["response_wire_hex"] do
      "" -> assert responses == []
      wire -> assert responses == [unhex(wire)]
    end

    # Admitted or not, PING changes neither program nor HAL state.
    assert Sim.events(after_sim) == []
    assert after_sim.machine == sim.machine
    assert after_sim.program == sim.program

    host_results(row)
  end

  defp check_ping(%{"endpoint" => "host_only_response"} = row), do: host_results(row)

  # What a legacy-empty host and a strict four-byte host make of the reply.
  defp host_results(row) do
    request = unhex(row["request_wire_hex"])
    {:ok, req} = Frame.decode_wire(request)
    legacy? = req.payload == <<>>

    reply =
      case row["response_wire_hex"] do
        "" -> nil
        wire -> elem(Frame.decode_wire(unhex(wire)), 1)
      end

    # A host that would never send this request has "no_request", unless
    # the reply is an ERROR, which every host rejects the same way.
    error? = reply != nil and reply.message_type == Frame.message_type(:error)

    legacy =
      if legacy? or error?, do: host(reply, req.request_id, nil), else: "no_request"

    strict =
      if byte_size(req.payload) == 4 or error?,
        do: host(reply, req.request_id, nonce(req.payload)),
        else: "no_request"

    assert expect(row["legacy_host_result"], legacy)
    assert expect(row["strict_four_host_result"], strict)
  end

  defp nonce(<<n::little-32>>), do: n
  defp nonce(_), do: 0

  defp expect("not_applicable", _), do: true
  defp expect(want, got), do: want == got

  defp host(nil, _id, _nonce), do: "no_request"

  defp host(reply, id, nonce) do
    case Session.admit(reply, id, :pong) do
      {:board_error, _} ->
        "reject_error"

      {:ok, payload} when is_nil(nonce) ->
        if Session.check_empty(payload) == :ok,
          do: "accept_empty",
          else: "reject_wrong_payload_no_retry"

      {:ok, payload} ->
        if Session.check_pong(payload, nonce) == :ok,
          do: "accept_matching_nonce",
          else: "reject_wrong_payload_no_retry"
    end
  end
end
