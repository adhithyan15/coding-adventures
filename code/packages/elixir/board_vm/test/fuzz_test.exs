defmodule CodingAdventures.BoardVm.FuzzTest do
  # Coverage-guided mutation fuzzing (VER06) with the lane's own engine.
  #
  # Every decoder here faces untrusted bytes — a board's replies, a host's
  # requests, a module from disk — so the rule is the same for each: return
  # `{:ok, _}` or `{:error, _}`, never raise, and never accept something
  # that does not re-encode to the same meaning. A raise inside a target is
  # what the engine records as a crash; `Report.clean?/1` is false if any
  # happened (and also if nothing ran at all).
  use ExUnit.Case, async: true

  alias CodingAdventures.BoardVm.{
    Bvm1,
    Capability,
    Frame,
    Payload,
    Session,
    Sim,
    StreamDecoder,
    Validator,
    Workloads
  }

  alias CodingAdventures.BoardVm.Sim.Machine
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

  # Seeds: real traffic from a session against the simulated board.
  defp session_traffic do
    sim = Sim.new()
    s = Session.new()

    builders = [
      &Session.hello(&1, 7),
      &Session.caps_query/1,
      &Session.program_begin(&1, 1, Workloads.pulse()),
      &Session.program_chunk(&1, 1, 0, Workloads.pulse()),
      &Session.program_end(&1, 1),
      &Session.run(&1, 1, 1, 0, 0),
      &Session.ping(&1, 5),
      &Session.stop/1
    ]

    {wires, _, _} =
      Enum.reduce(builders, {[], sim, s}, fn build, {acc, sim, s} ->
        {_id, wire, s} = build.(s)
        {replies, sim} = Sim.handle_wire(sim, wire)
        {acc ++ [wire | replies], sim, s}
      end)

    wires
  end

  @payload_decoders [
    &Payload.decode_hello/1,
    &Payload.decode_hello_ack/1,
    &Payload.decode_capability/1,
    &Payload.decode_caps_header/1,
    &Payload.decode_caps_report/1,
    &Payload.decode_program_begin/1,
    &Payload.decode_program_chunk/1,
    &Payload.decode_program_end/1,
    &Payload.decode_run_request/1,
    &Payload.decode_run_report_header/1,
    &Payload.decode_run_report/1,
    &Payload.decode_store_program/1,
    &Payload.decode_error/1,
    &Payload.decode_nonce/1,
    &Payload.decode_value/1
  ]

  test "the wire decoder and every payload decoder are total" do
    fuzz(session_traffic(), 0xF0221, fn bytes, handle ->
      case Frame.decode_wire(bytes) do
        {:ok, frame} ->
          Handle.edge(handle, Handle.edge_id("frame/ok"))
          # Anything accepted re-encodes to the same frame.
          {:ok, ^frame} = Frame.decode_wire(Frame.encode(frame))
          _ = Session.admit(frame, frame.request_id, :pong)

        {:error, reason} ->
          Handle.edge(handle, Handle.edge_id("frame/#{inspect(reason)}"))
      end

      for decode <- @payload_decoders do
        case decode.(bytes) do
          {:ok, _} -> :ok
          {:ok, _, _} -> :ok
          {:error, _} -> :ok
        end
      end

      :ok
    end)
  end

  test "module parsing, validation and execution never raise" do
    seeds = [Workloads.mix(), Workloads.toggle(), Workloads.pulse(), Workloads.edit(1)]
    caps = Capability.ids_for_families([:gpio_digital, :time])

    fuzz(seeds, 0xF0222, fn bytes, handle ->
      case Bvm1.parse(bytes) do
        {:ok, module} ->
          Handle.edge(handle, Handle.edge_id("module/ok"))

          case Validator.validate(module, caps, 32) do
            :ok ->
              Handle.edge(handle, Handle.edge_id("module/valid"))
              m = module |> Machine.new() |> Machine.run(2_000)
              Handle.edge(handle, Handle.edge_id("run/#{m.status}"))

              # The validator's promise (see the property test).
              case m.fault do
                {reason, _} when reason in [:invalid_bytecode, :unsupported_capability] ->
                  raise "validated module faulted with #{reason}"

                _ ->
                  :ok
              end

            {:error, reason} ->
              Handle.edge(handle, Handle.edge_id("validate/#{inspect(tag(reason))}"))
          end

        {:error, reason} ->
          Handle.edge(handle, Handle.edge_id("parse/#{inspect(reason)}"))
      end

      :ok
    end)
  end

  # The error's kind without its position, so each kind is one edge.
  defp tag(reason) when is_tuple(reason), do: elem(reason, 0)
  defp tag(reason), do: reason

  test "the virtual board answers any request bytes without crashing" do
    fuzz(session_traffic(), 0xF0223, fn bytes, handle ->
      {replies, _sim} = Sim.handle_wire(Sim.new(), bytes)

      for reply <- replies do
        # Every reply is a well-formed response to some request.
        {:ok, frame} = Frame.decode_wire(reply)
        true = Bitwise.band(frame.flags, 0x02) != 0
        Handle.edge(handle, Handle.edge_id("reply/#{frame.message_type}"))
      end

      :ok
    end)
  end

  test "the stream decoder keeps its bound on any byte stream" do
    fuzz(session_traffic(), 0xF0224, fn bytes, handle ->
      # Feed the input in uneven pieces.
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
end
