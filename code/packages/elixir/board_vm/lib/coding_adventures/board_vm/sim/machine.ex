defmodule CodingAdventures.BoardVm.Sim.Machine do
  @moduledoc """
  A BVM02 interpreter with a recording GPIO/time HAL — the VM half of the
  virtual board.

  This is a second, independent implementation of the Board VM: it shares
  no code with the Rust `board-vm-runtime`, only the spec. When both
  implementations run the same module and record the same effects, in the
  same order, with the same result and the same instruction count, that is
  evidence that both read BVM02 the same way.

  ## The machine

      ip        instruction pointer (byte offset into code)
      stack     operand stack, top first; bounded by the module's max_stack
      locals    8 slots, each `:unit` until set
      handles   open GPIO handles: handle number -> %{pin, mode}
      executed  instructions executed so far (the terminating one counts)

  Values are tagged exactly like protocol values (`{:u32, n}`,
  `{:bool, b}`, `{:handle, n}`, ...). Every operation checks its operand
  types and *faults* with `:type_mismatch` instead of guessing — the same
  rule the Rust runtime follows.

  ## Effects

  The HAL does not touch hardware. It appends one entry per effect, in the
  shape of the BVM20 trace (`oracle.py`):

      {1, pin, mode}     gpio.open
      {2, pin, level}    gpio.write   (level 0 or 1)
      {3, pin, level}    gpio.read    (the level the read returned)
      {4, pin, 0}        gpio.close
      {5, 0, ms}         time.sleep_ms (no real waiting; the clock advances)

  What a read returns is an injected function `read_level.(pin, mode)`; the
  default models BVM20's wiring: a pulled-up pin with nothing attached reads
  1, anything else reads 0.
  """

  import Bitwise

  alias CodingAdventures.BoardVm.Op

  @mask32 0xFFFF_FFFF
  @max_locals 8

  defstruct code: <<>>,
            pool: <<>>,
            max_stack: 0,
            ip: 0,
            stack: [],
            locals: %{},
            handles: %{},
            next_handle: 1,
            max_handles: 8,
            executed: 0,
            events: [],
            event_count: 0,
            max_events: 100_000,
            events_dropped: 0,
            elapsed_ms: 0,
            read_level: nil,
            status: :ready,
            returns: [],
            fault: nil

  @type t :: %__MODULE__{}

  @doc "The default input model: pull-up reads 1, everything else 0."
  def default_read_level(_pin, 2), do: 1
  def default_read_level(_pin, _mode), do: 0

  @doc """
  A machine ready to run a parsed module (`%{code:, const_pool:, max_stack:}`).

  Options: `:read_level` (fn pin, mode -> 0 | 1), `:max_handles` (default 8),
  `:max_events` (default 100,000).

  The event log is a simulator's convenience, not part of the VM: a real
  board keeps no history. It is capped so that a program which loops
  forever around a write cannot grow memory without bound. Past the cap,
  events are counted in `events_dropped` instead of recorded.
  """
  @spec new(map(), keyword()) :: t()
  def new(module, opts \\ []) do
    %__MODULE__{
      code: module.code,
      pool: module.const_pool,
      max_stack: module.max_stack,
      read_level: Keyword.get(opts, :read_level, &default_read_level/2),
      max_handles: Keyword.get(opts, :max_handles, 8),
      max_events: Keyword.get(opts, :max_events, 100_000)
    }
  end

  @doc """
  Run until the program halts, returns, faults, or `budget` more
  instructions have executed. The status afterwards is `:halted`,
  `:faulted` (see `fault`), or `:budget_exceeded` (the machine can be
  resumed by calling `run/2` again — that is a background run's next slice).
  """
  @spec run(t(), non_neg_integer()) :: t()
  def run(%__MODULE__{} = m, budget), do: loop(%{m | status: :running}, m.executed + budget)

  defp loop(%{status: :running} = m, limit) do
    cond do
      m.ip >= byte_size(m.code) -> %{m | status: :halted}
      m.executed >= limit -> %{m | status: :budget_exceeded}
      true -> m |> step() |> loop(limit)
    end
  end

  defp loop(m, _limit), do: m

  defp step(m) do
    case Op.decode(m.code, m.ip) do
      {:ok, op, next} ->
        case exec(op, %{m | executed: m.executed + 1}, next) do
          {:ok, m} -> m
          {:fault, reason, m} -> %{m | status: :faulted, fault: {reason, m.ip}}
        end

      {:error, _} ->
        %{m | status: :faulted, fault: {:invalid_bytecode, m.ip}}
    end
  end

  # -- control ------------------------------------------------------------

  defp exec(:halt, m, _next), do: {:ok, %{m | status: :halted}}
  defp exec(:nop, m, next), do: {:ok, %{m | ip: next}}

  defp exec(:return_top, m, _next) do
    with {:ok, v, m} <- pop(m), do: {:ok, %{m | status: :halted, returns: [v]}}
  end

  defp exec({:jump_s8, off}, m, next), do: jump(m, next + off)

  defp exec({kind, off}, m, next) when kind in [:jump_if_false_s8, :jump_if_true_s8] do
    with {:ok, {:bool, b}, m} <- pop_typed(m, :bool) do
      if b == (kind == :jump_if_true_s8), do: jump(m, next + off), else: {:ok, %{m | ip: next}}
    end
  end

  # -- stack ---------------------------------------------------------------

  defp exec(:push_false, m, next), do: push(m, {:bool, false}, next)
  defp exec(:push_true, m, next), do: push(m, {:bool, true}, next)
  defp exec({:push_u8, n}, m, next), do: push(m, {:u8, n}, next)
  defp exec({:push_u16, n}, m, next), do: push(m, {:u16, n}, next)
  defp exec({:push_u32, n}, m, next), do: push(m, {:u32, n}, next)
  defp exec({:push_i16, n}, m, next), do: push(m, {:i16, n}, next)

  defp exec({:push_bytes, offset, len}, m, next) do
    if len <= 32 and offset + len <= byte_size(m.pool),
      do: push(m, {:bytes, binary_part(m.pool, offset, len)}, next),
      else: {:fault, :invalid_bytecode, m}
  end

  defp exec(:dup, m, next) do
    with {:ok, v, m} <- pop(m), {:ok, m} <- push(m, v, next), do: push(m, v, next)
  end

  defp exec(:drop, m, next) do
    with {:ok, _v, m} <- pop(m), do: {:ok, %{m | ip: next}}
  end

  defp exec(:swap, m, next) do
    with {:ok, b, m} <- pop(m), {:ok, a, m} <- pop(m), {:ok, m} <- push(m, b, next) do
      push(m, a, next)
    end
  end

  defp exec(:over, m, next) do
    with {:ok, b, m} <- pop(m),
         {:ok, a, m} <- pop(m),
         {:ok, m} <- push(m, a, next),
         {:ok, m} <- push(m, b, next) do
      push(m, a, next)
    end
  end

  defp exec({:local_get, i}, m, next) when i < @max_locals,
    do: push(m, Map.get(m.locals, i, :unit), next)

  defp exec({:local_set, i}, m, next) when i < @max_locals do
    with {:ok, v, m} <- pop(m), do: {:ok, %{m | locals: Map.put(m.locals, i, v), ip: next}}
  end

  defp exec({kind, _}, m, _next) when kind in [:local_get, :local_set],
    do: {:fault, :invalid_bytecode, m}

  # -- unsigned integer operations ---------------------------------------

  defp exec(:nez_u32, m, next) do
    with {:ok, a, m} <- pop_int(m), do: push(m, {:bool, a != 0}, next)
  end

  defp exec(:bool_to_u32, m, next) do
    with {:ok, {:bool, b}, m} <- pop_typed(m, :bool),
         do: push(m, {:u32, if(b, do: 1, else: 0)}, next)
  end

  defp exec(op, m, next)
       when op in [:add_u32, :sub_u32, :mul_u32, :and_u32, :or_u32, :xor_u32, :shl_u32] or
              op in [:shr_u32, :eq_u32, :lt_u32] do
    with {:ok, b, m} <- pop_int(m), {:ok, a, m} <- pop_int(m), do: push(m, arith(op, a, b), next)
  end

  # -- capabilities --------------------------------------------------------

  defp exec({kind, id}, m, next) when kind in [:call_u8, :call_u16] do
    with {:ok, m} <- call(id, m), do: {:ok, %{m | ip: next}}
  end

  defp arith(:add_u32, a, b), do: {:u32, a + b &&& @mask32}
  defp arith(:sub_u32, a, b), do: {:u32, a - b &&& @mask32}
  defp arith(:mul_u32, a, b), do: {:u32, a * b &&& @mask32}
  defp arith(:and_u32, a, b), do: {:u32, a &&& b}
  defp arith(:or_u32, a, b), do: {:u32, a ||| b}
  defp arith(:xor_u32, a, b), do: {:u32, bxor(a, b)}
  defp arith(:shl_u32, a, b), do: {:u32, a <<< (b &&& 31) &&& @mask32}
  defp arith(:shr_u32, a, b), do: {:u32, a >>> (b &&& 31)}
  defp arith(:eq_u32, a, b), do: {:bool, a == b}
  defp arith(:lt_u32, a, b), do: {:bool, a < b}

  # gpio.open: (pin, mode) -> handle
  defp call(0x01, m) do
    with {:ok, mode, m} <- pop_mode(m),
         {:ok, pin, m} <- pop_u16(m),
         :ok <- free_slot(m),
         :ok <- pin_free(m, pin) do
      handle = m.next_handle

      m = %{
        m
        | handles: Map.put(m.handles, handle, %{pin: pin, mode: mode}),
          next_handle: handle + 1
      }

      push_value(record(m, {1, pin, mode}), {:handle, handle})
    end
  end

  # gpio.write: (handle, level) -> unit
  defp call(0x02, m) do
    with {:ok, {:bool, level}, m} <- pop_typed(m, :bool),
         {:ok, gpio, m} <- pop_handle(m) do
      {:ok, record(m, {2, gpio.pin, if(level, do: 1, else: 0)})}
    end
  end

  # gpio.read: (handle) -> bool
  defp call(0x03, m) do
    with {:ok, gpio, m} <- pop_handle(m) do
      level = m.read_level.(gpio.pin, gpio.mode)
      push_value(record(m, {3, gpio.pin, level}), {:bool, level == 1})
    end
  end

  # gpio.close: (handle) -> unit
  defp call(0x04, m) do
    with {:ok, {:handle, h}, m} <- pop_typed(m, :handle),
         {:ok, gpio} <- lookup(m, h) do
      {:ok, %{record(m, {4, gpio.pin, 0}) | handles: Map.delete(m.handles, h)}}
    end
  end

  # time.sleep_ms: (u16) -> unit. Virtual time: the clock advances, nobody waits.
  defp call(0x10, m) do
    with {:ok, ms, m} <- pop_u16(m) do
      {:ok, %{record(m, {5, 0, ms}) | elapsed_ms: m.elapsed_ms + ms}}
    end
  end

  # time.now_ms: () -> u32
  defp call(0x11, m), do: push_value(m, {:u32, m.elapsed_ms &&& @mask32})

  defp call(_id, m), do: {:fault, :unsupported_capability, m}

  # -- helpers -------------------------------------------------------------

  defp record(%{event_count: n, max_events: max} = m, _event) when n >= max,
    do: %{m | events_dropped: m.events_dropped + 1}

  defp record(m, event), do: %{m | events: [event | m.events], event_count: m.event_count + 1}

  defp jump(m, target) do
    if target >= 0 and target <= byte_size(m.code),
      do: {:ok, %{m | ip: target}},
      else: {:fault, :invalid_bytecode, m}
  end

  defp push(m, value, next) do
    with {:ok, m} <- push_value(m, value), do: {:ok, %{m | ip: next}}
  end

  defp push_value(m, value) do
    if length(m.stack) >= m.max_stack,
      do: {:fault, :stack_overflow, m},
      else: {:ok, %{m | stack: [value | m.stack]}}
  end

  defp pop(%{stack: [v | rest]} = m), do: {:ok, v, %{m | stack: rest}}
  defp pop(m), do: {:fault, :stack_underflow, m}

  defp pop_typed(m, type) do
    case pop(m) do
      {:ok, {^type, _} = v, m} -> {:ok, v, m}
      {:ok, _other, m} -> {:fault, :type_mismatch, m}
      fault -> fault
    end
  end

  # Integer operands: u8, u16 and u32, zero-extended (BVM02).
  defp pop_int(m) do
    case pop(m) do
      {:ok, {t, n}, m} when t in [:u8, :u16, :u32] -> {:ok, n, m}
      {:ok, _other, m} -> {:fault, :type_mismatch, m}
      fault -> fault
    end
  end

  defp pop_u16(m) do
    case pop(m) do
      {:ok, {t, n}, m} when t in [:u8, :u16] -> {:ok, n, m}
      {:ok, _other, m} -> {:fault, :type_mismatch, m}
      fault -> fault
    end
  end

  defp pop_mode(m) do
    case pop(m) do
      {:ok, {:u8, mode}, m} when mode in 0..3 -> {:ok, mode, m}
      {:ok, _other, m} -> {:fault, :type_mismatch, m}
      fault -> fault
    end
  end

  defp pop_handle(m) do
    with {:ok, {:handle, h}, m} <- pop_typed(m, :handle),
         {:ok, gpio} <- lookup(m, h),
         do: {:ok, gpio, m}
  end

  defp lookup(m, h) do
    case Map.fetch(m.handles, h) do
      {:ok, gpio} -> {:ok, gpio}
      :error -> {:fault, :handle_not_found, m}
    end
  end

  defp free_slot(m) do
    if map_size(m.handles) < m.max_handles, do: :ok, else: {:fault, :resource_busy, m}
  end

  defp pin_free(m, pin) do
    if Enum.any?(m.handles, fn {_h, g} -> g.pin == pin end),
      do: {:fault, :resource_busy, m},
      else: :ok
  end

  @doc "Recorded effects, oldest first."
  @spec events(t()) :: [{1..5, non_neg_integer(), non_neg_integer()}]
  def events(%__MODULE__{events: events}), do: Enum.reverse(events)

  @doc """
  Run a module binary to completion in one call: parse, then execute with
  `budget` instructions (default 1,000,000). Does *not* validate — pair it
  with `Validator` when the input is untrusted, as the endpoint does.
  """
  @spec execute(binary(), keyword()) :: {:ok, t()} | {:error, term()}
  def execute(module_binary, opts \\ []) do
    with {:ok, module} <- CodingAdventures.BoardVm.Bvm1.parse(module_binary) do
      {:ok, module |> new(opts) |> run(Keyword.get(opts, :budget, 1_000_000))}
    end
  end
end
