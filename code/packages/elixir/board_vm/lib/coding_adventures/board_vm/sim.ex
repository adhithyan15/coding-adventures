defmodule CodingAdventures.BoardVm.Sim do
  @moduledoc """
  A virtual Board VM board: the BVM01 endpoint a real board runs, in front of
  the `Sim.Machine` interpreter.

  `handle_raw/2` takes one raw request frame and returns the raw response
  frames plus the new board state — a pure function, so tests, the fake
  transport and the TCP test endpoint all drive the same model:

      {responses, sim} = Sim.handle_raw(sim, raw_request)

  ## What it implements

  * **Request admission** (BVM01 "Board request admission"): a frame is
    dispatched only if its id is nonzero, it is not flagged as a response or
    error, and its type is host-to-board or bidirectional. Anything else is
    dropped without a reply — answering a response could start an error
    loop.
  * `HELLO` → `HELLO_ACK` (version 1 only), `CAPS_QUERY` → `CAPS_REPORT`.
  * Upload: `PROGRAM_BEGIN` / `PROGRAM_CHUNK` (retransmits allowed) /
    `PROGRAM_END`, which checks length, CRC-32, structure and capabilities,
    refusing with `InvalidProgram` / `InvalidBytecode`.
  * `RUN` (foreground, or background in instruction slices), `STOP`,
    `RESET_VM`, and `PING` in both the empty and four-byte forms.
  * Everything else is `UnsupportedMessage`.

  Frames that fail to decode (bad CRC, broken COBS) get no reply here.
  """

  alias CodingAdventures.BoardVm.{Bvm1, Capability, Crc, Frame, Payload, Validator}
  alias CodingAdventures.BoardVm.Sim.Machine

  @error_codes %{
    invalid_frame: 0x0001,
    unsupported_version: 0x0002,
    unsupported_message: 0x0003,
    payload_too_large: 0x0004,
    invalid_program: 0x0200,
    invalid_bytecode: 0x0201
  }

  # Board-to-host-only types a board must not accept as requests.
  @board_only [0x02, 0x04, 0x09, 0x0F, 0x11, 0x12, 0x13]

  defstruct board_id: "beam-sim",
            runtime_id: "board-vm-beam-sim",
            board_nonce: 0x5EED_0001,
            max_frame_payload: 256,
            max_program_bytes: 4096,
            max_stack: 32,
            max_handles: 8,
            max_instruction_budget: 1_000_000,
            max_events: 100_000,
            capabilities: nil,
            read_level: nil,
            upload: nil,
            program: nil,
            machine: nil,
            events: []

  @type t :: %__MODULE__{}

  @doc """
  A fresh virtual board.

  Options: `:capabilities` (ids; default GPIO and time), `:max_stack`
  (default 32, the ESP32 bound), `:max_frame_payload` (256, the TCP
  server's), `:max_program_bytes`, `:max_handles`, `:board_id`,
  `:read_level` (see `Sim.Machine`), `:max_instruction_budget` and
  `:max_events`.

  The virtual board answers requests from a peer it does not trust, so it
  bounds the work one frame can buy. A RUN's `instruction_budget` is clamped
  to `max_instruction_budget` (default 1,000,000; a budget of 0 means
  100,000). The event history holds at most `max_events` (default
  100,000): each run's events are added at the newest end and the oldest
  are discarded. One machine also stops recording once it has logged
  `max_events` (counting the rest in `events_dropped`), so a background or
  handle-keeping program that saturates its log adds nothing more. Without these limits, one RUN of a program that loops forever
  around a write, with a budget of `0xFFFFFFFF`, would occupy the process
  for most of an hour and record a billion events. `time_budget_ms` is not
  enforced: the virtual board has no clock, and its sleeps take no time.
  """
  @spec new(keyword()) :: t()
  def new(opts \\ []) do
    caps =
      Keyword.get_lazy(opts, :capabilities, fn ->
        Capability.ids_for_families([:gpio_digital, :time])
      end)

    struct!(
      __MODULE__,
      opts
      |> Keyword.put(:capabilities, MapSet.new(caps))
      |> Keyword.put_new(:read_level, &Machine.default_read_level/2)
    )
  end

  @doc "Every GPIO/time effect since the board was created, oldest first."
  @spec events(t()) :: list()
  def events(%__MODULE__{events: events}), do: Enum.reverse(events)

  @doc "Handle one wire frame; returns `{response_wire_frames, sim}`."
  @spec handle_wire(t(), binary()) :: {[binary()], t()}
  def handle_wire(sim, wire) do
    case Frame.decode_wire_raw(wire) do
      {:ok, raw} ->
        {raws, sim} = handle_raw(sim, raw)
        {Enum.map(raws, &Frame.encode_wire/1), sim}

      {:error, _} ->
        {[], sim}
    end
  end

  @doc "Handle one raw frame; returns `{response_raw_frames, sim}`."
  @spec handle_raw(t(), binary()) :: {[binary()], t()}
  def handle_raw(sim, raw) do
    case Frame.decode_raw(raw) do
      {:ok, frame} -> if admitted?(frame), do: dispatch(sim, frame), else: {[], sim}
      {:error, _} -> {[], sim}
    end
  end

  defp admitted?(%{request_id: 0}), do: false
  defp admitted?(%{flags: flags}) when flags > 1, do: false
  defp admitted?(%{message_type: type}), do: type not in @board_only

  defp dispatch(sim, %{message_type: 0x01} = f), do: hello(sim, f)
  defp dispatch(sim, %{message_type: 0x03} = f), do: reply(sim, f, :caps_report, caps(sim))
  defp dispatch(sim, %{message_type: 0x05} = f), do: program_begin(sim, f)
  defp dispatch(sim, %{message_type: 0x06} = f), do: program_chunk(sim, f)
  defp dispatch(sim, %{message_type: 0x07} = f), do: program_end(sim, f)
  defp dispatch(sim, %{message_type: 0x08} = f), do: run(sim, f)
  defp dispatch(sim, %{message_type: 0x0A} = f), do: stop(sim, f)
  defp dispatch(sim, %{message_type: 0x0B} = f), do: reply(release(sim), f, :reset_vm, <<>>)
  defp dispatch(sim, %{message_type: 0x14} = f), do: ping(sim, f)
  defp dispatch(sim, f), do: error(sim, f, :unsupported_message, "unsupported message")

  # -- HELLO / CAPS ----------------------------------------------------------

  defp hello(sim, f) do
    case Payload.decode_hello(f.payload) do
      {:ok, %{min_version: min, max_version: max} = hello} when min <= 1 and max >= 1 ->
        ack = %{
          selected_version: 1,
          board_name: sim.board_id,
          runtime_name: sim.runtime_id,
          host_nonce: hello.host_nonce,
          board_nonce: sim.board_nonce,
          max_frame_payload: sim.max_frame_payload
        }

        reply(sim, f, :hello_ack, Payload.encode_hello_ack(ack))

      {:ok, _} ->
        error(sim, f, :unsupported_version, "no mutually supported version")

      {:error, _} ->
        error(sim, f, :invalid_frame, "invalid frame")
    end
  end

  defp caps(sim) do
    callable =
      sim.capabilities
      |> Enum.sort()
      |> Enum.map(fn id ->
        name = (Capability.fetch(id) || %{name: "vendor"}).name
        %{id: id, version: 1, flags: 0x0001, name: name}
      end)

    Payload.encode_caps_report(%{
      board_id: sim.board_id,
      runtime_id: sim.runtime_id,
      max_program_bytes: sim.max_program_bytes,
      max_stack_values: sim.max_stack,
      max_handles: sim.max_handles,
      supports_store_program: false,
      capabilities:
        callable ++ [%{id: 0x7001, version: 1, flags: 0x0002, name: "program.ram_exec"}]
    })
  end

  # -- upload ------------------------------------------------------------------

  defp program_begin(sim, f) do
    case Payload.decode_program_begin(f.payload) do
      {:ok, %{total_len: len}} when len > sim.max_program_bytes ->
        error(sim, f, :payload_too_large, "program too large")

      {:ok, begin} ->
        upload = Map.merge(begin, %{buffer: :binary.copy(<<0>>, begin.total_len), covered: []})
        reply(%{sim | upload: upload, program: nil}, f, :program_begin, f.payload)

      {:error, _} ->
        error(sim, f, :invalid_frame, "invalid frame")
    end
  end

  defp program_chunk(sim, f) do
    with {:ok, chunk} <- Payload.decode_program_chunk(f.payload),
         %{program_id: id} = upload when id == chunk.program_id <- sim.upload,
         true <- chunk.offset + byte_size(chunk.bytes) <= upload.total_len do
      len = byte_size(chunk.bytes)
      <<before::binary-size(chunk.offset), _::binary-size(len), rest::binary>> = upload.buffer
      buffer = <<before::binary, chunk.bytes::binary, rest::binary>>
      covered = merge([{chunk.offset, chunk.offset + len} | upload.covered])

      reply(
        %{sim | upload: %{upload | buffer: buffer, covered: covered}},
        f,
        :program_chunk,
        f.payload
      )
    else
      {:error, _} -> error(sim, f, :invalid_frame, "invalid frame")
      _ -> error(sim, f, :invalid_program, "chunk outside the upload")
    end
  end

  # Merge [start, end) intervals so coverage is easy to test at END.
  defp merge(intervals) do
    intervals
    |> Enum.sort()
    |> Enum.reduce([], fn
      {s, e}, [{ps, pe} | rest] when s <= pe -> [{ps, max(pe, e)} | rest]
      interval, acc -> [interval | acc]
    end)
    |> Enum.reverse()
  end

  defp program_end(sim, f) do
    with {:ok, %{program_id: id}} <- Payload.decode_program_end(f.payload),
         %{program_id: ^id} = up <- sim.upload,
         true <- complete?(up),
         true <- Crc.crc32(up.buffer) == up.program_crc32 do
      case validate(sim, up.buffer) do
        {:ok, module} ->
          reply(
            %{sim | upload: nil, program: %{id: id, module: module}},
            f,
            :program_end,
            f.payload
          )

        {:error, reason} ->
          error(
            %{sim | upload: nil},
            f,
            :invalid_bytecode,
            "invalid bytecode: #{inspect(reason)}"
          )
      end
    else
      {:error, _} -> error(sim, f, :invalid_frame, "invalid frame")
      _ -> error(%{sim | upload: nil}, f, :invalid_program, "incomplete or corrupt upload")
    end
  end

  defp complete?(%{total_len: 0}), do: true
  defp complete?(%{total_len: len, covered: [{0, len}]}), do: true
  defp complete?(_), do: false

  defp validate(sim, bytes) do
    with {:ok, module} <- Bvm1.parse(bytes),
         :ok <- Validator.validate(module, sim.capabilities, sim.max_stack) do
      {:ok, module}
    end
  end

  # -- run ---------------------------------------------------------------------

  defp run(sim, f) do
    case Payload.decode_run_request(f.payload) do
      {:ok, %{program_id: id} = req} when is_map(sim.program) and sim.program.id == id ->
        machine =
          if Bitwise.band(req.flags, 0x01) != 0 or sim.machine == nil,
            do:
              Machine.new(sim.program.module,
                read_level: sim.read_level,
                max_handles: sim.max_handles,
                max_events: sim.max_events
              ),
            else: sim.machine

        requested = if req.instruction_budget == 0, do: 100_000, else: req.instruction_budget
        before = machine.event_count
        machine = Machine.run(machine, min(requested, sim.max_instruction_budget))
        # The machine's log is newest first, so its head is this run's events.
        new_events = Enum.take(machine.events, machine.event_count - before)
        sim = %{sim | events: Enum.take(new_events ++ sim.events, sim.max_events)}
        background = Bitwise.band(req.flags, 0x04) != 0
        status = run_status(machine.status, background)
        keep = status == :running or Bitwise.band(req.flags, 0x02) != 0
        report = report(id, status, machine)
        reply(%{sim | machine: if(keep, do: machine, else: nil)}, f, :run_report, report)

      {:ok, _} ->
        error(sim, f, :invalid_program, "no such program")

      {:error, _} ->
        error(sim, f, :invalid_frame, "invalid frame")
    end
  end

  defp run_status(:budget_exceeded, true), do: :running
  defp run_status(status, _background), do: status

  defp report(id, status, machine) do
    Payload.encode_run_report(%{
      program_id: id,
      status: status,
      instructions_executed: Bitwise.band(machine.executed, 0xFFFF_FFFF),
      elapsed_ms: Bitwise.band(machine.elapsed_ms, 0xFFFF_FFFF),
      stack_depth: min(length(machine.stack), 255),
      open_handles: map_size(machine.handles),
      returns: machine.returns
    })
  end

  defp stop(sim, f) do
    id = if sim.program, do: sim.program.id, else: 0
    machine = sim.machine || %Machine{}
    reply(release(sim), f, :run_report, report(id, :stopped, machine))
  end

  defp release(sim), do: %{sim | machine: nil}

  # -- ping --------------------------------------------------------------------

  defp ping(sim, %{payload: payload} = f) when byte_size(payload) in [0, 4],
    do: reply(sim, f, :pong, payload)

  defp ping(sim, f), do: error(sim, f, :invalid_frame, "invalid frame")

  # -- replies -----------------------------------------------------------------

  defp reply(sim, f, type, payload) do
    frame = %{
      flags: Frame.flag_is_response(),
      message_type: Frame.message_type(type),
      request_id: f.request_id,
      payload: payload
    }

    {[Frame.encode_raw(frame)], sim}
  end

  defp error(sim, f, code, message) do
    payload =
      Payload.encode_error(%{
        code: Map.fetch!(@error_codes, code),
        request_id: f.request_id,
        program_id: 0xFFFF,
        bytecode_offset: 0xFFFF_FFFF,
        message: message
      })

    frame = %{
      flags: Bitwise.bor(Frame.flag_is_response(), Frame.flag_is_error_response()),
      message_type: Frame.message_type(:error),
      request_id: f.request_id,
      payload: payload
    }

    {[Frame.encode_raw(frame)], sim}
  end
end
