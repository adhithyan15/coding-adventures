defmodule CodingAdventures.BoardVm do
  @moduledoc """
  A Board VM SDK for the BEAM: idiomatic Elixir and Erlang over the one
  Board VM.

  Board VM is a small bytecode VM for microcontrollers (ESP32, Arduino Uno
  R4 WiFi, Raspberry Pi Pico). A host builds a program as BVM1 bytecode and
  sends it over a link using the BVM01 protocol; the board validates and
  runs it. Board VM has one implementation, in Rust, and this package
  reaches it through a native extension built on the repository's own
  `erl-nif-bridge`: Rust owns every byte (bytecode, validation, framing)
  and the virtual board *is* the firmware's VM. Elixir owns what the BEAM
  is good at:

  | Layer                  | Module                                     | Bytes by |
  |------------------------|--------------------------------------------|----------|
  | DSL (compile time)     | `CodingAdventures.BoardVm.Dsl`             | Rust     |
  | Assembler (data)       | `CodingAdventures.BoardVm.Asm`             | Rust     |
  | Capability names       | `Capability`, `Target`                     | —        |
  | Session rules          | `Session`                                  | Rust     |
  | Stream splitting       | `StreamDecoder`                            | —        |
  | Links                  | `Transport` (`Transport.Tcp`, `Transport.Fake`) | —   |
  | Supervised board       | `Board`, `BoardSupervisor`                 | —        |
  | Virtual board          | `Sim`                                      | Rust VM  |
  | BVM20 workloads        | `Workloads`                                | Rust     |
  | Native extension       | `Native`                                   | Rust     |

  Erlang reaches every runtime function by its full module atom, e.g.
  `'Elixir.CodingAdventures.BoardVm.Asm':assemble/2`.
  """

  alias CodingAdventures.BoardVm.{Session, Sim}

  @doc """
  Run a module on a virtual board (the Rust device and VM a real board runs,
  with recorded pins): a quick way to see what a program does before a
  board is attached. The module is uploaded and run over real BVM01 frames.
  Returns

  * `status`: `:halted`, `:budget_exceeded`, … from the `RUN_REPORT`, or
    `:faulted` when the board answered with an error;
  * `returns`: the returned value, as `[u32: 42]` (empty if none);
  * `events`: what the program did to the board, oldest first, as
    `{:gpio_open, pin, mode}`, `{:gpio_write, pin, high?}`,
    `{:gpio_read, pin, high?}`, `{:gpio_close, pin}` and `{:sleep_ms, ms}`;
  * `trace`: the same events as the numeric `{kind, pin, arg}` triples the
    Rust VM's `.vmtrace` files use (1 open … 5 sleep);
  * `executed`: instructions run, as the board reports it;
  * `fault`: the board's error (`%{code:, reason:, …}`) when `status` is
    `:faulted`, else `nil`.

  Options: `:budget` (default 1,000,000 instructions) and `:inputs`
  (`%{pin => high?}`, the levels a `gpio_read` sees). The board is the
  default `:esp32` profile; a pin nobody holds reads as its pull says, and
  as noise with no pull.

      iex> run = CodingAdventures.BoardVm.simulate(CodingAdventures.BoardVm.Workloads.pulse())
      iex> Enum.take(run.events, 3)
      [{:gpio_open, 2, :output}, {:gpio_write, 2, true}, {:sleep_ms, 100}]

  Raises `ArgumentError` if `module` is not a binary, or if the virtual
  board refuses to load it (not a BVM1 module, too large, or invalid).
  """
  @spec simulate(binary(), keyword()) :: map()
  def simulate(module, opts \\ [])

  def simulate(module, _opts) when not is_binary(module),
    do: raise(ArgumentError, "not a BVM1 module: expected a binary, got #{inspect(module)}")

  def simulate(module, opts) do
    case Sim.run(module, opts) do
      {:ok, %{fault: fault, events: events}} ->
        result(:faulted, [], events, 0, Map.put(fault, :reason, Session.error_reason(fault.code)))

      {:ok, report} ->
        result(report.status, report.returns, report.events, report.instructions_executed, nil)

      {:error, reason} ->
        raise ArgumentError, "not a BVM1 module the board would load: #{inspect(reason)}"
    end
  end

  defp result(status, returns, events, executed, fault) do
    %{
      status: status,
      returns: returns,
      events: events,
      trace: Sim.trace(events),
      executed: executed,
      fault: fault
    }
  end
end
