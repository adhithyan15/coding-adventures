defmodule CodingAdventures.BoardVm.Sim do
  @moduledoc """
  A virtual Board VM board: the firmware's own Rust code over fake hardware.

  There is one Board VM, and it is written in Rust. There is one virtual
  board too, the Rust crate `board-vm-virtual`, and this module is how the
  BEAM holds one: the firmware's `BoardVmDevice` dispatcher, stream endpoint,
  `board-vm-runtime` interpreter and HAL adapter, with fake peripherals
  where the registers were.

      host bytes ──▶ DeviceStreamEndpoint ──▶ BoardVmDevice ──▶ Runtime ──▶ HAL adapter
                     (COBS, framing)          (admission,       (BVM1)          │
                                               upload, RUN)                 fake peripherals

  The board is a resource owned by the BEAM: it lives as long as something
  holds the `%Sim{}`, and every call into it is serialized by a lock in
  Rust, so processes may share one.

      sim = Sim.new()
      {:ok, out} = Sim.exchange(sim, request_wire)
      out.reply   #=> the board's reply bytes
      out.events  #=> what the program did, e.g. [{:gpio_open, 2, :output}, …]

  ## Which board

  `:profile` picks one, or `:scenario` describes one, wiring and faults
  included (the format `board-vm-virtual` documents):

      Sim.new(scenario: "board uno-r4-wifi\\ni2c 0 0x76 bme280\\nfault i2c 0 0x76 stuck")

  | Profile | What it is |
  | --- | --- |
  | `:esp32` (the default) | **unqualified**: the ESP32 HAL adapter over fakes, GPIO and time only |
  | `:uno_r4_wifi` | mirrors the Uno R4 WiFi firmware, its limits included |
  | `:pico`, `:pico_w` | unqualified, as `:esp32` |

  Nothing run on an unqualified profile is evidence about a board. The
  default is `:esp32` only until the Uno firmware can answer `CAPS_QUERY`,
  which `CodingAdventures.BoardVm.Board` sends (BVM26, "As built (F2d)").

  A virtual board is not kinder than a real one where the two can be told
  apart here: a module too big for one reply buffer fails, an input nothing
  drives and nothing pulls reads as noise, and a stuck I²C bus
  [hangs](`hung?/1`) the board until `restart/1`.

  ## Limits

  The virtual board answers a peer it does not trust, so it bounds the work
  one call can buy:

  * a RUN asking for more than `:max_instruction_budget` instructions
    (default 1,000,000) is refused by the device's own admission hook: no
    reply and no state change, listed under `refused` in the outcome;
  * each call records at most `:max_events` events (default 100,000) and
    counts the rest in `events_dropped`;
  * one call serves at most 32 frames and holds at most 1 MiB of unread
    input; further frames wait for the next call (`pending` bytes);
  * a scenario is at most 16 KiB.
  """

  alias CodingAdventures.BoardVm.{Native, Session}

  # `board-vm-virtual`'s MAX_SCENARIO_BYTES; the NIF refuses more too.
  @max_scenario_bytes 16 * 1024

  @enforce_keys [:ref]
  defstruct [:ref]

  @type t :: %__MODULE__{ref: reference()}

  @typedoc "What a program did to the board."
  @type event ::
          {:gpio_open, non_neg_integer(), :input | :output | :input_pullup | :input_pulldown}
          | {:gpio_write, non_neg_integer(), boolean()}
          | {:gpio_read, non_neg_integer(), boolean()}
          | {:gpio_close, non_neg_integer()}
          | {:gpio_close_failed, non_neg_integer()}
          | {:sleep_ms, non_neg_integer()}

  @doc """
  A fresh virtual board.

  Options (keyword list or map): `:profile` (`:esp32`, the default,
  `:uno_r4_wifi`, `:pico` or `:pico_w`) or `:scenario` (text, at most 16
  KiB), not both; `:max_instruction_budget` (0..100,000,000), `:max_events`
  (0..1,000,000) and `:board_nonce` (`u32`, the nonce its `HELLO_ACK`
  reports). An unknown key, profile or scenario statement raises
  `ArgumentError`, so a typo is not ignored.
  """
  @spec new(keyword() | map()) :: t()
  def new(opts \\ []) do
    opts = Map.new(opts)

    case Map.keys(opts) --
           [:profile, :scenario, :max_instruction_budget, :max_events, :board_nonce] do
      [] -> :ok
      unknown -> raise ArgumentError, "unknown Sim options: #{inspect(unknown)}"
    end

    case Native.sim_new(board_options(opts)) do
      {:ok, ref} ->
        %__MODULE__{ref: ref}

      {:error, {:scenario, line, reason}} ->
        raise ArgumentError, "scenario line #{line}: #{reason}"

      {:error, :scenario_not_utf8} ->
        raise ArgumentError, "a scenario is UTF-8 text"

      {:error, :unknown_profile} ->
        raise ArgumentError, "unknown Sim profile: #{inspect(opts[:profile])}"
    end
  end

  # The names are Rust's (`uno-r4-wifi`), spelled as atoms here.
  defp board_options(%{scenario: _, profile: _}),
    do: raise(ArgumentError, "give a Sim :profile or a :scenario, not both")

  defp board_options(%{scenario: text} = opts)
       when is_binary(text) and byte_size(text) <= @max_scenario_bytes,
       do: opts

  defp board_options(%{scenario: text}) when is_binary(text),
    do:
      raise(
        ArgumentError,
        "scenario is #{byte_size(text)} bytes; at most #{@max_scenario_bytes}"
      )

  defp board_options(%{scenario: other}),
    do: raise(ArgumentError, "a scenario is a string, got #{inspect(other, limit: 5)}")

  defp board_options(opts) do
    case Map.get(opts, :profile, :esp32) do
      profile when is_atom(profile) ->
        name = profile |> Atom.to_string() |> String.replace("_", "-")

        # No profile's name is long; a longer one is unknown without asking.
        if byte_size(name) > 32,
          do: raise(ArgumentError, "unknown Sim profile: #{inspect(profile)}")

        Map.put(opts, :profile, name)

      other ->
        raise ArgumentError, "a Sim profile is an atom, got #{inspect(other, limit: 5)}"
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

  @doc """
  What passes on a link while one request crosses it: the board's loop runs a
  background program a few slices, as many as the `sim://` link gives it (the
  number is Rust's, in `board-vm-virtual`). Returns `{:ok, %{events:,
  events_dropped:}}`. `Transport.Fake` calls this before each request; a
  `Sim` used directly moves only when `poll/2` or this is called.
  """
  @spec link_time(t()) :: {:ok, map()} | {:error, atom()}
  def link_time(%__MODULE__{ref: ref}), do: Native.sim_link_time(ref)

  @doc """
  Hold `pin` at a level. A pin nobody holds reads as its pull says, and as
  noise with no pull. `{:error, :no_such_pin}` for a pin the fake hardware
  does not have.
  """
  @spec set_input(t(), non_neg_integer(), boolean()) ::
          :ok | {:error, :no_such_pin | :pin_refused}
  def set_input(%__MODULE__{ref: ref}, pin, high), do: Native.sim_set_input(ref, pin, high)

  @doc """
  Has the board hung? A transaction on a stuck I²C bus never returns on the
  Uno R4 WiFi, so from then on the board takes bytes and says nothing, and
  its outputs stay as they were.
  """
  @spec hung?(t()) :: boolean() | {:error, :sim_poisoned}
  def hung?(%__MODULE__{ref: ref}) do
    with {:ok, hung} <- Native.sim_hung(ref), do: hung
  end

  @doc """
  Press the reset button: outputs released, the program lost, the board's
  clock from zero, unread bytes gone. A bus still stuck hangs it again.
  """
  @spec restart(t()) :: :ok | {:error, :sim_poisoned}
  def restart(%__MODULE__{ref: ref}), do: Native.sim_restart(ref)

  @modes %{input: 0, output: 1, input_pullup: 2, input_pulldown: 3}

  @doc """
  Events as the numeric `{kind, pin, arg}` triples of the Rust `.vmtrace`
  files: 1 open (arg = mode), 2 write (1 high), 3 read (1 high), 4 close,
  5 sleep (pin 0, arg = ms). A refused close (`:gpio_close_failed`, a
  scenario fault) did nothing to the pin, and the format has no kind for it:
  it is left out.

      iex> CodingAdventures.BoardVm.Sim.trace([{:gpio_open, 2, :output}, {:sleep_ms, 5}])
      [{1, 2, 1}, {5, 0, 5}]
  """
  @spec trace([event()]) :: [{1..5, non_neg_integer(), non_neg_integer()}]
  def trace(events),
    do: for(event <- events, not match?({:gpio_close_failed, _}, event), do: triple(event))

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
