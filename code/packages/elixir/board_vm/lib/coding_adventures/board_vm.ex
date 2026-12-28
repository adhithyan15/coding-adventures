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
  Run a module on the virtual board's interpreter and return
  `%{status:, returns:, events:, executed:}` — a quick way to see what a
  program does before a board is attached.

      iex> CodingAdventures.BoardVm.simulate(CodingAdventures.BoardVm.Workloads.pulse()).status
      :halted
  """
  @spec simulate(binary(), keyword()) :: map()
  def simulate(module, opts \\ []) do
    {:ok, m} = Machine.execute(module, opts)

    %{
      status: m.status,
      returns: m.returns,
      events: Machine.events(m),
      executed: m.executed,
      fault: m.fault
    }
  end
end
