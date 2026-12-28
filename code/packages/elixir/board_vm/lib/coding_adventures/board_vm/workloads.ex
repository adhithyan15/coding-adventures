defmodule CodingAdventures.BoardVm.Workloads do
  @moduledoc """
  The BVM20 benchmark workloads, written in the DSL.

  BVM20 compares a live Board VM against firmware ejected from the same
  module, on three boards. Its workloads are written once in Rust with the
  label assembler (`code/fixtures/board-vm/esp32-bench/host/src/workloads.rs`).
  Here they are written again in a language with no hardware pedigree, and
  the test suite checks that the result is **the same bytes** — not merely a
  program that behaves alike, but the identical module the Rust side
  uploads, embeds and ejects.

  Pins follow BVM20: GPIO2 is an output (the ESP32 DevKit's LED); GPIO4 is an
  input with its pull-up enabled and nothing attached, so it reads 1.

  | Workload | Shape                                                   |
  |----------|---------------------------------------------------------|
  | `mix`    | 256 rounds: read GPIO4, mix a 32-bit state (LCG + xorshift), write its top bit to GPIO2; return the state |
  | `toggle` | 500 alternating writes to GPIO2, no delays              |
  | `pulse`  | five HIGH/LOW pulses: 100 ms high, 200 ms low           |
  | `edit(k)`| `toggle` with count `10 + 2k` (the iteration-latency edits) |

  `mix` declares `max_stack: 4`: the Rust workload declares 4 although the
  program's deepest point is 3, and matching the bytes means matching that
  header byte too. Without the option the DSL would declare 3 — a module
  that differs in one header byte and behaves identically.
  """

  use CodingAdventures.BoardVm.Dsl, target: :esp32

  @led 2
  @input 4

  # Knuth's MMIX LCG multiplier and increment, then an xorshift.
  @mix_seed 0x1234_5678
  @mix_mul 1_664_525
  @mix_add 1_013_904_223
  @mix_shift 13
  @mix_iterations 256

  @toggle_writes 500

  @pulses 5
  @pulse_high_ms 100
  @pulse_low_ms 200

  program :mix, max_stack: 4 do
    led = gpio_open(@led, :output)
    input = gpio_open(@input, :input_pullup)
    state = @mix_seed

    for _ <- 1..@mix_iterations do
      state = state * @mix_mul + @mix_add + to_u32(gpio_read(input))
      state = bxor(state, state >>> @mix_shift)
      gpio_write(led, state >>> 31 != 0)
    end

    gpio_write(led, false)
    gpio_close(led)
    gpio_close(input)
    return state
  end

  program :toggle do
    led = gpio_open(@led, :output)

    for n <- @toggle_writes..1//-1 do
      gpio_write(led, (n &&& 1) == 0)
    end

    gpio_close(led)
  end

  program :pulse do
    led = gpio_open(@led, :output)

    for _ <- 1..@pulses do
      gpio_write(led, true)
      sleep_ms(@pulse_high_ms)
      gpio_write(led, false)
      sleep_ms(@pulse_low_ms)
    end

    gpio_close(led)
  end

  @doc """
  `toggle` with `count` writes, lowered at run time (the count is data).
  Raises `ArgumentError` unless `count` is in `1..65535`.
  """
  @spec toggle_n(pos_integer()) :: binary()
  def toggle_n(count) when is_integer(count) and count in 1..0xFFFF do
    body =
      quote do
        led = gpio_open(2, :output)

        for n <- u16(unquote(count))..1//-1 do
          gpio_write(led, (n &&& 1) == 0)
        end

        gpio_close(led)
      end

    CodingAdventures.BoardVm.Dsl.compile_ast(body, :esp32)
  end

  def toggle_n(count),
    do: raise(ArgumentError, "toggle count must be 1..65535, got #{inspect(count)}")

  @doc "The iteration-latency program for edit number `k`: `toggle_n(10 + 2k)`."
  @spec edit(non_neg_integer()) :: binary()
  def edit(k) when is_integer(k) and k >= 0, do: toggle_n(10 + 2 * k)

  @doc "A workload by BVM20 name (`\"mix\"`, `\"toggle\"`, `\"pulse\"`, `\"edit7\"`)."
  @spec by_name(String.t()) :: {:ok, binary()} | :error
  def by_name("mix"), do: {:ok, mix()}
  def by_name("toggle"), do: {:ok, toggle()}
  def by_name("pulse"), do: {:ok, pulse()}

  def by_name("edit" <> k) do
    case Integer.parse(k) do
      {n, ""} when n >= 0 and n <= 32_000 -> {:ok, edit(n)}
      _ -> :error
    end
  end

  def by_name(_), do: :error
end
