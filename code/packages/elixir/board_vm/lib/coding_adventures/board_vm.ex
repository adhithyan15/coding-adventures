defmodule CodingAdventures.BoardVm do
  @moduledoc """
  A Board VM SDK for the BEAM — in pure Elixir/Erlang.

  Board VM is a small bytecode VM for microcontrollers (ESP32, Arduino Uno
  R4 WiFi, Raspberry Pi Pico). A host builds a program as BVM1 bytecode and
  sends it over a link using the BVM01 protocol; the board validates and
  runs it. This package implements the host side with no native code, to
  show that *any* language that can build bytes and open a socket can drive
  hardware through Board VM:

  | Layer                  | Module                                     |
  |------------------------|--------------------------------------------|
  | DSL (compile time)     | `CodingAdventures.BoardVm.Dsl`             |
  | Assembler (data)       | `CodingAdventures.BoardVm.Asm`             |
  | Bytecode               | `Op`, `Bvm1`, `Validator`, `Capability`, `Target` |
  | Wire protocol          | `Frame`, `Payload`, `Cobs`, `Crc`, `Uleb128`, `StreamDecoder` |
  | Session rules          | `Session`                                  |
  | Links                  | `Transport` (`Transport.Tcp`, `Transport.Fake`) |
  | Supervised board       | `Board`, `BoardSupervisor`                 |
  | Virtual board          | `Sim`, `Sim.Machine`                       |
  | BVM20 workloads        | `Workloads`                                |

  Erlang reaches every runtime function by its full module atom, e.g.
  `'Elixir.CodingAdventures.BoardVm.Asm':assemble/2`.
  """

  alias CodingAdventures.BoardVm.Sim.Machine

  @doc """
  Run a module on the virtual board's interpreter: a quick way to see what a
  program does before a board is attached. Returns

  * `status` — `:halted`, `:faulted` or `:budget_exceeded`;
  * `returns` — the returned value, as `[u32: 42]` (empty if none);
  * `events` — what the program did to the board, oldest first, as
    `{:gpio_open, pin, mode}`, `{:gpio_write, pin, high?}`,
    `{:gpio_read, pin, high?}`, `{:gpio_close, pin}` and `{:sleep_ms, ms}`;
  * `trace` — the same events as the numeric `{kind, pin, arg}` triples the
    Rust VM's `.vmtrace` files use (1 open … 5 sleep);
  * `executed` — instructions run, including the last one;
  * `fault` — `{reason, ip}` when `status` is `:faulted`, else `nil`.

  Options: `:budget` (default 1,000,000 instructions) and `:read_level`
  (`fn pin, mode -> 0 | 1 end`, the level a `gpio_read` sees).

      iex> run = CodingAdventures.BoardVm.simulate(CodingAdventures.BoardVm.Workloads.pulse())
      iex> Enum.take(run.events, 3)
      [{:gpio_open, 2, :output}, {:gpio_write, 2, true}, {:sleep_ms, 100}]

  Raises `ArgumentError` if `module` is not a BVM1 module.
  """
  @spec simulate(binary(), keyword()) :: map()
  def simulate(module, opts \\ [])

  def simulate(module, _opts) when not is_binary(module),
    do: raise(ArgumentError, "not a BVM1 module: expected a binary, got #{inspect(module)}")

  def simulate(module, opts) do
    case Machine.execute(module, opts) do
      {:ok, m} ->
        trace = Machine.events(m)

        %{
          status: m.status,
          returns: m.returns,
          events: Enum.map(trace, &event/1),
          trace: trace,
          executed: m.executed,
          fault: m.fault
        }

      {:error, reason} ->
        raise ArgumentError, "not a BVM1 module: #{inspect(reason)}"
    end
  end

  @modes %{0 => :input, 1 => :output, 2 => :input_pullup, 3 => :input_pulldown}

  defp event({1, pin, mode}), do: {:gpio_open, pin, Map.fetch!(@modes, mode)}
  defp event({2, pin, level}), do: {:gpio_write, pin, level == 1}
  defp event({3, pin, level}), do: {:gpio_read, pin, level == 1}
  defp event({4, pin, _}), do: {:gpio_close, pin}
  defp event({5, _, ms}), do: {:sleep_ms, ms}
end
