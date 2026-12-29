defmodule CodingAdventures.BoardVm.Capability do
  @moduledoc """
  The portable capability table from BVM02: what a `CALL_U8 id` means.

  Board VM bytecode never touches registers. It reaches hardware by calling
  a *capability* by number, the way a program reaches the kernel through a
  system-call number:

      PUSH_U8 2        # pin
      PUSH_U8 1        # mode: output
      CALL_U8 0x01     # gpio.open  -> handle

  Every capability has a fixed stack contract: how many values it pops (its
  arguments, pushed left to right, so the *last* argument is on top) and
  whether it pushes a result. Those numbers belong to Rust: the validator and
  `Asm.stack_effect/1` read them from `board_vm_ir::stack_effect`, and a test
  requires every signature here to agree with them. What this table adds is
  what Rust does not know: the DSL's names and the argument *types*, so the
  DSL can refuse a boolean where a pin number belongs.

  ## Argument kinds

  The runtime is a little more permissive than a strict type system: a
  `u16` parameter also accepts a `u8` value, and a `u32` parameter accepts
  any unsigned integer. The kinds below capture that:

  | Kind      | Accepts at runtime   | A literal is pushed as      |
  |-----------|----------------------|-----------------------------|
  | `:pin`    | `u8`, `u16`          | the smallest width that fits |
  | `:u16`    | `u8`, `u16`          | `u16` (as the Rust SDKs do)  |
  | `:u8`     | `u8`                 | `u8`                         |
  | `:u32`    | `u8`, `u16`, `u32`   | `u32`                        |
  | `:mode`   | `u8` 0..3            | `u8`                         |
  | `:bool`   | `bool`               | `PUSH_TRUE` / `PUSH_FALSE`   |
  | `:handle` | `handle`             | (never a literal)            |
  | `:bytes`  | `bytes` (≤ 32)       | `PUSH_BYTES` from the pool   |

  The distinction between `:pin` and `:u16` is not cosmetic. BVM20's Rust
  workloads push a pin with `PUSH_U8 2` but a delay with `PUSH_U16 100`;
  matching those bytes exactly is how this SDK proves it speaks the same
  language as the Rust assembler.

  ## Families

  A board advertises capabilities individually in its `CAPS_REPORT`, but the
  Rust IR groups them into families (`gpio_digital`, `time`, ...) for its
  `CapabilitySet`. `ids_for_families/1` reproduces those groups so a target
  profile can be written as "GPIO and time" instead of six numbers.
  """

  # {id, name, family, args | nil, returns | nil}
  #
  # `args` is nil for the network capabilities: BVM02 does not yet give their
  # argument types, so the DSL does not expose them. They are listed so a
  # target or a board's CAPS_REPORT can name them.
  @table [
    {0x01, "gpio.open", :gpio_digital, [:pin, :mode], :handle},
    {0x02, "gpio.write", :gpio_digital, [:handle, :bool], :unit},
    {0x03, "gpio.read", :gpio_digital, [:handle], :bool},
    {0x04, "gpio.close", :gpio_digital, [:handle], :unit},
    {0x10, "time.sleep_ms", :time, [:u16], :unit},
    {0x11, "time.now_ms", :time, [], :u32},
    {0x20, "pwm.write", :pwm, [:pin, :u16], :unit},
    {0x21, "adc.read", :adc, [:pin], :u16},
    {0x22, "dac.write_u12", :dac, [:pin, :u16], :unit},
    {0x23, "i2c.open", :i2c, [:pin], :handle},
    {0x24, "i2c.write_u8", :i2c, [:handle, :pin, :u8], :unit},
    {0x25, "i2c.read_u8", :i2c, [:handle, :pin], :u8},
    {0x26, "i2c.write", :i2c, [:handle, :pin, :bytes], :unit},
    {0x27, "i2c.read", :i2c, [:handle, :pin, :u8], :bytes},
    {0x28, "i2c.transfer", :i2c, [:handle, :pin, :bytes, :u8], :bytes},
    {0x29, "spi.open", :spi, [:pin], :handle},
    {0x2A, "spi.transfer", :spi, [:handle, :pin, :bytes, :u8], :bytes},
    {0x2B, "uart.open", :uart, [:pin], :handle},
    {0x2C, "uart.write", :uart, [:handle, :u8], :unit},
    {0x2D, "uart.read", :uart, [:handle], :u8},
    {0x30, "led_matrix.frame", :led_matrix, [:u32, :u32, :u32], :unit},
    {0x31, "can.open", :can, [:pin], :handle},
    {0x32, "can.write", :can, [:handle, :u8], :unit},
    {0x33, "can.read", :can, [:handle], :u8},
    {0x34, "rtc.now", :rtc, [], :u32},
    {0x35, "rtc.set", :rtc, [:u32], :unit},
    {0x36, "watchdog.configure", :watchdog, [:u32], :unit},
    {0x37, "watchdog.kick", :watchdog, [], :unit},
    {0x38, "storage.write", :storage, [:pin, :u16, :bytes], :unit},
    {0x39, "storage.read", :storage, [:pin, :u16, :u8], :bytes},
    {0x51, "storage.size", :storage, [:pin], :u32},
    {0x3A, "network.tcp_open", :network_tcp, nil, nil},
    {0x3B, "network.tcp_write", :network_tcp, nil, nil},
    {0x3C, "network.tcp_read", :network_tcp, nil, nil},
    {0x3D, "network.tcp_close", :network_tcp, nil, nil},
    {0x3E, "network.udp_open", :network_udp, nil, nil},
    {0x3F, "network.udp_write", :network_udp, nil, nil},
    {0x40, "network.udp_read", :network_udp, nil, nil},
    {0x41, "network.udp_close", :network_udp, nil, nil},
    {0x42, "network.wifi_associate", :network_wifi, nil, nil},
    {0x43, "network.wifi_disconnect", :network_wifi, nil, nil},
    {0x44, "network.wifi_status", :network_wifi, nil, nil},
    {0x45, "network.dns_resolve", :network_dns, nil, nil},
    {0x46, "network.tcp_connected", :network_tcp, nil, nil},
    {0x47, "network.udp_available", :network_udp, nil, nil},
    {0x48, "network.dns_set_server", :network_dns, nil, nil},
    {0x49, "network.tcp_available", :network_tcp, nil, nil},
    {0x4A, "network.dns_query", :network_dns, nil, nil},
    {0x4B, "network.dns_response_ipv4", :network_dns, nil, nil},
    {0x4C, "network.udp_write_bytes", :network_udp, nil, nil},
    {0x4D, "network.udp_read_bytes", :network_udp, nil, nil},
    {0x4E, "network.dns_exchange_udp", :network_dns_udp, nil, nil},
    {0x4F, "network.dns_exchange_udp_retry", :network_dns_udp, nil, nil},
    {0x50, "network.dns_exchange_udp_fallback", :network_dns_udp, nil, nil}
  ]

  @entries Map.new(@table, fn {id, name, family, args, returns} ->
             {id, %{id: id, name: name, family: family, args: args, returns: returns}}
           end)

  @by_name Map.new(@entries, fn {id, entry} -> {entry.name, id} end)

  @families [
    :gpio_digital,
    :time,
    :pwm,
    :adc,
    :dac,
    :i2c,
    :spi,
    :uart,
    :led_matrix,
    :can,
    :rtc,
    :watchdog,
    :storage,
    :network_tcp,
    :network_udp,
    :network_wifi,
    :network_dns
  ]

  @doc "Every capability entry, as maps sorted by id."
  @spec all() :: [map()]
  def all, do: @entries |> Map.values() |> Enum.sort_by(& &1.id)

  @doc "The entry for a capability id, or `nil` for an unknown id."
  @spec fetch(non_neg_integer()) :: map() | nil
  def fetch(id), do: Map.get(@entries, id)

  @doc "The id for a dotted name such as `\"gpio.open\"`, or `nil`."
  @spec id(String.t()) :: non_neg_integer() | nil
  def id(name) when is_binary(name), do: Map.get(@by_name, name)

  @doc "The family names a capability set can be built from."
  @spec families() :: [atom()]
  def families, do: @families

  @doc """
  The capability ids that the given families enable, as a `MapSet`.

  The DNS exchange calls need *both* `:network_dns` and `:network_udp`,
  as in the Rust `CapabilitySet::supports`.

      iex> CodingAdventures.BoardVm.Capability.ids_for_families([:gpio_digital, :time])
      ...> |> Enum.sort()
      [1, 2, 3, 4, 16, 17]
  """
  @spec ids_for_families([atom()]) :: MapSet.t()
  def ids_for_families(families) when is_list(families) do
    enabled = MapSet.new(families)

    Enum.each(enabled, fn family ->
      unless family in @families do
        raise ArgumentError, "unknown capability family #{inspect(family)}"
      end
    end)

    @entries
    |> Map.values()
    |> Enum.filter(fn
      %{family: :network_dns_udp} ->
        MapSet.member?(enabled, :network_dns) and MapSet.member?(enabled, :network_udp)

      %{family: family} ->
        MapSet.member?(enabled, family)
    end)
    |> MapSet.new(& &1.id)
  end

  @doc """
  The bytecode-callable capability ids in a decoded `CAPS_REPORT`.

  A descriptor counts only when Rust decoded its `bytecode_callable` flag
  as set: BVM01 reports protocol features (`0x7001` program.ram_exec, ...)
  in the same list, and those are not things a program may `CALL`.
  """
  @spec callable_ids([map()]) :: MapSet.t()
  def callable_ids(descriptors) do
    descriptors
    |> Enum.filter(& &1.bytecode_callable)
    |> MapSet.new(& &1.id)
  end

  @doc """
  The DSL function name for a capability: `"gpio.open"` → `:gpio_open`,
  `"time.sleep_ms"` → `:sleep_ms`, `"time.now_ms"` → `:now_ms`.
  Network capabilities have no DSL name (`nil`).
  """
  #
  # The names are computed once, at compile time, from the table above, so
  # this never creates an atom at run time: a capability name a board
  # reports (peer data) that the table does not know gets `nil`, and cannot
  # grow the atom table.
  @dsl_names Map.new(@table, fn
               {_id, name, _family, nil, _returns} ->
                 {name, nil}

               {_id, "time." <> rest, _family, _args, _returns} ->
                 {"time." <> rest, String.to_atom(rest)}

               {_id, name, _family, _args, _returns} ->
                 {name, name |> String.replace(".", "_") |> String.to_atom()}
             end)

  @spec dsl_name(map()) :: atom() | nil
  def dsl_name(%{args: nil}), do: nil
  def dsl_name(%{name: name}) when is_binary(name), do: Map.get(@dsl_names, name)
  def dsl_name(_), do: nil
end
