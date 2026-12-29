defmodule CodingAdventures.BoardVm.Sim do
  @moduledoc """
  A virtual Board VM board: the firmware's own Rust code, with recorded pins.

  There is one Board VM, and it is written in Rust. A virtual board is that
  VM, not a model of it: `new/1` creates, inside the native extension, the
  same `BoardVmDevice` dispatcher, `DeviceStreamEndpoint` stream reader and
  `board-vm-runtime` interpreter that an ESP32 runs. Only the bottom layer
  differs: a HAL that records what a program did to the pins instead of
  doing it.

      host bytes ──▶ DeviceStreamEndpoint ──▶ BoardVmDevice ──▶ Runtime ──▶ SimHal
                     (COBS, framing)          (admission,       (BVM1)      (records
                                               upload, RUN)                  events)

  The board is a resource owned by the BEAM: it lives as long as something
  holds the `%Sim{}`, and every call into it is serialized by a lock in
  Rust, so processes may share one.

      sim = Sim.new()
      {:ok, out} = Sim.exchange(sim, request_wire)
      out.reply   #=> the board's reply bytes
      out.events  #=> what the program did, e.g. [{:gpio_open, 2, :output}, …]

  ## Limits

  The virtual board answers a peer it does not trust, so it bounds the work
  one call can buy:

  * a RUN asking for more than `:max_instruction_budget` instructions
    (default 1,000,000) is refused by the device's own admission hook: no
    reply and no state change, listed under `refused` in the outcome;
  * each call records at most `:max_events` events (default 100,000) and
    counts the rest in `events_dropped`;
  * one call serves at most 32 frames and holds at most 1 MiB of unread
    input; further frames wait for the next call (`pending` bytes).

  Program bytes (4,096), stack depth (32) and open handles (8) are fixed
  when the native extension is compiled: they are type parameters of the
  Rust device. The board advertises GPIO and time, the `blink_mvp` set.
  """

  alias CodingAdventures.BoardVm.{Native, Session}

  @enforce_keys [:ref]
  defstruct [:ref]

  @type t :: %__MODULE__{ref: reference()}

  @typedoc "What a program did to the board."
  @type event ::
          {:gpio_open, non_neg_integer(), :input | :output | :input_pullup | :input_pulldown}
          | {:gpio_write, non_neg_integer(), boolean()}
          | {:gpio_read, non_neg_integer(), boolean()}
          | {:gpio_close, non_neg_integer()}
          | {:sleep_ms, non_neg_integer()}

  @doc """
  A fresh virtual board.

  Options (keyword list or map): `:max_instruction_budget` (0..100,000,000),
  `:max_events` (0..1,000,000) and `:board_nonce` (`u32`, the nonce its
  `HELLO_ACK` reports). Unknown keys raise, so a typo is not ignored.
  """
  @spec new(keyword() | map()) :: t()
  def new(opts \\ []) do
    opts = Map.new(opts)

    case Map.keys(opts) -- [:max_instruction_budget, :max_events, :board_nonce] do
      [] -> :ok
      unknown -> raise ArgumentError, "unknown Sim options: #{inspect(unknown)}"
    end

    case Native.sim_new(opts) do
      {:ok, ref} -> %__MODULE__{ref: ref}
    end
  end

  @doc """
  Send bytes to the board, as if over its serial line, and collect what it
  did. Bytes need not be whole frames: a partial frame waits for the rest.

  Returns `{:ok, outcome}` where `outcome` has `reply` (the bytes the board
  wrote back), `events` (what programs did, oldest first),
  `events_dropped`, `refused` (`{:instruction_budget, n}` for each RUN
  refused by the budget limit), `stream_errors` (frames dropped as
  unparseable, as a board drops them) and `pending` (unread input bytes).
  Returns `{:error, :input_overflow}` when the input would pass 1 MiB.
  """
  @spec exchange(t(), iodata()) :: {:ok, map()} | {:error, atom()}
  def exchange(%__MODULE__{ref: ref}, bytes),
    do: Native.sim_exchange(ref, IO.iodata_to_binary(bytes))

  @doc """
  Give a background run one slice of at most `budget` instructions (the
  device clamps slices further). Returns `{:ok, %{report:, events:,
  events_dropped:}}` where `report` is `:idle` when nothing runs in the
  background, a run report, or `{:error, why}` when the run ended early:
  `:invalid_program`, `:invalid_bytecode`, or `{:runtime, kind, ip}` with
  the runtime's fault kind (`:stack_underflow`, `:type_mismatch`, …) and the
  bytecode offset. A slice above the board's instruction cap is
  `{:error, {:instruction_budget, n}}`.
  """
  @spec poll(t(), non_neg_integer()) :: {:ok, map()} | {:error, term()}
  def poll(%__MODULE__{ref: ref}, budget), do: Native.sim_poll(ref, budget)

  @doc "Set the level `gpio_read` reports for `pin` (default low)."
  @spec set_input(t(), non_neg_integer(), boolean()) :: :ok | {:error, :too_many_inputs}
  def set_input(%__MODULE__{ref: ref}, pin, high), do: Native.sim_set_input(ref, pin, high)

  @modes %{input: 0, output: 1, input_pullup: 2, input_pulldown: 3}

  @doc """
  Events as the numeric `{kind, pin, arg}` triples of the Rust `.vmtrace`
  files: 1 open (arg = mode), 2 write (1 high), 3 read (1 high), 4 close,
  5 sleep (pin 0, arg = ms).

      iex> CodingAdventures.BoardVm.Sim.trace([{:gpio_open, 2, :output}, {:sleep_ms, 5}])
      [{1, 2, 1}, {5, 0, 5}]
  """
  @spec trace([event()]) :: [{1..5, non_neg_integer(), non_neg_integer()}]
  def trace(events), do: Enum.map(events, &triple/1)

  defp triple({:gpio_open, pin, mode}), do: {1, pin, Map.fetch!(@modes, mode)}
  defp triple({:gpio_write, pin, high}), do: {2, pin, bit(high)}
  defp triple({:gpio_read, pin, high}), do: {3, pin, bit(high)}
  defp triple({:gpio_close, pin}), do: {4, pin, 0}
  defp triple({:sleep_ms, ms}), do: {5, 0, ms}

  defp bit(true), do: 1
  defp bit(false), do: 0

  @doc """
  Upload `module` to a fresh virtual board, run it in the foreground, and
  report. This is what `CodingAdventures.BoardVm.simulate/2` calls; it
  speaks real BVM01 to the board, frame by frame.

  Options: `:budget` (default 1,000,000 instructions) and `:inputs`
  (`%{pin => high?}`, the levels `gpio_read` sees). Unknown keys raise
  `ArgumentError`, so `input:` for `inputs:` is not silently ignored.
  """
  @spec run(binary(), keyword()) :: {:ok, map()} | {:error, term()}
  def run(module, opts \\ []) when is_binary(module) do
    unless Keyword.keyword?(opts),
      do:
        raise(
          ArgumentError,
          "simulate options must be a keyword list, got #{inspect(opts, limit: 5)}"
        )

    case Keyword.keys(opts) -- [:budget, :inputs] do
      [] -> :ok
      unknown -> raise ArgumentError, "unknown simulate options: #{inspect(unknown)}"
    end

    # The NIF takes modules of at most 1 MiB; past that, say so rather than
    # fail a match on a request that holds the whole module.
    if byte_size(module) > 1_048_576,
      do: raise(ArgumentError, "module is #{byte_size(module)} bytes; at most 1,048,576")

    budget = Keyword.get(opts, :budget, 1_000_000)
    sim = new(max_instruction_budget: budget, max_events: 1_000_000)

    inputs = Keyword.get(opts, :inputs, %{})

    unless (is_map(inputs) and not is_struct(inputs)) or
             (is_list(inputs) and not List.improper?(inputs)),
           do:
             raise(
               ArgumentError,
               "inputs must be a map of pin => level, got #{inspect(inputs, limit: 5)}"
             )

    Enum.each(inputs, fn
      {pin, high} ->
        case set_input(sim, pin, high) do
          :ok -> :ok
          {:error, reason} -> raise ArgumentError, "input #{inspect(pin)}: #{inspect(reason)}"
        end

      other ->
        raise ArgumentError, "inputs must be pin => level pairs, got #{inspect(other, limit: 5)}"
    end)

    with {:ok, hello, s} <-
           call(sim, Session.new(), {:hello, Session.host_name(), 1}, :hello_ack),
         {:ok, s} <- upload(sim, s, module, hello.max_frame_payload) do
      foreground(sim, s, budget)
    end
  end

  defp upload(sim, s, module, room) do
    with {:ok, _, s} <- call(sim, s, {:program_begin, 1, module}, :program_begin),
         {:ok, s} <- chunks(sim, s, module, 0, room),
         {:ok, _, s} <- call(sim, s, {:program_end, 1}, :program_end) do
      {:ok, s}
    end
  end

  defp chunks(_sim, s, module, offset, _room) when offset >= byte_size(module), do: {:ok, s}

  defp chunks(sim, s, module, offset, room) do
    with {:ok, built, bytes, s} <- Session.program_chunk(s, 1, module, offset, room),
         {:ok, _, _events} <- send_built(sim, built, :program_chunk) do
      chunks(sim, s, module, offset + byte_size(bytes), room)
    else
      {:board_error, error, _events} -> {:error, {:board, error}}
      {:error, reason} -> {:error, reason}
    end
  end

  # RUN flags 0x01: reset the VM first, as a board's first run would.
  defp foreground(sim, s, budget) do
    {:ok, built, _s} = Session.request(s, {:run, 1, 0x01, budget, 0})

    case send_built(sim, built, :run_report) do
      {:ok, report, events} -> {:ok, Map.put(report, :events, events)}
      {:board_error, error, events} -> {:ok, %{fault: error, events: events}}
      {:error, reason} -> {:error, reason}
    end
  end

  defp call(sim, s, request, expected) do
    {:ok, built, s} = Session.request(s, request)

    case send_built(sim, built, expected) do
      {:ok, body, _events} -> {:ok, body, s}
      {:board_error, error, _events} -> {:error, {:board, error}}
      {:error, reason} -> {:error, reason}
    end
  end

  defp send_built(sim, built, expected) do
    {:ok, out} = exchange(sim, built.wire)

    with {:ok, response} <- Session.decode(out.reply) do
      case Session.admit(response, built.request_id, expected) do
        {:ok, body} -> {:ok, body, out.events}
        {:board_error, error} -> {:board_error, error, out.events}
        {:error, reason} -> {:error, reason}
      end
    end
  end
end
