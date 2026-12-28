defmodule CodingAdventures.BoardVm.ErlangInteropTest do
  # The SDK from Erlang: test/support/board_vm_erlang_client.erl assembles a
  # program, drives a supervised-style Board over a fake link and frames a
  # message, all in plain Erlang.
  use ExUnit.Case, async: true

  alias CodingAdventures.BoardVm

  test "Erlang assembles a module with labels" do
    assert {:ok, module} = :board_vm_erlang_client.blink_module()
    run = BoardVm.simulate(module)
    assert run.status == :halted

    writes = for {:gpio_write, 2, high?} <- run.events, do: high?
    assert writes == [true, false, true, false, true, false]
  end

  test "Erlang drives a Board end to end" do
    {:ok, module} = :board_vm_erlang_client.blink_module()

    assert {:ok, %{status: :halted, program_id: 1}} =
             :board_vm_erlang_client.run_on_fake_board(module)
  end

  test "Erlang frames a message" do
    wire = :board_vm_erlang_client.frame_roundtrip()
    assert :binary.last(wire) == 0
  end
end
