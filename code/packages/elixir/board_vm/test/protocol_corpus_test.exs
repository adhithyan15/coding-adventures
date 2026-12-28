defmodule CodingAdventures.BoardVm.ProtocolCorpusTest do
  # The shared BVM09 corpus, as seen through the native extension.
  #
  # Every expected value in these files was written by an independent Python
  # reference, not by the Rust codec. The Rust codec runs the whole corpus
  # in its own tests (board-vm-protocol/tests/protocol_corpus.rs). What can
  # still go wrong on the BEAM is the boundary: a field mapped to the wrong
  # key, an error named differently, a frame Rust accepts that the NIF
  # mangles. So every row that is a *wire frame* is decoded here through
  # `Native.decode_response/1` and re-encoded through `Native.encode_frame/4`,
  # and its fields and error names are compared with the corpus.
  #
  # Payload-only rows (`capability`, `value`, `hello_ack`, …) and raw rows
  # (no COBS) have no BEAM entry point: this SDK never decodes a payload on
  # its own. They are counted below so a new row kind cannot slip past.
  use ExUnit.Case, async: true

  alias CodingAdventures.BoardVm.{Native, Session, Sim}
  import CodingAdventures.BoardVm.Test.Fixtures

  @frames protocol_path("frames.tsv")
  @wire_ops ~w(frame hello ping)
  @rust_only_ops ~w(crc16 raw pong hello_ack capability caps_header program_begin program_chunk
                    program_end run_request run_report_header store_program error value)

  # Errors the corpus raises while decoding a *payload* inside a sound
  # frame. The NIF decodes request payloads only as far as BVM01 replies
  # need, so these rows check that the frame itself decodes, with the body
  # left to Rust's corpus test.
  @payload_errors ~w(invalid_utf8 input_too_short trailing_bytes truncated_uleb)

  describe "frames.tsv" do
    test "is the pinned 150-row slice-1 corpus, and every row kind is accounted for" do
      text = File.read!(@frames)

      assert String.starts_with?(
               text,
               "# bvm-protocol-corpus-v1\nid\toperation\tinput_hex\texpected\n"
             )

      rows = tsv(@frames)
      assert length(rows) == 150
      assert rows |> Enum.map(& &1["id"]) |> Enum.uniq() |> length() == 150

      for row <- rows do
        assert row["operation"] in (@wire_ops ++ @rust_only_ops), row["id"]
      end

      assert Enum.count(rows, &(&1["operation"] in @wire_ops)) == 59
    end

    for row <- tsv(Path.expand("../../../../fixtures/board-vm/protocol/v1/frames.tsv", __DIR__)),
        row["operation"] in ~w(frame hello ping) do
      @row row
      test "#{row["id"]} (#{row["operation"]})" do
        check_row(@row)
      end
    end
  end

  defp check_row(%{"input_hex" => input_hex, "expected" => expected} = row) do
    input = unhex(input_hex)
    result = Native.decode_response(input)

    case expected do
      "error=" <> category ->
        case result do
          {:error, reason} ->
            assert category(reason) == category, "#{row["id"]}: #{inspect(reason)}"

          {:ok, frame} ->
            # Only a typed row (hello, ping) may fault its payload inside a
            # sound frame; a `frame` row's error is always in the frame.
            assert row["operation"] in ~w(hello ping),
                   "#{row["id"]}: decoded, expected #{category}"

            assert category in @payload_errors, "#{row["id"]}: decoded, expected #{category}"
            assert frame.message_type == String.to_existing_atom(row["operation"])
        end

      _ ->
        assert {:ok, frame} = result, row["id"]

        [_tag, values] =
          expected |> String.split(";canonical=") |> hd() |> String.split("=", parts: 2)

        ["v1", flags, type, id, payload_hex | _] = String.split(values, ",")
        assert frame.flags == String.to_integer(flags)
        assert type_number(frame.message_type) == String.to_integer(type)
        assert frame.request_id == String.to_integer(id)
        assert frame.payload == unhex(payload_hex)

        canonical =
          case String.split(expected, ";canonical=") do
            [_, hex] -> unhex(hex)
            [_] -> input
          end

        assert Native.encode_frame(
                 frame.flags,
                 type_number(frame.message_type),
                 frame.request_id,
                 frame.payload
               ) ==
                 {:ok, canonical}
    end
  end

  # BVM01 names known message types; the corpus numbers them.
  @types %{
    hello: 0x01,
    hello_ack: 0x02,
    caps_query: 0x03,
    caps_report: 0x04,
    ping: 0x14,
    pong: 0x15,
    error: 0x13
  }
  defp type_number(n) when is_integer(n), do: n
  defp type_number(name), do: Map.fetch!(@types, name)

  # The closed error vocabulary (BVM09).
  defp category({tag, detail}) when is_atom(tag) and is_integer(detail), do: "#{tag}:#{detail}"
  defp category(tag) when is_atom(tag), do: Atom.to_string(tag)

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

    # An ERROR payload (BVM01): code u16, request id u16, program id u16,
    # bytecode offset u32, then a ULEB-prefixed message. Written out by
    # hand: it is test input, and this SDK has no payload encoder.
    payload =
      case row["payload"] do
        "none" ->
          <<>>

        "error" ->
          <<4::little-16, inner::little-16, 0xFFFF::little-16, 0xFFFF_FFFF::little-32, 1, "x">>
      end

    {:ok, wire} =
      Native.encode_frame(
        String.to_integer(row["flags"]),
        String.to_integer(row["type"]),
        outer,
        payload
      )

    {:ok, response} = Session.decode(wire)
    assert outcome(Session.admit(response, @request_id, :pong)) == row["expected"]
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
  # ping-session.tsv: the endpoint rows run against the virtual board, which
  # is the firmware's own device code, and are compared byte for byte; the
  # host rows run against this SDK's PONG check (the empty, legacy form:
  # the Rust host builds no nonce PING, so neither does this SDK).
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
    assert {:ok, out} = Sim.exchange(sim, unhex(row["request_wire_hex"]))
    assert out.reply == unhex(row["response_wire_hex"])
    # Admitted or not, PING changes no HAL state.
    assert out.events == []
    host_result(row)
  end

  defp check_ping(%{"endpoint" => "host_only_response"} = row), do: host_result(row)

  # What a legacy-empty host (this SDK) makes of the reply.
  defp host_result(row) do
    {:ok, req} = Native.decode_response(unhex(row["request_wire_hex"]))

    reply =
      case row["response_wire_hex"] do
        "" -> nil
        hex -> elem(Session.decode(unhex(hex)), 1)
      end

    # A host that would never send this request has "no_request", unless
    # the reply is an ERROR, which every host rejects the same way.
    error? = reply != nil and reply.message_type == :error

    legacy =
      if req.payload == <<>> or error?, do: host(reply, req.request_id), else: "no_request"

    if row["legacy_host_result"] != "not_applicable",
      do: assert(legacy == row["legacy_host_result"])
  end

  defp host(nil, _id), do: "no_request"

  defp host(reply, id) do
    case Session.admit(reply, id, :pong) do
      {:board_error, _} ->
        "reject_error"

      {:ok, _body} ->
        if Session.check_empty(byte_size(reply.payload)) == :ok,
          do: "accept_empty",
          else: "reject_wrong_payload_no_retry"
    end
  end
end
