defmodule CodingAdventures.BoardVm.FuzzTest do
  # Coverage-guided mutation fuzzing (VER06) with the lane's own engine,
  # aimed at the native boundary.
  #
  # Every function here takes untrusted bytes: a board's replies, a module
  # from disk, a stream from a peer. Each crosses into Rust, so the rule is
  # stricter than "do not raise": the call must return a value of its
  # documented shape and never `{:error, :native_panic}`, which would mean a
  # Rust panic was caught at the boundary (caught, so the BEAM survives, but
  # still a bug). A raise inside a target is what the engine records as a
  # crash; `Report.clean?/1` is false if any happened, or if nothing ran.
  #
  # Rust's own fuzzing covers its parsers in depth. These runs check the
  # boundary: term construction for every shape Rust can return, the
  # boards' resource handling, and the Elixir session rules on top.
  use ExUnit.Case, async: true

  alias CodingAdventures.BoardVm.{Asm, Native, Session, Sim, StreamDecoder, Workloads}
  alias CodingAdventures.TestBootstrap.Fuzz
  alias CodingAdventures.TestBootstrap.Fuzz.{Handle, Options, Report}

  @iterations 3_000

  defp options(seed),
    do: Options.new(max_iterations: @iterations, seed: seed, max_input_len: 1_024, ci: :off)

  defp fuzz(seeds, seed, target) do
    report = Fuzz.run(seeds, options(seed), target)
    assert Report.clean?(report), inspect(report)
    assert report.iterations == @iterations
    report
  end

  # Raise (a crash, to the engine) on a caught panic or any unexpected shape.
  defp no_panic!({:error, :native_panic}), do: raise("a Rust panic reached the boundary")
  defp no_panic!(other), do: other

  # Seeds: real traffic, requests and replies, from a conversation with the
  # virtual board.
  defp session_traffic do
    sim = Sim.new()
    module = Workloads.pulse()

    requests = [
      {:hello, "fuzz", 7},
      :caps_query,
      {:program_begin, 1, module},
      {:program_chunk, 1, 0, module},
      {:program_end, 1},
      {:run, 1, 1, 1_000, 0},
      :ping,
      :stop,
      :reset_vm
    ]

    {wires, _} =
      Enum.flat_map_reduce(requests, Session.new(), fn request, s ->
        {:ok, built, s} = Session.request(s, request)
        {:ok, out} = Sim.exchange(sim, built.wire)
        {[built.wire, out.reply], s}
      end)

    wires
  end

  describe "negative controls" do
    test "the harness turns a caught panic into a crash" do
      assert_raise RuntimeError, fn -> no_panic!(Native.panic_probe()) end
    end

    test "the engine reports a target that raises" do
      report =
        Fuzz.run([<<1>>], Options.new(max_iterations: 50, seed: 1, ci: :off), fn _bytes, _h ->
          raise "boom"
        end)

      refute Report.clean?(report)
    end
  end

  test "frame decoding and the session rules are total" do
    fuzz(session_traffic(), 0xF0301, fn bytes, handle ->
      case no_panic!(Native.decode_response(bytes)) do
        {:ok, frame} ->
          Handle.edge(handle, Handle.edge_id("frame/#{inspect(frame.message_type)}"))
          Handle.edge(handle, Handle.edge_id("body/#{inspect(elem(frame.body, 0))}"))

          # What Rust accepted, Rust re-encodes to a frame that decodes the same.
          type =
            if is_atom(frame.message_type),
              do: type_number(frame.message_type),
              else: frame.message_type

          {:ok, again} = Native.encode_frame(frame.flags, type, frame.request_id, frame.payload)
          {:ok, ^frame} = Native.decode_response(again)

          for expected <- [:pong, :hello_ack, :caps_report, :run_report, :program_begin] do
            case Session.admit(frame, frame.request_id, expected) do
              {:ok, _} -> :ok
              {:board_error, %{code: _}} -> :ok
              {:error, _} -> :ok
            end
          end

        {:error, reason} ->
          Handle.edge(handle, Handle.edge_id("error/#{inspect(reason)}"))
      end

      :ok
    end)
  end

  test "module decoding and validation never panic, and agree with each other" do
    seeds = [Workloads.mix(), Workloads.toggle(), Workloads.pulse(), Workloads.edit(1)]
    caps = [0x01, 0x02, 0x03, 0x04, 0x10, 0x11]

    fuzz(seeds, 0xF0302, fn bytes, handle ->
      decoded = no_panic!(Native.decode_module(bytes))
      validated = no_panic!(Native.validate(bytes, caps, 32))
      Handle.edge(handle, Handle.edge_id("decode/#{tag(decoded)}"))
      Handle.edge(handle, Handle.edge_id("validate/#{tag(validated)}"))

      # A module that validates also decodes, instruction by instruction.
      if validated == :ok, do: {:ok, %{code: _}} = decoded

      # A module that does not even parse fails validation the same way.
      with {:error, {:module, reason}} <- decoded, do: {:error, {:module, ^reason}} = validated

      :ok
    end)
  end

  test "the virtual board answers any byte stream, and stays usable" do
    sim = Sim.new(max_instruction_budget: 5_000)

    fuzz(session_traffic(), 0xF0303, fn bytes, handle ->
      {:ok, out} = no_panic!(Sim.exchange(sim, bytes))
      Handle.edge(handle, Handle.edge_id("refused/#{length(out.refused)}"))

      for reply <- :binary.split(out.reply, <<0>>, [:global, :trim_all]) do
        # Every reply is a well-formed response from the board.
        {:ok, frame} = Native.decode_response(reply <> <<0>>)
        true = frame.is_response
        Handle.edge(handle, Handle.edge_id("reply/#{inspect(frame.message_type)}"))
      end

      {:ok, %{report: _}} = no_panic!(Sim.poll(sim, 100))
      :ok
    end)

    # After thousands of hostile inputs the same board still answers PING.
    {:ok, _} = Sim.exchange(sim, <<0>>)
    {:ok, ping, _} = Session.request(Session.new(), :ping)
    {:ok, out} = Sim.exchange(sim, ping.wire)
    assert {:ok, %{message_type: :pong}} = Session.decode(out.reply)
  end

  test "assembling arbitrary items never panics" do
    # The input bytes choose items, including ones out of range.
    fuzz([<<0, 1, 2, 3>>, <<40, 41, 42>>, <<255, 0, 255>>], 0xF0304, fn bytes, handle ->
      items = for <<a, b <- bytes>>, do: item(a, b)
      result = no_panic!(Asm.assemble(items, max_stack: 8))
      Handle.edge(handle, Handle.edge_id("asm/#{tag(result)}"))

      with {:ok, module} <- result do
        :ok = Asm.validate(module, [0x01, 0x02, 0x03, 0x04, 0x10, 0x11], 32)
      end

      :ok
    end)
  end

  test "the stream splitter keeps its bound on any byte stream" do
    fuzz(session_traffic(), 0xF0305, fn bytes, handle ->
      pieces = for <<chunk::binary-size(1) <- bytes>>, do: chunk

      {events, dec} =
        Enum.reduce(pieces, {[], StreamDecoder.new(64)}, fn piece, {acc, dec} ->
          {events, dec} = StreamDecoder.push(dec, piece)
          {acc ++ events, dec}
        end)

      true = StreamDecoder.pending(dec) < 64

      for event <- events do
        case event do
          {:frame, frame} ->
            Handle.edge(handle, Handle.edge_id("stream/frame"))
            true = byte_size(frame) <= 64 and :binary.last(frame) == 0

          {:error, :frame_too_large} ->
            Handle.edge(handle, Handle.edge_id("stream/too_large"))
        end
      end

      :ok
    end)
  end

  @bare ~w(halt nop push_false push_true dup drop swap over return_top add_u32 sub_u32
           mul_u32 and_u32 or_u32 xor_u32 shl_u32 shr_u32 eq_u32 lt_u32 nez_u32 bool_to_u32)a
  @with_operand ~w(push_u8 push_u16 push_u32 push_i16 local_get local_set call_u8 call_u16
                   label jump jump_if_false jump_if_true jump_s8)a

  # Two bytes to one item: the first picks the kind, the second an operand
  # spread across and beyond each kind's range.
  defp item(a, b) do
    kinds = length(@bare) + length(@with_operand)

    case rem(a, kinds) do
      n when n < length(@bare) -> Enum.at(@bare, n)
      n -> {Enum.at(@with_operand, n - length(@bare)), (b - 128) * 300}
    end
  end

  @types %{
    hello: 0x01,
    hello_ack: 0x02,
    caps_query: 0x03,
    caps_report: 0x04,
    program_begin: 0x05,
    program_chunk: 0x06,
    program_end: 0x07,
    run: 0x08,
    run_report: 0x09,
    stop: 0x0A,
    reset_vm: 0x0B,
    store_program: 0x0C,
    run_stored: 0x0D,
    read_state: 0x0E,
    state_report: 0x0F,
    subscribe: 0x10,
    event: 0x11,
    log: 0x12,
    error: 0x13,
    ping: 0x14,
    pong: 0x15,
    bootloader_reboot: 0x16
  }
  defp type_number(name), do: Map.fetch!(@types, name)

  # A result's kind without its detail, so each kind is one edge.
  defp tag(:ok), do: "ok"
  defp tag({:ok, _}), do: "ok"
  defp tag({:error, reason}) when is_tuple(reason), do: inspect(elem(reason, 0))
  defp tag({:error, reason}), do: inspect(reason)
end
