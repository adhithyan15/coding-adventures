defmodule CodingAdventures.BoardVm.WorkloadsTest do
  # The BVM20 workloads, written in the DSL, against three independent
  # references:
  #
  #   1. bytes   — the modules the Rust `board-vm-asm` assembled
  #                (test/fixtures/bvm20/golden.tsv);
  #   2. traces  — what the Rust VM did when it ran them: every HAL event,
  #                the returned value and the instruction count (*.vmtrace);
  #   3. oracle  — a few lines of plain Elixir that compute the same effects
  #                with no bytecode at all, so a bug shared by the Rust VM and
  #                this interpreter would still show.
  use ExUnit.Case, async: true

  doctest CodingAdventures.BoardVm

  alias CodingAdventures.BoardVm
  alias CodingAdventures.BoardVm.{Bvm1, Validator, Capability, Workloads}
  import CodingAdventures.BoardVm.Test.Fixtures

  import Bitwise

  @golden golden_modules()

  describe "byte identity with board-vm-asm" do
    test "mix, toggle and pulse" do
      assert Workloads.mix() == @golden["mix"]
      assert Workloads.toggle() == @golden["toggle"]
      assert Workloads.pulse() == @golden["pulse"]
    end

    test "the edit-loop variants built at run time" do
      for k <- [0, 1, 7], do: assert(Workloads.edit(k) == @golden["edit#{k}"])
    end

    test "the golden set is exactly what the fixture lists" do
      assert @golden |> Map.keys() |> Enum.sort() ==
               ~w(edit0 edit1 edit7 mix pulse toggle)
    end

    test "by_name/1 resolves every golden name and nothing else" do
      for {name, bytes} <- @golden, do: assert(Workloads.by_name(name) == {:ok, bytes})
      assert Workloads.by_name("nope") == :error
      assert Workloads.by_name("editx") == :error
      assert Workloads.by_name("edit") == :error
    end

    test "toggle_n/1 refuses counts outside a u16" do
      assert_raise ArgumentError, fn -> Workloads.toggle_n(0) end
      assert_raise ArgumentError, fn -> Workloads.toggle_n(0x1_0000) end
      assert_raise ArgumentError, fn -> Workloads.toggle_n(:many) end
    end

    test "every program the module defines is listed" do
      assert Workloads.__programs__() |> Enum.sort() == [:mix, :pulse, :toggle]
    end

    test "every golden module parses and validates for the ESP32 profile" do
      caps = Capability.ids_for_families([:gpio_digital, :time])

      for {_name, bytes} <- @golden do
        assert {:ok, module} = Bvm1.parse(bytes)
        assert :ok = Validator.validate(module, caps, 32)
      end
    end
  end

  describe "effect identity with the Rust VM traces" do
    for name <- ~w(mix toggle pulse edit0 edit1 edit7) do
      @name name
      test "#{name}" do
        {kind, value, insns, events} = vmtrace(@name)
        run = BoardVm.simulate(@golden[@name])

        assert run.status == :halted
        assert run.executed == insns
        assert run.trace == events
        assert returned(run.returns) == {kind, value}
      end
    end
  end

  # The trace's "kind" is the BVM01 value tag: 0 nothing (unit), 4 u32.
  defp returned([]), do: {0, 0}
  defp returned([{:u32, v}]), do: {4, v}

  describe "effect identity with a plain-Elixir oracle" do
    test "mix: the LCG and xorshift fold computed directly" do
      {state, writes} =
        Enum.reduce(1..256, {0x1234_5678, []}, fn _, {state, writes} ->
          # The input pin is pulled up, so every read is 1.
          state = band(state * 1_664_525 + 1_013_904_223 + 1, 0xFFFF_FFFF)
          state = bxor(state, state >>> 13)
          {state, [[{3, 4, 1}, {2, 2, state >>> 31}] | writes]}
        end)

      expected =
        [{1, 2, 1}, {1, 4, 2}] ++
          (writes |> Enum.reverse() |> List.flatten()) ++
          [{2, 2, 0}, {4, 2, 0}, {4, 4, 0}]

      run = BoardVm.simulate(Workloads.mix())
      assert run.returns == [{:u32, state}]
      assert run.trace == expected
    end

    test "toggle: 500 writes alternating from high" do
      writes = for n <- 500..1//-1, do: {2, 2, if(band(n, 1) == 0, do: 1, else: 0)}
      assert BoardVm.simulate(Workloads.toggle()).trace == [{1, 2, 1}] ++ writes ++ [{4, 2, 0}]
    end

    test "pulse: five 100 ms high / 200 ms low pulses" do
      pulses = List.duplicate([{2, 2, 1}, {5, 0, 100}, {2, 2, 0}, {5, 0, 200}], 5)

      assert BoardVm.simulate(Workloads.pulse()).trace ==
               [{1, 2, 1}] ++ List.flatten(pulses) ++ [{4, 2, 0}]
    end

    test "edit(k): 10 + 2k writes" do
      for k <- 0..5 do
        writes = BoardVm.simulate(Workloads.edit(k)).trace |> Enum.count(&match?({2, _, _}, &1))
        assert writes == 10 + 2 * k
      end
    end
  end
end
