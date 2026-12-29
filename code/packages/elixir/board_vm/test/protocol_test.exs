defmodule CodingAdventures.BoardVm.ProtocolTest do
  # Unit tests for the protocol layer beyond the shared corpus: the request
  # builders (Rust) and the session rules (Elixir) together, the stream
  # splitter's bounds, targets, and the fake link's own controls.
  use ExUnit.Case, async: true

  alias CodingAdventures.BoardVm.{Native, Session, StreamDecoder, Target}
  alias CodingAdventures.BoardVm.Transport.Fake
  alias CodingAdventures.BoardVm.Transport.Fake.Link

  doctest CodingAdventures.BoardVm.Session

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

  # A request frame decoded back by Rust, to read what Rust built.
  defp sent(built) do
    {:ok, frame} = Native.decode_response(built.wire)
    frame
  end

  describe "Session: building requests (Rust bytes)" do
    test "request ids start at 1 and wrap to 1, never 0" do
      {:ok, %{request_id: 1}, s} = Session.request(Session.new(), :ping)
      assert s.next_request_id == 2
      {:ok, %{request_id: 0xFFFF}, s} = Session.request(%Session{next_request_id: 0xFFFF}, :ping)
      assert s.next_request_id == 1
      assert Session.host_name() == "board-vm-beam"
    end

    test "every request has the type, id and response-required flag BVM01 gives it" do
      module = <<"BVM1", 1, 0, 1, 0, 1, 0, 0>>

      for {request, type} <- [
            {{:hello, "h", 9}, :hello},
            {:caps_query, :caps_query},
            {:ping, :ping},
            {:stop, :stop},
            {:reset_vm, :reset_vm},
            {{:program_begin, 1, module}, :program_begin},
            {{:program_chunk, 1, 0, module}, :program_chunk},
            {{:program_end, 1}, :program_end},
            {{:run, 1, 1, 100, 0}, :run}
          ] do
        {:ok, built, _} = Session.request(%Session{next_request_id: 42}, request)
        frame = sent(built)
        assert frame.message_type == type, inspect(request)
        assert frame.request_id == 42
        assert frame.flags == 0x01
        assert built.payload_len == byte_size(frame.payload)
      end
    end

    test "upload requests carry the reply Rust expects back" do
      module = <<"BVM1", 1, 0, 1, 0, 1, 0, 0>>
      {:ok, begin, _} = Session.request(Session.new(), {:program_begin, 3, module})

      assert {:program_begin,
              %{program_id: 3, format: :bvm_module, total_len: 11, program_crc32: crc}} =
               begin.expect

      # Rust's CRC-32 is the IEEE one zlib and the BEAM use.
      assert crc == :erlang.crc32(module)

      {:ok, chunk, _} = Session.request(Session.new(), {:program_chunk, 3, 4, "abc"})
      assert chunk.expect == {:program_chunk, %{program_id: 3, offset: 4, len: 3}}

      {:ok, done, _} = Session.request(Session.new(), {:program_end, 3})
      assert done.expect == {:program_end, %{program_id: 3}}

      {:ok, ping, _} = Session.request(Session.new(), :ping)
      assert ping.expect == nil
    end

    test "Rust refuses what the protocol cannot carry" do
      s = Session.new()
      assert Session.request(s, {:hello, <<0xFF>>, 1}) == {:error, :invalid_utf8}

      # The NIF's badarg comes back as a value, and the session does not
      # advance.
      for bad <- [
            {:run, 1, 1, -1, 0},
            {:program_end, 0x1_0000},
            :frobnicate,
            {:hello, "x"},
            {:hello, "x", -1}
          ] do
        assert Session.request(s, bad) == {:error, {:bad_request, bad}}
      end

      assert {:ok, %{request_id: 1}, %{next_request_id: 2}} = Session.hello(s, 7)
    end

    test "program_chunk fits PROGRAM_CHUNK within the board's frame payload" do
      module = :binary.copy(<<0xA5>>, 70_000)

      for max <- [8, 9, 64, 134, 135, 136, 256, 1024, 20_000, 65_535] do
        {:ok, built, bytes, s} = Session.program_chunk(Session.new(), 1, module, 0, max)
        assert built.payload_len <= max
        assert s.next_request_id == 2
        # It is the largest chunk that fits: one more byte would not.
        {:ok, bigger, _} =
          Session.request(
            Session.new(),
            {:program_chunk, 1, 0, binary_part(module, 0, byte_size(bytes) + 1)}
          )

        assert bigger.payload_len > max, "max #{max}"
      end

      # The tail of a module is sent whole when it fits.
      {:ok, _, bytes, _} = Session.program_chunk(Session.new(), 1, module, 69_990, 256)
      assert byte_size(bytes) == 10

      for max <- [0, 1, 7] do
        assert Session.program_chunk(Session.new(), 1, module, 0, max) ==
                 {:error, {:frame_payload_too_small, max}}
      end
    end
  end

  describe "Session: checking replies (Elixir rules on Rust fields)" do
    test "HELLO_ACK checks" do
      ack = %{selected_version: 1, host_nonce: 5}
      assert {:ok, ^ack} = Session.check_hello_ack(ack, 5)

      assert Session.check_hello_ack(%{ack | selected_version: 2}, 5) ==
               {:error, {:unsupported_version, 2}}

      assert Session.check_hello_ack(%{ack | host_nonce: 6}, 5) ==
               {:error, {:hello_nonce_mismatch, 5, 6}}
    end

    test "upload echoes must match exactly" do
      begin = %{program_id: 1, format: 1, total_len: 3, program_crc32: 9}
      built = %{expect: {:program_begin, begin}}
      assert Session.check_echo(begin, built) == :ok
      other = %{begin | total_len: 4}
      assert Session.check_echo(other, built) == {:error, {:echo_mismatch, :program_begin, other}}
    end

    test "an empty reply" do
      assert Session.check_empty(0) == :ok
      assert Session.check_empty(4) == {:error, {:malformed_response, {:unexpected_payload, 4}}}
    end

    test "a frame longer than any BVM01 frame is malformed, not a NIF badarg" do
      # A transport configured with a larger frame bound must not let a
      # peer's long frame crash the board process.
      assert Session.decode(:binary.copy(<<1>>, 70_001)) ==
               {:error, {:malformed_response, :frame_too_large}}

      assert {:error, {:malformed_response, _}} = Session.decode(:binary.copy(<<1>>, 70_000))
      assert Session.max_wire_bytes() == 70_000
    end

    test "a broken frame is a malformed response" do
      {:ok, wire} = Native.encode_frame(0x02, 0x15, 1, "abcd")
      {at, 4} = :binary.match(wire, "abcd")
      <<before::binary-size(at), _a, rest::binary>> = wire

      assert Session.decode(<<before::binary, ?z, rest::binary>>) ==
               {:error, {:malformed_response, :bad_crc}}

      assert Session.decode(<<5, 1, 2, 3, 4, 0>>) ==
               {:error, {:malformed_response, :input_too_short}}

      assert {:error, {:malformed_response, _}} = Session.decode(<<>>)
    end

    test "admission: malformed bodies and the wrong reply type" do
      # A correctly flagged ERROR whose payload is one byte.
      {:ok, wire} = Native.encode_frame(0x06, 0x13, 1, <<1>>)
      {:ok, response} = Session.decode(wire)
      assert {:malformed, _} = response.body
      assert {:error, {:malformed_response, _}} = Session.admit(response, 1, :pong)

      # A correctly flagged HELLO_ACK whose payload is truncated.
      {:ok, wire} = Native.encode_frame(0x02, 0x02, 1, <<1>>)
      {:ok, response} = Session.decode(wire)
      assert {:error, {:malformed_response, _}} = Session.admit(response, 1, :hello_ack)

      # A sound HELLO_ACK when a PONG was expected.
      {:ok, wire} = Native.encode_frame(0x02, 0x15, 1, <<>>)
      {:ok, response} = Session.decode(wire)

      assert Session.admit(response, 1, :hello_ack) ==
               {:error, {:unexpected_message, :hello_ack, :pong}}

      assert {:ok, 0} = Session.admit(response, 1, :pong)

      # A vendor type keeps its number.
      {:ok, wire} = Native.encode_frame(0x02, 0x80, 1, <<>>)
      {:ok, response} = Session.decode(wire)
      assert Session.admit(response, 1, :pong) == {:error, {:unexpected_message, :pong, 0x80}}
    end

    test "error reasons" do
      assert Session.error_reason(0x0203) == :stack_underflow
      assert Session.error_reason(0x7777) == :unknown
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
      assert Link.requests(link) == [<<1, 2, 3>>]
      assert Link.events(link) == []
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
      {:ok, ping, _} = Session.request(Session.new(), :ping)
      {:ok, t} = Fake.send_frame(t, ping.wire)
      assert Fake.recv_frame(t, 10) == {:error, :frame_too_large}

      # A frame flagged as a response is not a request: the board drops it
      # without a reply (BVM01 request admission), so there is nothing to
      # corrupt and the host sees a timeout.
      Link.add_faults(link, [{:corrupt, 0}])
      {:ok, pong} = Native.encode_frame(0x02, 0x15, 5, <<>>)
      {:ok, t} = Fake.send_frame(t, pong)
      assert Fake.recv_frame(t, 10) == {:error, :timeout}

      # Bytes that are no frame at all get the board's INVALID_FRAME error.
      {:ok, t} = Fake.send_frame(t, <<1, 2, 3, 0>>)
      assert {:ok, reply, _t} = Fake.recv_frame(t, 10)

      assert {:ok, %{message_type: :error, body: {:error, %{code: 0x0001}}}} =
               Session.decode(reply)
    end

    test "corruption changes a data byte and keeps the COBS structure" do
      {:ok, link} = Link.start_link()
      {:ok, t} = Fake.connect(link: link)

      for index <- 0..12 do
        Link.add_faults(link, [{:corrupt, index}])
        {:ok, ping, _} = Session.request(Session.new(), :ping)
        {:ok, t} = Fake.send_frame(t, ping.wire)
        {:ok, reply, _} = Fake.recv_frame(t, 10)
        # Still one frame with one terminator, and it fails only its CRC.
        assert :binary.matches(reply, <<0>>) == [{byte_size(reply) - 1, 1}]
        assert Session.decode(reply) == {:error, {:malformed_response, :bad_crc}}
      end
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
