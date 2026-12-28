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
  whether it pushes a result. The validator needs those numbers to prove a
  program cannot underflow the stack; the DSL needs the argument *types* to
  refuse a boolean where a pin number belongs.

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

  import Bitwise

  # {id, name, family, args | nil, returns, pops, pushes}
  #
  # `args` is nil for the network capabilities: the Rust IR knows their stack
  # effects, so the validator must too, but BVM02 does not yet give their
  # argument types, so the DSL does not expose them.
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
    {0x3A, "network.tcp_open", :network_tcp, nil, {3, 1}},
    {0x3B, "network.tcp_write", :network_tcp, nil, {2, 0}},
    {0x3C, "network.tcp_read", :network_tcp, nil, {1, 1}},
    {0x3D, "network.tcp_close", :network_tcp, nil, {1, 0}},
    {0x3E, "network.udp_open", :network_udp, nil, {3, 1}},
    {0x3F, "network.udp_write", :network_udp, nil, {2, 0}},
    {0x40, "network.udp_read", :network_udp, nil, {1, 1}},
    {0x41, "network.udp_close", :network_udp, nil, {1, 0}},
    {0x42, "network.wifi_associate", :network_wifi, nil, {3, 1}},
    {0x43, "network.wifi_disconnect", :network_wifi, nil, {1, 0}},
    {0x44, "network.wifi_status", :network_wifi, nil, {1, 1}},
    {0x45, "network.dns_resolve", :network_dns, nil, {2, 1}},
    {0x46, "network.tcp_connected", :network_tcp, nil, {1, 1}},
    {0x47, "network.udp_available", :network_udp, nil, {1, 1}},
    {0x48, "network.dns_set_server", :network_dns, nil, {2, 0}},
    {0x49, "network.tcp_available", :network_tcp, nil, {1, 1}},
    {0x4A, "network.dns_query", :network_dns, nil, {2, 1}},
    {0x4B, "network.dns_response_ipv4", :network_dns, nil, {2, 1}},
    {0x4C, "network.udp_write_bytes", :network_udp, nil, {2, 0}},
    {0x4D, "network.udp_read_bytes", :network_udp, nil, {2, 1}},
    {0x4E, "network.dns_exchange_udp", :network_dns_udp, nil, {5, 1}},
    {0x4F, "network.dns_exchange_udp_retry", :network_dns_udp, nil, {7, 1}},
    {0x50, "network.dns_exchange_udp_fallback", :network_dns_udp, nil, {8, 1}}
  ]

  @entries Map.new(@table, fn
             {id, name, family, nil, {pops, pushes}} ->
               {id,
                %{
                  id: id,
                  name: name,
                  family: family,
                  args: nil,
                  returns: nil,
                  pops: pops,
                  pushes: pushes
                }}

             {id, name, family, args, returns} ->
               {id,
                %{
                  id: id,
                  name: name,
                  family: family,
                  args: args,
                  returns: returns,
                  pops: length(args),
                  pushes: if(returns == :unit, do: 0, else: 1)
                }}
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

  # BVM01 capability-descriptor flag bits.
  @flag_bytecode_callable 0x0001

  @doc "Every capability entry, as maps sorted by id."
  @spec all() :: [map()]
  def all, do: @entries |> Map.values() |> Enum.sort_by(& &1.id)

  @doc "The entry for a capability id, or `nil` for an unknown id."
  @spec fetch(non_neg_integer()) :: map() | nil
  def fetch(id), do: Map.get(@entries, id)

  @doc "The id for a dotted name such as `\"gpio.open\"`, or `nil`."
  @spec id(String.t()) :: non_neg_integer() | nil
  def id(name) when is_binary(name), do: Map.get(@by_name, name)

  @doc """
  `{pops, pushes}` for a capability call, exactly as the Rust IR's
  `stack_effect`. An unknown id is `{0, 0}`: the validator rejects it as
  unsupported before its stack effect could matter.
  """
  @spec stack_effect(non_neg_integer()) :: {non_neg_integer(), non_neg_integer()}
  def stack_effect(id) do
    case fetch(id) do
      nil -> {0, 0}
      entry -> {entry.pops, entry.pushes}
    end
  end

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

  A descriptor counts only when its `bytecode_callable` flag is set: BVM01
  reports protocol features (`0x7001` program.ram_exec, ...) in the same
  list, and those are not things a program may `CALL`.
  """
  @spec callable_ids([map()]) :: MapSet.t()
  def callable_ids(descriptors) do
    descriptors
    |> Enum.filter(&((&1.flags &&& @flag_bytecode_callable) != 0))
    |> MapSet.new(& &1.id)
  end

  @doc """
  The DSL function name for a capability: `"gpio.open"` → `:gpio_open`,
  `"time.sleep_ms"` → `:sleep_ms`, `"time.now_ms"` → `:now_ms`.
  Network capabilities have no DSL name (`nil`).
  """
  @spec dsl_name(map()) :: atom() | nil
  def dsl_name(%{args: nil}), do: nil
  def dsl_name(%{name: "time." <> rest}), do: String.to_atom(rest)
  def dsl_name(%{name: name}), do: name |> String.replace(".", "_") |> String.to_atom()
end
