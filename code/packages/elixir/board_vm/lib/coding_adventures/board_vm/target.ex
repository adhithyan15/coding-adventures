defmodule CodingAdventures.BoardVm.Target do
  @moduledoc """
  Compile-time promises about a board: which capabilities a program may
  call, and how deep its stack may grow.

  At runtime the board's own `CAPS_REPORT` is the authority, and `Board`
  checks programs against it. A *target* is what the DSL checks against at
  compile time, so that `adc_read/1` in a program meant for a board without
  an ADC fails in the editor, not on the bench.

  | Profile        | Capabilities                 | Stack |
  |----------------|------------------------------|------:|
  | `:esp32`       | GPIO, time                   | 32 |
  | `:pico`        | GPIO, time                   | 32 |
  | `:uno_r4_wifi` | GPIO, time                   | 16 |
  | `:blink_mvp`   | GPIO, time                   | 32 |
  | `:any`         | every capability with a DSL call | 255 |

  The three board profiles match what the BVM20 benchmark firmware
  advertises (the Rust `CapabilitySet::blink_mvp`) and each runtime's stack
  bound (`ESP32_VM_MAX_STACK_VALUES = 32`, `PICO_VM_MAX_STACK_VALUES = 32`,
  `UNO_R4_VM_MAX_STACK_VALUES = 16`). A custom target is a keyword list:

      target: [capabilities: [:gpio_digital, :time, :adc], max_stack: 16]

  where capabilities are family atoms, dotted names (`"adc.read"`) or ids.
  """

  alias CodingAdventures.BoardVm.Capability

  @gpio_time [:gpio_digital, :time]

  @doc """
  Resolve a profile atom or keyword list to
  `%{name:, capabilities: MapSet, max_stack:}`. Raises `ArgumentError` for
  an unknown profile.
  """
  @spec resolve(atom() | keyword()) :: %{
          name: term(),
          capabilities: MapSet.t(),
          max_stack: pos_integer()
        }
  def resolve(:esp32), do: profile(:esp32, @gpio_time, 32)
  def resolve(:pico), do: profile(:pico, @gpio_time, 32)
  def resolve(:uno_r4_wifi), do: profile(:uno_r4_wifi, @gpio_time, 16)
  def resolve(:blink_mvp), do: profile(:blink_mvp, @gpio_time, 32)

  def resolve(:any) do
    ids = Capability.all() |> Enum.filter(& &1.args) |> MapSet.new(& &1.id)
    %{name: :any, capabilities: ids, max_stack: 255}
  end

  def resolve(opts) when is_list(opts) do
    caps = opts |> Keyword.get(:capabilities, []) |> Enum.flat_map(&expand/1) |> MapSet.new()

    %{
      name: Keyword.get(opts, :name, :custom),
      capabilities: caps,
      max_stack: Keyword.get(opts, :max_stack, 32)
    }
  end

  def resolve(other), do: raise(ArgumentError, "unknown Board VM target #{inspect(other)}")

  defp profile(name, families, max_stack),
    do: %{name: name, capabilities: Capability.ids_for_families(families), max_stack: max_stack}

  defp expand(id) when is_integer(id), do: [id]

  defp expand(name) when is_binary(name) do
    case Capability.id(name) do
      nil -> raise ArgumentError, "unknown capability #{inspect(name)}"
      id -> [id]
    end
  end

  defp expand(family) when is_atom(family),
    do: family |> List.wrap() |> Capability.ids_for_families() |> MapSet.to_list()
end
