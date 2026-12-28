defmodule CodingAdventures.BoardVm.ProtocolTest do
  # Unit tests for the protocol layer beyond the shared corpus: the stream
  # decoder's bounds, frame encoding guards, the session's builders and
  # response checks, targets, and the fake link's own controls.
  use ExUnit.Case, async: true

  alias CodingAdventures.BoardVm.{
    Cobs,
    Crc,
    Frame,
    Payload,
    Session,
    StreamDecoder,
    Target
  }

  alias CodingAdventures.BoardVm.Transport.Fake
  alias CodingAdventures.BoardVm.Transport.Fake.Link

  doctest CodingAdventures.BoardVm.Crc
  doctest CodingAdventures.BoardVm.Cobs

  describe "CRC and COBS" do
    test "check values" do
      assert Crc.crc16("123456789") == 0x29B1
      assert Crc.crc32("123456789") == 0xCBF4_3926
      assert Crc.crc32("") == 0
    end

    test "COBS edge cases" do
      for data <- [
            <<>>,
            <<0>>,
            <<0, 0>>,
            :binary.copy(<<1>>, 254),
            :binary.copy(<<1>>, 255),
            :binary.copy(<<1>>, 600)
          ] do
        encoded = Cobs.encode(data)
        refute :binary.match(encoded, <<0>>) != :nomatch
        assert Cobs.decode(encoded) == {:ok, data}
      end

      assert {:error, :invalid_cobs} = Cobs.decode(<<0>>)
      assert {:error, :invalid_cobs} = Cobs.decode(<<5, 1>>)
    end
  end

  describe "StreamDecoder" do
    test "splits, reassembles and skips empty frames" do
      dec = StreamDecoder.new()
      {[], dec} = StreamDecoder.push(dec, <<5, 1>>)
      assert StreamDecoder.pending(dec) == 2
      {[frame: <<5, 1, 2, 0>>], dec} = StreamDecoder.push(dec, <<2, 0, 9>>)
      {[frame: <<9, 0>>, frame: <<7, 0>>], dec} = StreamDecoder.push(dec, <<0, 0, 7, 0>>)
      assert StreamDecoder.pending(dec) == 0
    end

    test "an overlong run is reported once, then resynchronises" do
      dec = StreamDecoder.new(4)
      {[error: :frame_too_large], dec} = StreamDecoder.push(dec, <<1, 1, 1, 1, 1>>)
      {[], dec} = StreamDecoder.push(dec, <<1, 1>>)
      {[frame: <<3, 0>>], _} = StreamDecoder.push(dec, <<0, 3, 0>>)

      # A frame that arrives whole but is too long.
      {[error: :frame_too_large, frame: <<1, 0>>], _} =
        StreamDecoder.push(StreamDecoder.new(3), <<1, 1, 1, 0, 1, 0>>)
    end
  end

  describe "Frame" do
    test "message types by name and flags" do
      assert Frame.message_type(:hello) == 0x01
      assert Frame.message_types()[:pong] == 0x15
      assert Frame.flag_response_required() == 1
      assert Frame.flag_is_response() == 2
      assert Frame.flag_is_error_response() == 4
      assert_raise KeyError, fn -> Frame.message_type(:nope) end
    end

    test "encode refuses fields that do not fit" do
      ok = %{flags: 0, message_type: 1, request_id: 1, payload: <<>>}
      assert_raise ArgumentError, fn -> Frame.encode_raw(%{ok | flags: 8}) end
      assert_raise ArgumentError, fn -> Frame.encode_raw(%{ok | message_type: 256}) end
      assert_raise ArgumentError, fn -> Frame.encode_raw(%{ok | request_id: 0x1_0000}) end
    end

    test "wire decoding errors" do
      assert Frame.decode_wire(<<>>) == {:error, :input_too_short}
      assert Frame.decode_wire(<<1, 2>>) == {:error, :missing_terminator}
      assert Frame.decode_wire(<<5, 1, 0>>) == {:error, :invalid_cobs}
    end
  end

  describe "Payload error paths" do
    test "encoders refuse what the protocol cannot carry" do
      assert_raise ArgumentError, fn ->
        Payload.encode_store_program(%{program_id: 1, slot: 0, boot_policy: 9})
      end

      assert_raise ArgumentError, fn ->
        Payload.encode_run_request(%{
          program_id: 1,
          flags: 0x80,
          instruction_budget: 0,
          time_budget_ms: 0
        })
      end

      assert_raise ArgumentError, fn ->
        Payload.encode_program_begin(%{program_id: 1, format: 2, total_len: 0, program_crc32: 0})
      end
    end

    test "caps and run reports refuse impossible counts before decoding" do
      header =
        Payload.encode_caps_report(%{
          board_id: "b",
          runtime_id: "r",
          max_program_bytes: 1,
          max_stack_values: 1,
          max_handles: 1,
          supports_store_program: true,
          capabilities: []
        })

      # Claim 1,000 descriptors with no bytes behind them.
      lying = binary_part(header, 0, byte_size(header) - 1) <> <<0xE8, 0x07>>
      assert Payload.decode_caps_report(lying) == {:error, :input_too_short}

      report =
        Payload.encode_run_report(%{
          program_id: 1,
          status: :halted,
          instructions_executed: 1,
          elapsed_ms: 0,
          stack_depth: 0,
          open_handles: 0,
          returns: [{:u8, 1}]
        })

      assert {:ok, %{returns: [u8: 1]}} = Payload.decode_run_report(report)
      lying = binary_part(report, 0, 13) <> <<9, 2, 1>>
      assert Payload.decode_run_report(lying) == {:error, {:return_count_exceeds_payload, 9, 2}}
      assert Payload.decode_run_report(report <> <<0>>) == {:error, :trailing_bytes}
    end

    test "status names" do
      assert Payload.status_name(4) == :faulted
      assert Payload.status_name(9) == nil
      assert Payload.status_code(:running) == 1
    end

    test "every value round-trips; a value runs out of bytes cleanly" do
      for v <- [
            :unit,
            {:bool, false},
            {:u8, 7},
            {:u16, 7},
            {:u32, 7},
            {:i16, -7},
            {:handle, 7},
            {:bytes, "x"},
            {:string, "é"}
          ] do
        assert Payload.decode_value(Payload.encode_value(v)) == {:ok, v}
      end

      assert {:error, _} = Payload.decode_value(<<>>)
      assert {:error, _} = Payload.decode_value(<<0x04, 1>>)
      assert {:error, _} = Payload.decode_value(<<0x07, 5, 1>>)
    end
  end

  describe "Session" do
    test "request ids start at 1 and wrap to 1, never 0" do
      {1, _, s} = Session.request(Session.new(), :ping, <<>>)
      assert s.next_request_id == 2
      {0xFFFF, _, s} = Session.request(%Session{next_request_id: 0xFFFF}, :ping, <<>>)
      assert s.next_request_id == 1
      assert Session.host_name() == "board-vm-beam"
    end

    test "chunk sizes keep PROGRAM_CHUNK within the frame payload" do
      for max <- [0, 7, 8, 64, 134, 135, 136, 256, 1024, 20_000, 70_000] do
        size = Session.chunk_size(max)

        payload =
          Payload.encode_program_chunk(%{
            program_id: 1,
            offset: 0,
            bytes: :binary.copy(<<1>>, size)
          })

        assert size == 0 or byte_size(payload) <= max
      end
    end

    test "HELLO_ACK checks" do
      ack = fn v, n ->
        Payload.encode_hello_ack(%{
          selected_version: v,
          board_name: "b",
          runtime_name: "r",
          host_nonce: n,
          board_nonce: 0,
          max_frame_payload: 64
        })
      end

      assert {:ok, %{selected_version: 1}} = Session.check_hello_ack(ack.(1, 5), 5)
      assert Session.check_hello_ack(ack.(2, 5), 5) == {:error, {:unsupported_version, 2}}
      assert Session.check_hello_ack(ack.(1, 6), 5) == {:error, {:hello_nonce_mismatch, 5, 6}}
      assert {:error, {:malformed_response, _}} = Session.check_hello_ack(<<1>>, 5)
      assert {:error, {:malformed_response, _}} = Session.check_caps_report(<<1>>)
      assert {:error, {:malformed_response, _}} = Session.check_run_report(<<1>>)
    end

    test "upload echoes must match exactly" do
      begin = %{program_id: 1, format: 1, total_len: 3, program_crc32: 9}
      payload = Payload.encode_program_begin(begin)
      assert Session.check_echo(:program_begin, payload, begin) == :ok

      assert {:error, {:echo_mismatch, :program_begin, _}} =
               Session.check_echo(:program_begin, payload, %{begin | total_len: 4})

      assert {:error, {:malformed_response, _}} =
               Session.check_echo(:program_end, <<1>>, %{program_id: 1})

      assert Session.check_echo(:program_end, <<1, 0>>, %{program_id: 1}) == :ok
    end

    test "PONG checks" do
      assert Session.check_pong(<<5, 0, 0, 0>>, 5) == :ok
      assert Session.check_pong(<<6, 0, 0, 0>>, 5) == {:error, {:pong_nonce_mismatch, 5, 6}}
      assert Session.check_pong(<<>>, 5) == {:error, {:pong_wrong_payload, 0}}
      assert Session.check_empty(<<>>) == :ok
      assert {:error, _} = Session.check_empty(<<1>>)
    end

    test "admission: a valid ERROR payload with a broken body" do
      frame = %{flags: 0x06, message_type: 0x13, request_id: 1, payload: <<1>>}
      assert {:error, {:malformed_response, _}} = Session.admit(frame, 1, :pong)

      frame = %{flags: 0x02, message_type: 0x02, request_id: 1, payload: <<>>}
      assert Session.admit(frame, 1, :pong) == {:error, {:unexpected_message, 0x15, 0x02}}
    end
  end

  describe "Target" do
    test "profiles" do
      assert Target.resolve(:esp32).max_stack == 32
      assert Target.resolve(:pico).max_stack == 32
      assert Target.resolve(:uno_r4_wifi).max_stack == 16
      assert Target.resolve(:blink_mvp).max_stack == 32
      assert Target.resolve(:any).max_stack == 255
    end

    test "custom targets name capabilities by family, name or id" do
      t = Target.resolve(name: :bench, capabilities: [:time, "gpio.open", 0x02], max_stack: 8)
      assert t.name == :bench
      assert MapSet.member?(t.capabilities, 0x10)
      assert MapSet.member?(t.capabilities, 0x01)
      assert MapSet.member?(t.capabilities, 0x02)
      assert Target.resolve([]).name == :custom
      assert_raise ArgumentError, fn -> Target.resolve(capabilities: ["no.such"]) end
      assert_raise ArgumentError, fn -> Target.resolve("esp32") end
    end
  end

  describe "Fake link" do
    test "connections, a closed link, and the request log" do
      {:ok, link} = Link.start_link(name: :"link_#{System.unique_integer([:positive])}")
      assert Link.connections(link) == 0
      {:ok, t} = Fake.connect(link: link)
      assert Link.connections(link) == 1
      assert %CodingAdventures.BoardVm.Sim{} = Link.sim(link)

      {:ok, t} = Fake.send_frame(t, <<1, 2, 3>>)
      assert [{:undecodable, <<1, 2, 3>>}] = Link.requests(link)
      assert Fake.recv_frame(t, 10) == {:error, :timeout}

      :ok = Fake.close(t)
      assert Fake.send_frame(t, <<0>>) == {:error, :closed}
      assert Fake.recv_frame(t, 10) == {:error, :closed}
    end

    test "a refused connect, line noise that never ends, and corrupting an empty reply" do
      {:ok, link} = Link.start_link(refuse_connects: 1)
      assert Fake.connect(link: link) == {:error, :econnrefused}
      {:ok, t} = Fake.connect(%{link: link})

      Link.add_faults(link, [{:garbage, :binary.copy(<<0x55>>, 2_000)}])
      {_, wire, _} = Session.ping(Session.new(), nil)
      {:ok, t} = Fake.send_frame(t, wire)
      assert Fake.recv_frame(t, 10) == {:error, :frame_too_large}

      # A request the board ignores has an empty reply; corrupting it is a no-op.
      Link.add_faults(link, [{:corrupt, 0}])
      {:ok, t} = Fake.send_frame(t, <<1, 2, 3, 0>>)
      assert Fake.recv_frame(t, 10) == {:error, :timeout}
    end

    test "two frames in one read are handed out one at a time" do
      {:ok, link} = Link.start_link(faults: [{:reply, <<1, 1, 0, 2, 2, 0>>}])
      {:ok, t} = Fake.connect(link: link)
      {:ok, t} = Fake.send_frame(t, <<1, 0>>)
      assert {:ok, <<1, 1, 0>>, t} = Fake.recv_frame(t, 10)
      assert {:ok, <<2, 2, 0>>, _} = Fake.recv_frame(t, 10)
    end

    test "a stalled half frame is a timeout" do
      {:ok, link} = Link.start_link(faults: [{:reply, <<5, 1>>}])
      {:ok, t} = Fake.connect(link: link)
      {:ok, t} = Fake.send_frame(t, <<1, 0>>)
      assert Fake.recv_frame(t, 10) == {:error, :timeout}
    end
  end
end
